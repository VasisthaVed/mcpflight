//! Streamable HTTP capture (P1-9, D-035): a loopback reverse proxy that
//! forwards MCP client requests to an upstream HTTP endpoint and records
//! every JSON-RPC frame through the same Recorder path as stdio `wrap`.
//!
//! Deliberately a small HTTP/1.1 subset: Content-Length and chunked bodies,
//! one request per connection (`Connection: close`), responses buffered
//! whole (32 MiB cap) and re-framed. SSE response bodies are parsed for
//! `data:` frames but delivered buffered - true streaming tee is future
//! work. Headers are forwarded but never persisted.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use crate::relay::{RecItem, Recorder, WrapOptions, writer_loop};
use crate::store::{Result, now_us};

/// Refuse request/response bodies beyond this (memory bound).
const MAX_BODY: usize = 32 * 1024 * 1024;
/// Cap on the header block (request/status line + headers).
const MAX_HEAD: usize = 64 * 1024;
/// Upstream connect timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A stream we can read and write (plain TCP or rustls-wrapped).
trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}
type BoxedConn = Box<dyn ReadWrite + Send>;

/// Parsed upstream endpoint from `--url`.
#[derive(Debug, Clone)]
pub struct Upstream {
    https: bool,
    /// `host:port` (bracketed for IPv6) for connecting and the Host header.
    authority: String,
    /// Host without port, for TLS SNI and display.
    host: String,
    /// Path + query forwarded verbatim with every request.
    path_and_query: String,
    /// Redacted display form (scheme://authority/path, no userinfo/query).
    display: String,
}

/// Parse `http(s)://[userinfo@]host[:port][/path][?query]` (fragment dropped).
pub fn parse_upstream(url: &str) -> Result<Upstream> {
    let (https, rest) = match url.split_once("://") {
        Some(("http", r)) => (false, r),
        Some(("https", r)) => (true, r),
        _ => return Err(format!("invalid --url '{url}': expected http:// or https://").into()),
    };
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority_raw, path_and_query) = match rest.split_once('/') {
        Some((auth, tail)) => (auth, format!("/{tail}")),
        None => (rest, "/".to_string()),
    };
    // Userinfo is for the upstream's benefit only in the connect path-less
    // sense; we never forward it as a header and never display it.
    let authority = match authority_raw.rsplit_once('@') {
        Some((_, host)) => host.to_string(),
        None => authority_raw.to_string(),
    };
    let (host, _port) = split_host_port(&authority, if https { 443 } else { 80 })?;
    let display_path = path_and_query
        .split('?')
        .next()
        .unwrap_or(&path_and_query)
        .to_string();
    Ok(Upstream {
        https,
        authority: authority.clone(),
        host: host.clone(),
        path_and_query,
        display: format!(
            "{}://{authority}{display_path}",
            if https { "https" } else { "http" }
        ),
    })
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal: [::1] or [::1]:4318
        let Some(end) = rest.find(']') else {
            return Err(format!("invalid --url authority '{authority}'").into());
        };
        let host = &rest[..end];
        let port = match rest[end + 1..].strip_prefix(':') {
            Some(p) => p
                .parse()
                .map_err(|_| format!("invalid port in --url '{authority}'"))?,
            None if rest[end + 1..].is_empty() => default_port,
            _ => return Err(format!("invalid --url authority '{authority}'").into()),
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => Ok((
            host.to_string(),
            port.parse()
                .map_err(|_| format!("invalid port in --url '{authority}'"))?,
        )),
        _ => Ok((authority.to_string(), default_port)),
    }
}

impl Upstream {
    /// Host part for session naming (e.g. `api.example.com`).
    pub fn host(&self) -> &str {
        &self.host
    }
    /// Redacted display form for the session row.
    pub fn display(&self) -> &str {
        &self.display
    }
}

/// One parsed HTTP request head.
struct Head {
    first_line: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Read a header block (start line + headers) with a size cap.
fn read_head(reader: &mut impl BufRead) -> io::Result<Head> {
    let mut total = 0usize;
    let read_line = |reader: &mut dyn BufRead, total: &mut usize| -> io::Result<String> {
        let mut buf: Vec<u8> = Vec::new();
        let n = reader.read_until(b'\n', &mut buf)?;
        *total += n;
        if *total > MAX_HEAD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "header block too large",
            ));
        }
        Ok(String::from_utf8_lossy(&buf)
            .trim_end_matches(['\r', '\n'])
            .to_string())
    };
    let first_line = read_line(reader, &mut total)?;
    if first_line.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "empty request",
        ));
    }
    let mut headers = Vec::new();
    loop {
        let line = read_line(reader, &mut total)?;
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    Ok(Head {
        first_line,
        headers,
    })
}

/// Read a body framed by Content-Length or chunked encoding.
fn read_body(reader: &mut impl BufRead, head: &Head) -> io::Result<Vec<u8>> {
    let chunked = head
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    if chunked {
        return read_chunked(reader);
    }
    let len: usize = head
        .get("content-length")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("body of {len} bytes exceeds the {MAX_BODY} byte cap"),
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn read_chunked(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let size_str = line.trim().split(';').next().unwrap_or("0");
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
        if size == 0 {
            // Optional trailers until the blank line.
            let mut trailer = String::new();
            loop {
                trailer.clear();
                reader.read_line(&mut trailer)?;
                if trailer.trim().is_empty() {
                    break;
                }
            }
            return Ok(out);
        }
        if out.len() + size > MAX_BODY {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("body exceeds the {MAX_BODY} byte cap"),
            ));
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader.read_exact(&mut out[start..])?;
        // Trailing CRLF after each chunk.
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
}

/// Hop-by-hop headers are not forwarded (RFC 9110 section 7.6.1) plus the
/// framing headers we recompute ourselves.
fn is_forwardable_header(name: &str) -> bool {
    ![
        "host",
        "connection",
        "content-length",
        "transfer-encoding",
        "keep-alive",
        "te",
        "trailer",
        "proxy-authorization",
        "proxy-authenticate",
        "proxy-connection",
        "upgrade",
    ]
    .iter()
    .any(|h| name.eq_ignore_ascii_case(h))
}

/// Extract recordable JSON texts from a body: the body itself for
/// application/json, each SSE event's `data:` payload for event streams.
fn frame_texts(body: &[u8], content_type: &str) -> Vec<Vec<u8>> {
    if content_type.contains("text/event-stream") {
        let text = String::from_utf8_lossy(body);
        let mut out = Vec::new();
        let mut data = String::new();
        for line in text.lines() {
            if let Some(d) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(d.trim_start());
            } else if line.is_empty() && !data.is_empty() {
                out.push(std::mem::take(&mut data).into_bytes());
            }
        }
        if !data.is_empty() {
            out.push(data.into_bytes());
        }
        out
    } else if body.is_empty() {
        Vec::new()
    } else {
        vec![body.to_vec()]
    }
}

fn tap(
    tx: &SyncSender<RecItem>,
    dropped: &AtomicUsize,
    direction: crate::frame::Direction,
    texts: Vec<Vec<u8>>,
) {
    for line in texts {
        let item = RecItem {
            ts_us: now_us(),
            direction,
            line,
        };
        if tx.try_send(item).is_err() {
            dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Connect to the upstream (TLS for https) and return a boxed stream.
fn connect_upstream(up: &Upstream) -> Result<BoxedConn> {
    let mut last_err = None;
    for addr in up.authority.to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(stream) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
                if !up.https {
                    return Ok(Box::new(stream));
                }
                let config = tls_config()?;
                let server_name = up
                    .host
                    .parse::<std::net::IpAddr>()
                    .map(|ip| rustls::pki_types::ServerName::IpAddress(ip.into()))
                    .unwrap_or_else(|_| {
                        rustls::pki_types::ServerName::DnsName(
                            rustls::pki_types::DnsName::try_from(up.host.clone())
                                .expect("caller validated host"),
                        )
                    });
                let conn = rustls::ClientConnection::new(config, server_name)
                    .map_err(|e| format!("TLS setup for {} failed: {e}", up.display))?;
                return Ok(Box::new(rustls::StreamOwned::new(conn, stream)));
            }
            Err(e) => last_err = Some(e),
        }
    }
    match last_err {
        Some(e) => Err(e.into()),
        None => Err(format!("upstream {} resolved to no addresses", up.display).into()),
    }
}

/// Process-wide rustls client config (webpki roots). Built per call:
/// anchor conversion is ~140 struct pushes with no DER parsing, so caching
/// is unnecessary complexity.
fn tls_config() -> Result<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore::empty();
    for anchor in webpki_roots::TLS_SERVER_ROOTS {
        roots.roots.push(rustls::pki_types::TrustAnchor {
            subject: anchor.subject.clone(),
            subject_public_key_info: anchor.subject_public_key_info.clone(),
            name_constraints: anchor.name_constraints.clone(),
        });
    }
    // ring has no post-quantum key exchange; fine for v0 client capture and
    // the only provider that builds cleanly on Windows GNU without CMake.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| format!("TLS protocol versions unavailable: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Handle one client connection: request -> record -> forward -> record ->
/// respond. Errors close the connection (with a best-effort 502 before any
/// bytes were sent); they never panic.
fn handle_conn(
    mut client: TcpStream,
    up: &Upstream,
    tx: SyncSender<RecItem>,
    dropped: Arc<AtomicUsize>,
    port: u16,
) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(match client.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let Ok(head) = read_head(&mut reader) else {
        return;
    };
    if !request_headers_allowed(&head, port) {
        let _ = client
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let Some((method, _, _)) = split_first_line(&head.first_line) else {
        return;
    };
    let Ok(req_body) = read_body(&mut reader, &head) else {
        return;
    };
    let req_ct = head.get("content-type").unwrap_or("").to_string();
    tap(
        &tx,
        &dropped,
        crate::frame::Direction::ClientToServer,
        frame_texts(&req_body, &req_ct),
    );

    // Forward to the upstream.
    let mut upstream_conn = match connect_upstream(up) {
        Ok(c) => c,
        Err(e) => {
            let _ = client.write_all(
                b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            eprintln!("mcpflight wrap: upstream connect failed: {e}");
            return;
        }
    };
    let mut request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\n",
        up.path_and_query, up.authority
    );
    for (k, v) in &head.headers {
        if is_forwardable_header(k) {
            request.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    request.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        req_body.len()
    ));
    if upstream_conn.write_all(request.as_bytes()).is_err()
        || upstream_conn.write_all(&req_body).is_err()
    {
        return;
    }

    let mut up_reader = BufReader::new(upstream_conn);
    let Ok(resp_head) = read_head(&mut up_reader) else {
        return;
    };
    let resp_ct = resp_head.get("content-type").unwrap_or("").to_string();
    // A Server-Sent-Events response is a long-lived stream: forward it as it
    // arrives instead of buffering until the server closes.
    if resp_ct
        .to_ascii_lowercase()
        .starts_with("text/event-stream")
    {
        stream_sse(&mut client, &mut up_reader, &resp_head, &tx, &dropped);
        return;
    }
    let Ok(resp_body) = read_body(&mut up_reader, &resp_head) else {
        return;
    };
    tap(
        &tx,
        &dropped,
        crate::frame::Direction::ServerToClient,
        frame_texts(&resp_body, &resp_ct),
    );

    // Respond with the upstream status line and headers (re-framed).
    let mut response = format!("{}\r\n", resp_head.first_line);
    for (k, v) in &resp_head.headers {
        if is_forwardable_header(k) {
            response.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    response.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        resp_body.len()
    ));
    let _ = client.write_all(response.as_bytes());
    let _ = client.write_all(&resp_body);
    let _ = client.flush();
}

fn split_first_line(line: &str) -> Option<(String, String, String)> {
    let mut parts = line.splitn(3, ' ');
    Some((
        parts.next()?.to_string(),
        parts.next()?.to_string(),
        parts.next()?.to_string(),
    ))
}

/// Forward a Server-Sent-Events response verbatim while tapping its events.
///
/// SSE responses are long-lived by design (`subscriptions/listen`, streaming
/// tool calls): buffering the whole body would withhold every event until the
/// server closes - minutes later, or never. Each chunk is written to the
/// client immediately; complete `data:` lines are parsed for the recorder on
/// the side. The response head passes through as received (the body bytes are
/// forwarded unmodified, so its framing headers must be too).
fn stream_sse(
    client: &mut TcpStream,
    upstream: &mut BufReader<BoxedConn>,
    head: &Head,
    tx: &SyncSender<RecItem>,
    dropped: &AtomicUsize,
) {
    let mut head_text = format!("{}\r\n", head.first_line);
    for (name, value) in &head.headers {
        head_text.push_str(&format!("{name}: {value}\r\n"));
    }
    head_text.push_str("\r\n");
    if client.write_all(head_text.as_bytes()).is_err() || client.flush().is_err() {
        return;
    }
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = match upstream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if client.write_all(&chunk[..n]).is_err() || client.flush().is_err() {
            break; // client went away: closing upstream is the cancellation
        }
        pending.extend_from_slice(&chunk[..n]);
        // Bound the parser buffer even if the stream never emits a newline.
        if pending.len() > crate::relay::MAX_RECORDED_LINE {
            pending.clear();
        }
        while let Some(end) = pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            tap_sse_line(&line, tx, dropped);
        }
    }
    // A final event may lack its trailing newline.
    if !pending.is_empty() {
        tap_sse_line(&pending, tx, dropped);
    }
}

/// Record one SSE line's JSON-RPC payload when it is a `data:` line carrying a
/// JSON object. Comment/keep-alive lines and non-JSON data are ignored.
fn tap_sse_line(line: &[u8], tx: &SyncSender<RecItem>, dropped: &AtomicUsize) {
    let text = String::from_utf8_lossy(line);
    let Some(data) = text.trim_end().strip_prefix("data:") else {
        return;
    };
    let data = data.trim();
    if data.is_empty() || serde_json::from_str::<serde_json::Value>(data).is_err() {
        return;
    }
    tap(
        tx,
        dropped,
        crate::frame::Direction::ServerToClient,
        vec![data.as_bytes().to_vec()],
    );
}

/// Most client connections handled at once; beyond this the proxy answers
/// 503 instead of spawning unbounded threads.
const MAX_CONNECTIONS: usize = 32;

/// Whether the Host (required) and Origin (when present) headers name this
/// proxy.
///
/// A DNS-rebinding page can reach a loopback listener, but it cannot forge
/// Host: the browser sends the attacker's hostname. Requiring Host to be one
/// of our loopback names blocks rebinding (the same defense the MCP Rust SDK
/// added for CVE-2026-42559). Browser requests also carry an Origin, which
/// must be our own origin when present; requests without Origin (curl, MCP
/// clients, agents) pass.
fn request_headers_allowed(head: &Head, port: u16) -> bool {
    let Some(host) = head.get("host") else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    if ![
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ]
    .contains(&host)
    {
        return false;
    }
    match head.get("origin") {
        None => true,
        Some(origin) => {
            let origin = origin.to_ascii_lowercase();
            [
                format!("http://127.0.0.1:{port}"),
                format!("http://localhost:{port}"),
                format!("http://[::1]:{port}"),
            ]
            .contains(&origin)
        }
    }
}

/// Resolve the listen address once, require every result to be loopback, and
/// bind one of those exact addresses - never re-resolve between the check and
/// the bind (that gap is a TOCTOU under attacker-controlled DNS).
fn bind_loopback(listen: &str) -> Result<TcpListener> {
    let addrs: Vec<_> = listen.to_socket_addrs()?.collect();
    if addrs.is_empty() || !addrs.iter().all(|a| a.ip().is_loopback()) {
        return Err(format!(
            "--listen '{listen}' is not loopback: the capture proxy only listens on this machine (e.g. 127.0.0.1:8765)"
        )
        .into());
    }
    let mut last: Option<io::Error> = None;
    for addr in addrs {
        match TcpListener::bind(addr) {
            Ok(listener) => return Ok(listener),
            Err(e) => last = Some(e),
        }
    }
    match last {
        Some(e) => Err(Box::new(e)),
        None => Err(format!("could not bind --listen '{listen}'").into()),
    }
}

/// Run the HTTP capture proxy end-to-end. Returns a process exit code
/// (130 on Ctrl-C, mirroring stdio `wrap`).
pub fn wrap_http(opts: &WrapOptions, upstream: &str, listen: &str) -> Result<i32> {
    let up = parse_upstream(upstream)?;
    let sessions = crate::config::ensure_sessions_dir()?;
    let started = now_us();
    let server_name = opts
        .server_name
        .clone()
        .map(|n| crate::relay::sanitize_name(&n))
        .unwrap_or_else(|| crate::relay::sanitize_name(&up.host().replace('.', "-")));
    let uid = format!("{server_name}-{started}");
    let db_path = sessions.join(format!("{uid}.db"));

    let store = crate::store::Store::open(&db_path)?;
    let session_id = store.create_session(&uid, &server_name, up.display(), "http", started)?;

    let (tx, rx) = std::sync::mpsc::sync_channel::<RecItem>(4096);
    let dropped = Arc::new(AtomicUsize::new(0));
    let shutdown = Arc::new(AtomicBool::new(false));
    {
        let flag = shutdown.clone();
        if ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst)).is_err() {
            // Already installed earlier in this process - nothing to do.
        }
    }
    let recorder =
        Recorder::new(store, session_id, opts.policy).with_manifest_key(opts.manifest_key.clone());
    let writer_shutdown = shutdown.clone();
    let writer_dropped = dropped.clone();
    let writer =
        std::thread::spawn(move || writer_loop(rx, recorder, writer_shutdown, writer_dropped));

    let listener = bind_loopback(listen)?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    eprintln!(
        "mcpflight wrap: listening on http://{addr} -> {} (session {uid}; Ctrl-C to stop)",
        up.display()
    );
    let active = Arc::new(AtomicUsize::new(0));

    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    let mut stream = stream;
                    let _ = stream.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let up = up.clone();
                let tx = tx.clone();
                let dropped = dropped.clone();
                let active = active.clone();
                let port = addr.port();
                std::thread::spawn(move || {
                    handle_conn(stream, &up, tx, dropped, port);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                eprintln!("mcpflight wrap: accept failed: {e}");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    let interrupted = shutdown.load(Ordering::SeqCst);
    drop(tx);
    let _ = writer.join();

    let dropped_count = dropped.load(Ordering::Relaxed);
    if interrupted {
        eprintln!("mcpflight wrap: session {uid} recorded (dropped={dropped_count}, interrupted)");
    } else {
        eprintln!("mcpflight wrap: session {uid} recorded (dropped={dropped_count})");
    }
    Ok(if interrupted { 130 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upstream_urls() {
        let u = parse_upstream("https://api.example.com:8443/mcp?token=secret").unwrap();
        assert!(u.https);
        assert_eq!(u.authority, "api.example.com:8443");
        assert_eq!(u.host(), "api.example.com");
        assert_eq!(u.path_and_query, "/mcp?token=secret", "query forwarded");
        assert_eq!(
            u.display(),
            "https://api.example.com:8443/mcp",
            "display drops query"
        );

        let u = parse_upstream("http://user:pass@127.0.0.1:8765/mcp").unwrap();
        assert_eq!(u.authority, "127.0.0.1:8765");
        assert_eq!(
            u.display(),
            "http://127.0.0.1:8765/mcp",
            "userinfo never displayed"
        );

        let u = parse_upstream("http://localhost/mcp").unwrap();
        assert_eq!(u.authority, "localhost", "no explicit port stays bare");

        let u = parse_upstream("https://[::1]:8443/mcp").unwrap();
        assert_eq!(u.host(), "::1");

        assert!(parse_upstream("ftp://x").is_err());
        assert!(parse_upstream("example.com").is_err());
    }

    #[test]
    fn listen_address_must_be_loopback() {
        assert!(bind_loopback("127.0.0.1:0").is_ok());
        assert!(bind_loopback("[::1]:0").is_ok());
        assert!(bind_loopback("0.0.0.0:8765").is_err());
        assert!(bind_loopback("192.168.1.5:8765").is_err());
    }

    #[test]
    fn host_and_origin_must_name_this_proxy() {
        let head = |host: Option<&str>, origin: Option<&str>| Head {
            first_line: "POST /mcp HTTP/1.1".into(),
            headers: [
                host.map(|h| ("Host".to_string(), h.to_string())),
                origin.map(|o| ("Origin".to_string(), o.to_string())),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        // A DNS-rebinding request arrives with the attacker's Host.
        assert!(!request_headers_allowed(
            &head(Some("rebind.attacker.example:8765"), None),
            8765
        ));
        // A cross-origin browser request has our Host but a foreign Origin.
        assert!(!request_headers_allowed(
            &head(Some("127.0.0.1:8765"), Some("http://evil.example")),
            8765
        ));
        // A missing Host is rejected.
        assert!(!request_headers_allowed(&head(None, None), 8765));
        // Our own names pass, with or without Origin; the port must match.
        assert!(request_headers_allowed(
            &head(Some("127.0.0.1:8765"), None),
            8765
        ));
        assert!(request_headers_allowed(
            &head(Some("localhost:8765"), Some("http://localhost:8765")),
            8765
        ));
        assert!(request_headers_allowed(
            &head(Some("[::1]:8765"), None),
            8765
        ));
        assert!(!request_headers_allowed(
            &head(Some("127.0.0.1:9999"), None),
            8765
        ));
    }

    #[test]
    fn reads_chunked_and_content_length_bodies() {
        let chunked: &[u8] = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\nX-Trailer: 1\r\n\r\n";
        let mut r = BufReader::new(std::io::Cursor::new(chunked));
        let head = Head {
            first_line: "POST / HTTP/1.1".into(),
            headers: vec![("transfer-encoding".into(), "chunked".into())],
        };
        assert_eq!(read_body(&mut r, &head).unwrap(), b"Wikipedia");

        let framed: &[u8] = b"hello world";
        let mut r = BufReader::new(std::io::Cursor::new(framed));
        let head = Head {
            first_line: "POST / HTTP/1.1".into(),
            headers: vec![("content-length".into(), "5".into())],
        };
        assert_eq!(read_body(&mut r, &head).unwrap(), b"hello");
    }

    #[test]
    fn extracts_sse_data_frames() {
        let sse = b"event: message\ndata: {\"id\":1}\n\ndata: {\"id\":2}\ndata: more\n\nid: 3\n\n";
        let frames = frame_texts(sse, "text/event-stream");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0], b"{\"id\":1}");
        assert_eq!(frames[1], b"{\"id\":2}\nmore");
        assert!(frame_texts(b"", "application/json").is_empty());
        assert_eq!(frame_texts(b"{\"a\":1}", "application/json").len(), 1);
    }
}
