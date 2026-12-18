//! End-to-end coverage for the CLI surfaces beyond `wrap`: `verify` drift,
//! `query`, `audit`, `prune`, `init` and the OTLP push. Every test records a
//! real session from the fake MCP server first, then exercises the command
//! against it - no mocks of our own code path.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn unique_home(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "mcpflight-cli-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn wait_exit(child: &mut std::process::Child, secs: u64) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "child did not exit within {secs}s"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Record one real session of the fake server: initialize, tools/list, a
/// successful tools/call, and a failing tools/call.
fn record_session(home: &Path) {
    let mcpflight = env!("CARGO_BIN_EXE_mcpflight");
    let fake = env!("CARGO_BIN_EXE_fake-server");
    let mut child = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", home)
        .args(["wrap", "--server-name", "fake", "--", fake])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn wrap");
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cli-test","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hello ops"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"echo","arguments":{}}}"#,
    ];
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
    }
    // initialize, tools/list, two tools/call replies (notification: none).
    for _ in 0..4 {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "fake server stopped answering");
    }
    drop(stdin);
    let status = wait_exit(&mut child, 15);
    assert!(status.success(), "wrap exit: {status}");
}

fn run(home: &Path, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_mcpflight"))
        .env("MCPFLIGHT_HOME", home)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn verify_drift_check_matches_the_live_server() {
    let home = unique_home("verify");
    record_session(&home);
    let fake = env!("CARGO_BIN_EXE_fake-server");
    let (ok, stdout, stderr) = run(&home, &["verify", "fake", "--", fake]);
    assert!(ok, "verify failed: {stderr}");
    assert!(
        format!("{stdout}{stderr}").contains("matches the latest recording"),
        "drift check must compare live tools/list with the recording: {stdout}{stderr}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn query_and_audit_read_the_recorded_session() {
    let home = unique_home("query");
    record_session(&home);
    let (ok, stdout, stderr) = run(
        &home,
        &[
            "query",
            "fake",
            "--sql",
            "SELECT COUNT(*) AS n FROM frames",
            "--table",
        ],
    );
    assert!(ok, "query failed: {stderr}");
    let count: i64 = stdout
        .lines()
        .last()
        .and_then(|l| l.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    assert!(
        count >= 8,
        "expected the recorded frames, got {count}:\n{stdout}"
    );

    // audit runs over the same recording and emits valid JSON findings.
    let out = Command::new(env!("CARGO_BIN_EXE_mcpflight"))
        .env("MCPFLIGHT_HOME", &home)
        .args(["audit", "fake", "--json"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let findings: serde_json::Value = serde_json::from_str(&stdout).expect("audit JSON");
    assert!(findings.is_array(), "audit must emit an array: {stdout}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn prune_dry_run_keeps_fresh_sessions() {
    let home = unique_home("prune");
    record_session(&home);
    let (ok, _stdout, stderr) = run(&home, &["prune", "--older-than", "1h", "--dry-run"]);
    assert!(ok, "prune failed: {stderr}");
    let (ok, stdout, _) = run(&home, &["sessions", "--json"]);
    assert!(ok);
    assert!(
        stdout.contains("\"server_name\": \"fake\""),
        "a fresh session must survive prune: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn init_dry_run_wraps_without_touching_the_config() {
    let dir = unique_home("init");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("mcp.json");
    let original = r#"{"mcpServers":{"demo":{"command":"npx","args":["-y","pkg"]}}}"#;
    std::fs::write(&config, original).unwrap();

    let (ok, _stdout, stderr) = run(
        &dir.join("home"),
        &["init", "--config", config.to_str().unwrap(), "--dry-run"],
    );
    assert!(ok, "init failed: {stderr}");
    assert!(
        stderr.contains("1 server(s) would be wrapped"),
        "init must report the wrap it would do: {stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        original,
        "a dry run must not modify the config"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_otlp_posts_traces_and_metrics_to_a_collector() {
    let home = unique_home("otlp");
    record_session(&home);

    // Stub collector: accept the traces and the metrics POST, reply 200.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let collector = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            let mut header_end = None;
            while header_end.is_none() {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            }
            let header_end = header_end.expect("headers");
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
            requests.push(String::from_utf8_lossy(&buf).into_owned());
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        }
        requests
    });

    let endpoint = format!("127.0.0.1:{port}");
    let (ok, _stdout, stderr) = run(
        &home,
        &[
            "export",
            "fake",
            "--format",
            "otlp",
            "--endpoint",
            &endpoint,
        ],
    );
    assert!(ok, "otlp export failed: {stderr}");
    let requests = collector.join().unwrap();
    assert!(
        requests[0].starts_with("POST /v1/traces HTTP/1.1"),
        "{}",
        requests[0]
    );
    assert!(
        requests[0].contains("\"mcp.method.name\""),
        "traces carry semconv attributes"
    );
    assert!(
        requests[1].starts_with("POST /v1/metrics HTTP/1.1"),
        "{}",
        requests[1]
    );
    assert!(
        requests[1].contains("mcp.client.operation.duration"),
        "metrics carry the semconv histogram"
    );
    let _ = std::fs::remove_dir_all(&home);
}
