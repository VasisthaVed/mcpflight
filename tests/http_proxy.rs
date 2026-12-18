//! End-to-end: the HTTP capture proxy (P1-9, `wrap --url`) forwards a
//! JSON-RPC POST to a stub upstream and records both directions in the
//! per-session store. Guards the feature against regressions (the
//! independent verifier flagged the missing committed test).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use mcpflight::store::Store;

fn find_db(home: &Path) -> Option<PathBuf> {
    std::fs::read_dir(home.join("sessions"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("db"))
}

/// Poll the session store until at least `min` frames are committed.
fn wait_for_frames(home: &Path, min: usize) -> (PathBuf, i64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(db) = find_db(home)
            && let Ok(store) = Store::open_existing(&db)
            && let Ok(sessions) = store.list_sessions()
        {
            for s in sessions {
                if store
                    .load_frames(s.id)
                    .map(|f| f.len() >= min)
                    .unwrap_or(false)
                {
                    return (db, s.id);
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "no session with {min} recorded frame(s) appeared in time"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn wrap_url_proxies_and_records_http() {
    // Stub upstream: accept one POST, answer like a tools/list response.
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let upstream_port = upstream.local_addr().unwrap().port();
    let upstream_thread = std::thread::spawn(move || {
        let (mut stream, _) = upstream.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
            head.push_str(&line);
        }
        let len: usize = head
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse().unwrap())
            })
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).unwrap();
        let payload = br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"echo","description":"Echo.","inputSchema":{"type":"object"}}]}}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        stream.write_all(resp.as_bytes()).unwrap();
        stream.write_all(payload).unwrap();
        stream.flush().unwrap();
        String::from_utf8_lossy(&body).to_string()
    });

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let home =
        std::env::temp_dir().join(format!("mcpflight-http-e2e-{}-{nanos}", std::process::id()));
    let mut child;
    let proxy_port = {
        // Ask the OS for a port (`:0`) and read the real bound address from
        // the proxy's stderr - no bind-then-drop race.
        let mcpflight = env!("CARGO_BIN_EXE_mcpflight");
        child = Command::new(mcpflight)
            .env("MCPFLIGHT_HOME", &home)
            .args([
                "wrap",
                "--server-name",
                "http-e2e",
                "--url",
                &format!("http://127.0.0.1:{upstream_port}/mcp"),
                "--listen",
                "127.0.0.1:0",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mcpflight wrap --url");
        let stderr = child.stderr.take().unwrap();
        let (port_tx, port_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut lines = BufReader::new(stderr);
            loop {
                let mut line = String::new();
                if lines.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                if let Some(rest) = line.split("http://").nth(1)
                    && let Some(addr) = rest.split_whitespace().next()
                    && let Some(port) = addr.rsplit(':').next().and_then(|p| p.parse().ok())
                {
                    let _ = port_tx.send(port);
                }
                // keep draining so the child never blocks on a full pipe
            }
        });
        port_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("proxy never printed its listen address")
    };

    // Wait until the proxy is listening, then send one JSON-RPC POST.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", proxy_port)) {
            Ok(s) => break s,
            Err(_) => assert!(Instant::now() < deadline, "proxy never listened"),
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{proxy_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "response: {response}");
    assert!(
        response.contains("\"tools\""),
        "forwarded body expected: {response}"
    );

    // A DNS-rebinding style request (foreign Host) is refused before it is
    // forwarded or recorded.
    {
        let mut hostile = TcpStream::connect(("127.0.0.1", proxy_port)).unwrap();
        let hostile_body = r#"{"jsonrpc":"2.0","id":9,"method":"tools/list","params":{}}"#;
        let hostile_request = format!(
            "POST /mcp HTTP/1.1\r\nHost: rebind.attacker.example:{proxy_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{hostile_body}",
            hostile_body.len()
        );
        hostile.write_all(hostile_request.as_bytes()).unwrap();
        hostile
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut hostile_response = String::new();
        hostile.read_to_string(&mut hostile_response).unwrap();
        assert!(
            hostile_response.starts_with("HTTP/1.1 403"),
            "a foreign Host must be refused: {hostile_response}"
        );
    }

    // The upstream really received the request (not a mock answer).
    let forwarded = upstream_thread.join().unwrap();
    assert!(
        forwarded.contains("tools/list"),
        "upstream saw: {forwarded}"
    );

    // Both directions landed in the session store - and the refused request
    // did not.
    let (db, sid) = wait_for_frames(&home, 2);
    let store = Store::open_existing(&db).unwrap();
    let frames = store.load_frames(sid).unwrap();
    assert_eq!(
        frames.len(),
        2,
        "exactly the forwarded exchange is recorded: {frames:?}"
    );
    assert!(
        frames
            .iter()
            .any(|f| f.direction == "c2s" && f.method.as_deref() == Some("tools/list")),
        "request frame recorded: {frames:?}"
    );
    assert!(
        frames.iter().any(|f| f.direction == "s2c"),
        "response frame recorded"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&home);
}
