//! End-to-end gates (P3-2): record a fake-server session through `wrap`,
//! then assert the exit codes of `mcpflight replay` with `--fail-on-error`
//! and `--max-latency-ms`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

/// Request lines used for recording *and* replay, so replay's
/// method + canonical-params matching lines up with the stored frames.
/// The last call targets an unknown tool, which fake-server answers with a
/// tool result carrying `isError: true`.
const REQUESTS: [&str; 5] = [
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"replay-gates","version":"0"}}}"#,
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hello gates"}}}"#,
    r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
];

/// Responses fake-server sends for `REQUESTS` (the notification gets none).
const RESPONSES: usize = 4;

fn unique_home(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "mcpflight-replay-gates-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn wait_exit(child: &mut Child, secs: u64) -> ExitStatus {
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

/// Record one session by wrapping the bundled fake server.
fn record_session(home: &Path) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpflight"))
        .env("MCPFLIGHT_HOME", home)
        .args([
            "wrap",
            "--server-name",
            "fake",
            "--",
            env!("CARGO_BIN_EXE_fake-server"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn mcpflight wrap");

    let mut stdin = child.stdin.take().expect("wrap stdin");
    let mut reader = BufReader::new(child.stdout.take().expect("wrap stdout"));
    for request in REQUESTS {
        writeln!(stdin, "{request}").expect("write request");
        stdin.flush().expect("flush request");
    }
    let mut responses = Vec::new();
    for _ in 0..RESPONSES {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read response");
        responses.push(line);
    }
    assert!(
        responses[RESPONSES - 1].contains(r#""isError":true"#),
        "unknown tool should be recorded as a tool error: {}",
        responses[RESPONSES - 1]
    );

    // EOF ends the relay and flushes the session store.
    drop(stdin);
    let status = wait_exit(&mut child, 10);
    assert!(status.success(), "wrap exit: {status}");
}

/// Spawn `mcpflight replay fake <flags>`, send the recorded requests, close
/// stdin (EOF), and collect the result.
fn run_replay(home: &Path, flags: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpflight"))
        .env("MCPFLIGHT_HOME", home)
        .args(["replay", "fake"])
        .args(flags)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mcpflight replay");

    {
        let mut stdin = child.stdin.take().expect("replay stdin");
        for request in REQUESTS {
            writeln!(stdin, "{request}").expect("write replay request");
        }
        stdin.flush().expect("flush replay requests");
        // Dropping stdin sends EOF, which ends the replay loop.
    }
    child.wait_with_output().expect("wait for replay")
}

/// Nearest-rank p95 over the four paired responses equals the maximum
/// recorded latency, which is exactly what the latency gate compares.
fn recorded_max_latency_us(home: &Path) -> Option<i64> {
    let out = Command::new(env!("CARGO_BIN_EXE_mcpflight"))
        .env("MCPFLIGHT_HOME", home)
        .args(["stats", "--json"])
        .output()
        .expect("run stats");
    assert!(
        out.status.success(),
        "stats failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stats: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stats json");
    stats[0]["latency_p95_us"].as_i64()
}

/// Every request must be answered from the recording, not by the mock's
/// fallback error (otherwise the latency gate would see a different set of
/// exchanges than `recorded_max_latency_us`).
fn assert_served_from_recording(out: &Output) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().count(), RESPONSES, "replay stdout: {stdout}");
    assert!(
        !stdout.contains("mcpflight replay:"),
        "replay fell back to a mock error instead of the recording: {stdout}"
    );
}

#[test]
fn replay_gate_exit_codes() {
    let home = unique_home("gates");
    record_session(&home);

    // No flags: current behavior, exit 0.
    let out = run_replay(&home, &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "no flags; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_served_from_recording(&out);

    // The recording contains an isError: true tool result.
    let out = run_replay(&home, &["--fail-on-error"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "--fail-on-error; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // A generous budget never trips.
    let out = run_replay(&home, &["--max-latency-ms", "1000000"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--max-latency-ms 1000000; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // A zero budget trips exactly when a served response has latency > 0.
    let max_latency_us = recorded_max_latency_us(&home);
    let expected = if max_latency_us.is_some_and(|us| us > 0) {
        1
    } else {
        0
    };
    let out = run_replay(&home, &["--max-latency-ms", "0"]);
    assert_eq!(
        out.status.code(),
        Some(expected),
        "--max-latency-ms 0 (recorded max latency {max_latency_us:?}); stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Combined flags: either gate tripping means exit 1.
    let out = run_replay(&home, &["--fail-on-error", "--max-latency-ms", "1000000"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "combined flags; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_dir_all(&home);
}
