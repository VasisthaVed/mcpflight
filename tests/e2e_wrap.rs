//! End-to-end: wrap a real (fake) MCP server, capture a session, then
//! read it back through `sessions`, `stats`, and mock `replay`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn unique_home(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "mcpflight-e2e-{tag}-{}-{nanos}",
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

#[test]
fn wrap_captures_then_stats_and_replay() {
    let home = unique_home("wrap");
    let mcpflight = env!("CARGO_BIN_EXE_mcpflight");
    let fake = env!("CARGO_BIN_EXE_fake-server");

    let mut child = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["wrap", "--server-name", "fake", "--", fake])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn mcpflight wrap");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"e2e-test","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hello ops"}}}"#,
    ];
    for req in requests {
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
    }

    // Responses for initialize, tools/list, tools/call (notification: none).
    let mut responses = Vec::new();
    for _ in 0..3 {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        responses.push(line);
    }
    assert!(
        responses[0].contains("fake-server"),
        "init resp: {}",
        responses[0]
    );
    assert!(
        responses[1].contains("\"echo\""),
        "list resp: {}",
        responses[1]
    );
    assert!(
        responses[2].contains("hello ops"),
        "call resp: {}",
        responses[2]
    );

    // Byte-identical forwarding: the same requests straight into the fake
    // server must produce byte-identical response lines.
    {
        let mut direct = Command::new(fake)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn direct fake-server");
        let mut din = direct.stdin.take().unwrap();
        for req in requests {
            writeln!(din, "{req}").unwrap();
        }
        din.flush().unwrap();
        drop(din);
        let mut dreader = BufReader::new(direct.stdout.take().unwrap());
        for expected in &responses {
            let mut line = String::new();
            dreader.read_line(&mut line).unwrap();
            assert_eq!(&line, expected, "forwarded bytes differ from direct run");
        }
        let _ = wait_exit(&mut direct, 10);
    }

    drop(stdin);
    let status = wait_exit(&mut child, 10);
    assert!(status.success(), "wrap exit: {status}");

    // sessions command sees the recorded session.
    let out = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["sessions", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("\"server_name\": \"fake\""),
        "sessions: {stdout}"
    );
    assert!(stdout.contains("\"frames\": 7"), "sessions: {stdout}");
    assert!(
        stdout.contains("\"ended\": true"),
        "wrap must record the session end even though readers open read-only: {stdout}"
    );
    assert!(
        stdout.contains("\"dropped_records\": 0"),
        "sessions must surface the drop counter: {stdout}"
    );

    // stats --json reports the context tax from the captured tools/list.
    let out = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["stats", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stats stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("\"tool_calls\": 1"), "stats: {stdout}");
    assert!(stdout.contains("context_tax"), "stats: {stdout}");
    assert!(stdout.contains("o200k_base"), "stats: {stdout}");
    assert!(
        stdout.contains("\"dropped_records\": 0"),
        "stats must surface the drop counter: {stdout}"
    );

    // Mock replay answers tools/list without any upstream server.
    let mut replay = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["replay", "fake"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn replay");
    {
        let mut rin = replay.stdin.take().unwrap();
        writeln!(
            rin,
            r#"{{"jsonrpc":"2.0","id":42,"method":"tools/list","params":{{}}}}"#
        )
        .unwrap();
        rin.flush().unwrap();
        drop(rin);
    }
    let mut rout = String::new();
    let mut replay_reader = BufReader::new(replay.stdout.take().unwrap());
    replay_reader.read_line(&mut rout).unwrap();
    let status = wait_exit(&mut replay, 10);
    assert!(status.success());
    assert!(rout.contains("\"id\":42"), "replay resp: {rout}");
    assert!(rout.contains("\"echo\""), "replay resp: {rout}");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn wrap_exits_when_server_dies_with_stdin_still_open() {
    let home = unique_home("early-exit");
    let mcpflight = env!("CARGO_BIN_EXE_mcpflight");

    // The wrapped server is `mcpflight --help`: it exits immediately. The
    // client side (our stdin) stays open on purpose - joining the stdin pump
    // before waiting for the child used to hang wrap forever.
    let mut child = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["wrap", "--server-name", "early", "--", mcpflight, "--help"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn mcpflight wrap");

    // `child.stdin` is never taken or dropped, so wrap's stdin sees no EOF.
    let status = wait_exit(&mut child, 10);
    assert!(status.success(), "wrap exit: {status}");

    // The detach path must still finish the recording.
    let out = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["sessions", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("\"ended\": true"),
        "session must be finished even when stdin never closed: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn wrap_exits_when_grandchild_holds_stdout_pipe() {
    // F-17: fake-server spawns a `--hold-pipe` grandchild that inherits its
    // stdout and sleeps. When the client closes stdin, fake-server exits but
    // the grandchild keeps wrap's server->client pump from seeing EOF.
    // wrap must terminate the whole tree and exit (previously: hang forever).
    let home = unique_home("pipe-holder");
    let mcpflight = env!("CARGO_BIN_EXE_mcpflight");
    let fake = env!("CARGO_BIN_EXE_fake-server");

    let mut child = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .env("FAKE_SERVER_HOLD_PIPE", "1")
        .args(["wrap", "--server-name", "holder", "--", fake])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn mcpflight wrap");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{{}}}}"#
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(
        line.contains("\"tools\""),
        "expected a tools/list reply: {line}"
    );

    // Client EOF -> fake-server exits; the grandchild still holds the pipe.
    drop(stdin);
    let status = wait_exit(&mut child, 10);
    assert!(status.success(), "wrap exit: {status}");

    // The recording must still be finished, not left running.
    let out = Command::new(mcpflight)
        .env("MCPFLIGHT_HOME", &home)
        .args(["sessions", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("\"ended\": true"),
        "session must be finished after tree cleanup: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&home);
}
