//! Session export: JSONL transcripts and OpenTelemetry span mapping (P4).
//!
//! Span names and attributes follow the OTel MCP semantic conventions
//! (`mcp.method.name`, `gen_ai.tool.name`, `error.type`,
//! `jsonrpc.request.id`, `network.transport`), so payloads plug into
//! OTLP collectors (Sentry, Datadog, Grafana, …) without competing with
//! them. The OTLP poster uses a raw `TcpStream` HTTP/1.1 request — no HTTP
//! dependency for a loopback collector push.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::{Value, json};

use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{Result, sha256_hex};

/// JSONL transcript: one stored frame per line, in wire order.
pub fn export_jsonl(loaded: &LoadedSession) -> String {
    let mut out = String::new();
    for frame in &loaded.frames {
        out.push_str(&frame.raw);
        out.push('\n');
    }
    out
}

fn attr_string(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

/// Map a session's request frames to OTLP spans (one span per request,
/// duration from its paired response when present).
pub fn spans_for_session(loaded: &LoadedSession) -> Vec<Value> {
    // request rowid -> its response row (latency lives on the response).
    let mut latency_by_request: HashMap<i64, i64> = HashMap::new();
    let mut error_by_request: HashMap<i64, bool> = HashMap::new();
    for f in &loaded.frames {
        if let Some(req) = f.request_id {
            if let Some(lat) = f.latency_us {
                latency_by_request.insert(req, lat);
            }
            if f.is_error {
                error_by_request.insert(req, true);
            }
        }
    }

    let trace_id = &sha256_hex(&loaded.session.uid)[..32];
    let mut spans = Vec::new();
    for f in &loaded.frames {
        if f.kind != "request" {
            continue;
        }
        let method = f.method.clone().unwrap_or_else(|| "unknown".to_string());
        let tool = frame_tool_name(f);
        let span_name = match &tool {
            Some(t) => format!("{method} {t}"),
            None => method.clone(),
        };
        let span_id_full = sha256_hex(&format!("{}:{}", loaded.session.uid, f.rowid));
        let span_id = &span_id_full[..16];
        let start_ns = (f.ts_us.saturating_mul(1000)) as u64;
        let latency_us = latency_by_request.get(&f.rowid).copied().unwrap_or(0);
        let end_ns = start_ns + (latency_us.max(0) as u64) * 1000;
        let is_error = error_by_request.get(&f.rowid).copied().unwrap_or(false);

        let mut attrs = vec![
            attr_string("mcp.method.name", &method),
            attr_string("network.transport", "stdio"),
            attr_string("mcp.session.id", &loaded.session.uid),
        ];
        if let Some(rpc) = &f.rpc_id {
            attrs.push(attr_string("jsonrpc.request.id", rpc));
        }
        if let Some(proto) = &loaded.session.protocol_version {
            attrs.push(attr_string("mcp.protocol.version", proto));
        }
        if let Some(t) = &tool {
            attrs.push(attr_string("gen_ai.tool.name", t));
            attrs.push(attr_string("gen_ai.operation.name", "execute_tool"));
        }
        if is_error {
            attrs.push(attr_string("error.type", "tool_error"));
        }

        // SPAN_KIND_SERVER for requests the server sent to the client
        // (e.g. sampling/roots), SPAN_KIND_CLIENT for client-initiated ones.
        let kind = if f.direction == "s2c" { 2 } else { 3 };

        spans.push(json!({
            "traceId": trace_id,
            "spanId": span_id,
            "name": span_name,
            "kind": kind,
            "startTimeUnixNano": start_ns.to_string(),
            "endTimeUnixNano": end_ns.to_string(),
            "attributes": attrs,
            "status": if is_error { json!({"code": 2, "message": "tool error"}) } else { json!({"code": 1}) }
        }));
    }
    spans
}

/// Build a full OTLP/JSON payload for one session.
pub fn otlp_payload(loaded: &LoadedSession) -> Value {
    json!({
        "resourceSpans": [{
            "resource": { "attributes": [
                attr_string("service.name", "mcpflight"),
                attr_string("mcp.session.id", &loaded.session.uid),
                attr_string("mcp.server.name", &loaded.session.server_name)
            ]},
            "scopeSpans": [{
                "scope": { "name": "mcpflight", "version": env!("CARGO_PKG_VERSION") },
                "spans": spans_for_session(loaded)
            }]
        }]
    })
}

/// Timeout for establishing the collector connection.
const OTLP_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Timeout for reading the collector response / writing the payload.
const OTLP_IO_TIMEOUT: Duration = Duration::from_secs(10);

/// Resolve `host:port` and connect with a bounded timeout, trying every
/// resolved address (IPv6 and IPv4) so a loopback collector is found either way.
fn connect_with_timeout(host_port: &str) -> Result<TcpStream> {
    let addrs = host_port.to_socket_addrs()?;
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, OTLP_CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    match last_err {
        Some(e) => Err(e.into()),
        None => Err(format!("OTLP endpoint resolved to no addresses: {host_port}").into()),
    }
}

/// POST an OTLP JSON payload to a loopback collector over plain HTTP.
/// Accepts `host:port`, `http://host:port`, or `http://host:port/path` where
/// the host is `localhost` or a loopback IP literal (enforced, F-19).
/// HTTPS and non-loopback hosts are rejected explicitly (no TLS stack and
/// no plaintext egress by design in v0); use `--format otel` JSON export for
/// remote backends.
pub fn post_otlp(endpoint: &str, payload: &Value) -> Result<()> {
    let (host_port, path) = parse_endpoint(endpoint)?;
    let body = payload.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = connect_with_timeout(&host_port)?;
    stream.set_write_timeout(Some(OTLP_IO_TIMEOUT))?;
    stream.set_read_timeout(Some(OTLP_IO_TIMEOUT))?;
    stream.write_all(request.as_bytes())?;
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("000");
    let code: i64 = status.parse().unwrap_or(0);
    if (200..300).contains(&code) {
        Ok(())
    } else {
        Err(format!("OTLP collector returned HTTP {status}: {endpoint}").into())
    }
}

fn parse_endpoint(endpoint: &str) -> Result<(String, String)> {
    let ep = endpoint.trim();
    if ep.starts_with("https://") {
        return Err(
            "https OTLP endpoints are not supported in v0 (use a loopback http collector)".into(),
        );
    }
    let ep = ep.strip_prefix("http://").unwrap_or(ep);
    let (host, path) = match ep.split_once('/') {
        Some((host, rest)) => (host.to_string(), format!("/{rest}")),
        None => (ep.to_string(), "/v1/traces".to_string()),
    };
    if !is_loopback_host(&host) {
        return Err(format!(
            "OTLP endpoint '{endpoint}' is not loopback: mcpflight pushes only to local collectors in v0 (plaintext HTTP); use the otel JSON export for remote backends"
        )
        .into());
    }
    Ok((host, path))
}

/// Whether `host:port` (or a bare host) names this machine: `localhost` or a
/// loopback IP literal, optionally bracketed (`[::1]:4318`).
fn is_loopback_host(host_port: &str) -> bool {
    let host = match host_port.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host_port,
    };
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.eq_ignore_ascii_case("localhost")
        || bare
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// File stem/extension helpers for `export --out` defaults.
pub fn default_out_name(loaded: &LoadedSession, format: &str) -> String {
    match format {
        "otlp" => format!("{}.otlp.json", loaded.session.uid),
        _ => format!("{}.jsonl", loaded.session.uid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;
    use crate::stats::LoadedSession;
    use crate::store::{FrameRow, SessionRow, direction_from_str, kind_str};

    fn loaded() -> LoadedSession {
        let session = SessionRow {
            id: 1,
            uid: "echo-42".into(),
            server_name: "echo".into(),
            started_at_us: 1_000_000,
            ended_at_us: Some(2_000_000),
            transport: "stdio".into(),
            protocol_version: Some("2025-11-25".into()),
            client_info: None,
            server_info: None,
            command: "fake-server".into(),
            dropped_records: 0,
        };
        let mk = |rowid: i64,
                  kind: &str,
                  method: Option<&str>,
                  raw: &str,
                  req: Option<i64>,
                  lat: Option<i64>,
                  err: bool| FrameRow {
            rowid,
            session_id: 1,
            seq: rowid - 1,
            ts_us: rowid * 1000,
            direction: if kind == "request" {
                "c2s".into()
            } else {
                "s2c".into()
            },
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: Some(format!("{}", rowid)),
            request_id: req,
            latency_us: lat,
            result_type: None,
            is_error: err,
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.into(),
        };
        let frames = vec![
            mk(
                1,
                "request",
                Some("tools/list"),
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
                None,
                None,
                false,
            ),
            mk(
                2,
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
                Some(1),
                Some(2000),
                false,
            ),
            mk(
                3,
                "request",
                Some("tools/call"),
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#,
                None,
                None,
                false,
            ),
            mk(
                4,
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":2,"result":{"isError":true,"content":[]}}"#,
                Some(3),
                Some(5000),
                true,
            ),
        ];
        LoadedSession {
            path: "x.db".into(),
            session,
            frames,
            manifests: vec![],
        }
    }

    #[test]
    fn jsonl_export_lines_match_frames() {
        let l = loaded();
        let out = export_jsonl(&l);
        assert_eq!(out.lines().count(), 4);
        assert!(out.ends_with('\n'));
    }

    /// One stored frame row with every field the round-trip cares about set
    /// explicitly (direction, kind, method, rpc_id, raw).
    fn stored(
        rowid: i64,
        direction: &str,
        kind: &str,
        method: Option<&str>,
        rpc_id: Option<&str>,
        raw: &str,
    ) -> FrameRow {
        FrameRow {
            rowid,
            session_id: 1,
            seq: rowid - 1,
            ts_us: rowid * 1000,
            direction: direction.into(),
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: rpc_id.map(str::to_string),
            request_id: None,
            latency_us: None,
            result_type: None,
            is_error: kind == "error",
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.into(),
        }
    }

    #[test]
    fn jsonl_export_roundtrips_into_identical_frames() {
        // The stored `raw` is the redacted/normalized capture copy the recorder
        // persisted - not the original wire bytes (secrets are already
        // `[REDACTED]`). This test therefore round-trips the *recording*: every
        // exported line must re-parse into the same frame the store holds, so a
        // transcript can be replayed or re-analyzed faithfully. It makes no
        // claim of byte-identity with the pre-redaction traffic.
        let mut l = loaded();
        l.frames = vec![
            stored(
                1,
                "c2s",
                "request",
                Some("tools/list"),
                Some("1"),
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            ),
            stored(
                2,
                "c2s",
                "notification",
                Some("notifications/initialized"),
                None,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            ),
            stored(
                3,
                "s2c",
                "response",
                None,
                Some("1"),
                r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"echo","description":"[REDACTED]"}]}}"#,
            ),
            stored(
                4,
                "s2c",
                "error",
                None,
                Some("2"),
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"method not found"}}"#,
            ),
            stored(5, "c2s", "invalid", None, None, "not json at all"),
        ];

        let out = export_jsonl(&l);

        // Exactly one newline per frame, and no blank trailing line.
        assert!(out.ends_with('\n'), "output must end with a newline");
        assert!(!out.ends_with("\n\n"), "no blank line after the last frame");
        assert_eq!(out.matches('\n').count(), l.frames.len());

        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), l.frames.len(), "one line per frame");
        for (row, line) in l.frames.iter().zip(lines) {
            let parsed = Frame::parse(direction_from_str(&row.direction), line)
                .expect("every stored frame must re-parse");
            assert_eq!(parsed.raw, row.raw, "raw must round-trip");
            assert_eq!(kind_str(parsed.kind), row.kind, "kind must round-trip");
            assert_eq!(parsed.method, row.method, "method must round-trip");
            assert_eq!(
                parsed.rpc_id.as_ref().map(|id| id.as_text()),
                row.rpc_id,
                "rpc_id must round-trip"
            );
        }
    }

    #[test]
    fn spans_carry_semconv_attributes() {
        let l = loaded();
        let spans = spans_for_session(&l);
        assert_eq!(spans.len(), 2);
        let call = &spans[1];
        assert_eq!(call["name"], "tools/call echo");
        assert_eq!(call["status"]["code"], 2);
        let attrs = call["attributes"].as_array().unwrap();
        let keys: Vec<&str> = attrs.iter().filter_map(|a| a["key"].as_str()).collect();
        assert!(keys.contains(&"mcp.method.name"));
        assert!(keys.contains(&"gen_ai.tool.name"));
        assert!(keys.contains(&"mcp.protocol.version"));
        assert!(keys.contains(&"error.type"));
        // OTLP payload wraps spans under resourceSpans.
        let payload = otlp_payload(&l);
        assert_eq!(
            payload["resourceSpans"][0]["scopeSpans"][0]["spans"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn span_kind_is_server_for_s2c_requests() {
        let mut l = loaded();
        l.frames.push(FrameRow {
            rowid: 5,
            session_id: 1,
            seq: 4,
            ts_us: 5000,
            direction: "s2c".into(),
            kind: "request".into(),
            method: Some("sampling/createMessage".into()),
            rpc_id: Some("srv-1".into()),
            request_id: None,
            latency_us: None,
            result_type: None,
            is_error: false,
            error_code: None,
            payload_bytes: 56,
            raw: r#"{"jsonrpc":"2.0","id":"srv-1","method":"sampling/createMessage"}"#.into(),
        });
        let spans = spans_for_session(&l);
        assert_eq!(spans.len(), 3);
        // Client->server requests are CLIENT spans (3) ...
        assert_eq!(spans[0]["kind"], 3);
        assert_eq!(spans[1]["kind"], 3);
        // ... server->client requests are SERVER spans (2).
        assert_eq!(spans[2]["kind"], 2);
        assert_eq!(spans[2]["name"], "sampling/createMessage");
    }

    #[test]
    fn endpoint_parsing() {
        assert_eq!(
            parse_endpoint("127.0.0.1:4318").unwrap(),
            ("127.0.0.1:4318".into(), "/v1/traces".into())
        );
        assert_eq!(
            parse_endpoint("http://localhost:4318/v1/traces").unwrap(),
            ("localhost:4318".into(), "/v1/traces".into())
        );
        assert!(parse_endpoint("https://example.com").is_err());
        // F-19: loopback is enforced, not just documented.
        assert_eq!(
            parse_endpoint("http://[::1]:4318/v1/traces").unwrap(),
            ("[::1]:4318".into(), "/v1/traces".into())
        );
        assert!(parse_endpoint("192.168.1.10:4318").is_err());
        assert!(parse_endpoint("http://example.com:4318").is_err());
        assert!(parse_endpoint("10.0.0.5:4318/v1/traces").is_err());
        assert!(is_loopback_host("LOCALHOST:4318"));
        assert!(!is_loopback_host("host.containers.internal:4318"));
    }

    #[test]
    fn post_otlp_round_trips_against_a_stub_collector() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        // Stub collector: accept one connection, capture the request, reply 200.
        // This asserts the wire shape (path, headers, semconv attributes)
        // without needing a real collector (P4-3 scope cut, V0_2_PLAN sec.4).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut header_end = None;
            while header_end.is_none() {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            }
            let header_end = header_end.expect("request headers");
            let headers = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let len: usize = headers
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap())
                })
                .unwrap();
            while buf.len() < header_end + len {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });

        let payload = otlp_payload(&loaded());
        post_otlp(&format!("127.0.0.1:{port}"), &payload).unwrap();
        let request = server.join().unwrap();
        assert!(
            request.starts_with("POST /v1/traces HTTP/1.1"),
            "request line: {}",
            request.lines().next().unwrap_or("")
        );
        assert!(
            request.contains("\"mcp.method.name\""),
            "semconv attrs on the wire"
        );
        assert!(request.contains("gen_ai.tool.name"));
        assert!(request.contains("tools/call echo"));
    }
}
