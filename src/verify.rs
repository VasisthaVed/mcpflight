//! Live verify (Phase 3, D-015): re-fire a recording at the real server
//! and diff answers — the `mcp-cassette verify` pattern.
//!
//! This is the *only* replay mode that executes real tool calls, so it is
//! gated twice: an explicit `--live` flag at the CLI, and per-tool
//! filtering here — tools whose recorded annotations do not claim
//! `readOnlyHint: true` are skipped unless `allow_mutating` is set.
//! Annotations are untrusted hints (MCP blog, 2026-03-16); they filter,
//! they never authorize.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::redact::{RedactPolicy, redact_line};
use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{FrameRow, Result};

/// Options for live verification.
pub struct VerifyOptions {
    /// Also re-fire tools that are not annotated read-only.
    pub allow_mutating: bool,
}

/// Outcome of a live verify run.
///
/// `matched` counts every response that matched the recording, including the
/// ones that only matched after re-redacting the live response;
/// `matched_after_redaction` is the subset of `matched` that needed that
/// fallback. `matched + differed` still covers every checked request.
#[derive(Debug, Default)]
pub struct VerifyReport {
    pub checked: usize,
    pub matched: usize,
    /// Subset of `matched` that matched only after redacting the live response.
    pub matched_after_redaction: usize,
    pub differed: usize,
    pub skipped_mutating: usize,
    pub missing_response: usize,
    /// Human-readable first differences (capped by caller).
    pub diffs: Vec<String>,
}

/// Map tool name → claimed `readOnlyHint` from the latest manifest.
pub fn read_only_map(loaded: &LoadedSession) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let Some(m) = loaded.manifests.last() else {
        return map;
    };
    let Ok(Value::Array(tools)) = serde_json::from_str::<Value>(&m.canonical) else {
        return map;
    };
    for tool in tools {
        if let Some(name) = tool.get("name").and_then(Value::as_str) {
            let ro = tool
                .get("annotations")
                .and_then(|a| a.get("readOnlyHint"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            map.insert(name.to_string(), ro);
        }
    }
    map
}

/// Strip `_meta` members recursively (per-connection metadata differs
/// run to run and must not count as a behavior difference).
pub fn strip_meta(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("_meta");
            for v in map.values_mut() {
                strip_meta(v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_meta),
        _ => {}
    }
}

fn canonical_stripped(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(mut v) => {
            strip_meta(&mut v);
            if let Value::Object(m) = &mut v {
                m.remove("id");
            }
            v.to_string()
        }
        Err(_) => raw.to_string(),
    }
}

/// How a live response compares to the recorded (expected) one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseMatch {
    /// Identical after canonicalization.
    Exact,
    /// Identical once the live response is redacted the way the recording was
    /// at capture time (the recording stores `[REDACTED]` placeholders).
    AfterRedaction,
    /// A real behavioral difference.
    Different,
}

/// Compare a live response with the recorded one.
///
/// The recording was redacted at capture time, so a response that carried a
/// secret then is stored with `[REDACTED]` placeholders while the live server
/// returns the raw secret. A response therefore matches if it is equal as-is,
/// or if redacting the live response makes it equal. The fallback can only
/// bridge spans the redactor replaces with a placeholder, so a difference in
/// any other field still counts as a difference.
fn compare_response(expected_raw: &str, actual_raw: &str) -> ResponseMatch {
    let expected = canonical_stripped(expected_raw);
    if canonical_stripped(actual_raw) == expected {
        return ResponseMatch::Exact;
    }
    let redacted = redact_line(actual_raw, RedactPolicy::Redacted);
    if canonical_stripped(&redacted) == expected {
        return ResponseMatch::AfterRedaction;
    }
    ResponseMatch::Different
}

/// Whether a response id matches the id we sent, accepting servers that echo
/// numeric ids as strings (`1` vs `"1"`).
fn response_id_matches(v: &Value, sent_id: i64) -> bool {
    let Some(id) = v.get("id") else {
        return false;
    };
    *id == serde_json::json!(sent_id) || *id == serde_json::json!(sent_id.to_string())
}

/// Wait for `child` up to `timeout`, then kill and reap it.
///
/// A server that ignores stdin EOF would make a plain `wait()` hang forever;
/// this bounds shutdown to `timeout` (plus the kill/reap itself).
fn wait_or_kill(child: &mut Child, timeout: Duration) -> std::io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return child.wait();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Gate decision for one recorded request.
pub fn should_skip(
    method: Option<&str>,
    tool: Option<&str>,
    read_only: &HashMap<String, bool>,
    allow_mutating: bool,
) -> bool {
    if allow_mutating {
        return false;
    }
    if method == Some("tools/call") {
        return match tool {
            Some(name) => !read_only.get(name).copied().unwrap_or(false),
            None => true,
        };
    }
    false
}

fn expected_response(loaded: &LoadedSession, request_rowid: i64) -> Option<&FrameRow> {
    loaded
        .frames
        .iter()
        .find(|f| f.request_id == Some(request_rowid))
}

/// Re-fire recorded client→server traffic at a live upstream server and
/// diff responses (ignoring `_meta` and ids).
pub fn verify_live(
    loaded: &LoadedSession,
    command: &[String],
    opts: &VerifyOptions,
) -> Result<VerifyReport> {
    if command.is_empty() {
        return Err("verify: empty server command".into());
    }
    let read_only = read_only_map(loaded);
    let mut report = VerifyReport::default();

    let mut child = Command::new(&command[0])
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let mut child_stdin = child.stdin.take().expect("stdin piped");
    let child_stdout = child.stdout.take().expect("stdout piped");

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let reader = BufReader::new(child_stdout);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut next_id: i64 = 1;
    for row in &loaded.frames {
        if row.direction != "c2s" {
            continue;
        }
        if row.kind == "notification" {
            let _ = writeln!(child_stdin, "{}", row.raw);
            let _ = child_stdin.flush();
            continue;
        }
        if row.kind != "request" {
            continue;
        }
        // Gate (D-015): `tools/call` is skipped unless annotated read-only
        // (or --allow-mutating). Non-tools/call methods (tools/list, ping,
        // resources/read) are protocol reads by definition and are always
        // re-fired; recorded notifications are forwarded verbatim because
        // legacy handshakes (notifications/initialized) require them.
        // This is a fail-closed filter for tool execution, not a general
        // egress filter — see docs/explanation/threat-model.md (T4).
        let tool = frame_tool_name(row);
        if should_skip(
            row.method.as_deref(),
            tool.as_deref(),
            &read_only,
            opts.allow_mutating,
        ) {
            report.skipped_mutating += 1;
            continue;
        }
        let Some(expected) = expected_response(loaded, row.rowid) else {
            report.missing_response += 1;
            continue;
        };

        // Send with a fresh id.
        let sent_id = next_id;
        next_id += 1;
        let mut outgoing: Value = serde_json::from_str(&row.raw).unwrap_or(Value::Null);
        outgoing["id"] = serde_json::json!(sent_id);
        if writeln!(child_stdin, "{outgoing}").is_err() {
            break;
        }
        let _ = child_stdin.flush();

        // Await the matching response (skip unrelated notifications).
        let mut actual_raw: Option<String> = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(line) => {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if response_id_matches(&v, sent_id) {
                        actual_raw = Some(line);
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        report.checked += 1;
        match actual_raw {
            Some(actual) => match compare_response(&expected.raw, &actual) {
                ResponseMatch::Exact => report.matched += 1,
                ResponseMatch::AfterRedaction => {
                    report.matched += 1;
                    report.matched_after_redaction += 1;
                }
                ResponseMatch::Different => {
                    report.differed += 1;
                    if report.diffs.len() < 10 {
                        report.diffs.push(format!(
                            "{} (seq {}): response differs from recording",
                            row.method.as_deref().unwrap_or("?"),
                            row.seq
                        ));
                    }
                }
            },
            None => {
                report.differed += 1;
                if report.diffs.len() < 10 {
                    report.diffs.push(format!(
                        "{} (seq {}): no response within timeout",
                        row.method.as_deref().unwrap_or("?"),
                        row.seq
                    ));
                }
            }
        }
    }

    drop(child_stdin);
    let _ = wait_or_kill(&mut child, Duration::from_secs(5));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ManifestRow, SessionRow};

    #[test]
    fn strip_meta_removes_nested_meta_and_keeps_data() {
        let mut v: Value = serde_json::from_str(
            r#"{"result":{"content":[{"type":"text","text":"hi"}],"_meta":{"traceparent":"x"}}}"#,
        )
        .unwrap();
        strip_meta(&mut v);
        assert!(v.get("result").and_then(|r| r.get("_meta")).is_none());
        assert!(v.to_string().contains("hi"));
    }

    #[test]
    fn gating_skips_unannotated_and_mutating_tools() {
        let mut map = HashMap::new();
        map.insert("echo".to_string(), true);
        map.insert("send_email".to_string(), false);
        assert!(!should_skip(Some("tools/list"), None, &map, false));
        assert!(!should_skip(Some("tools/call"), Some("echo"), &map, false));
        assert!(should_skip(
            Some("tools/call"),
            Some("send_email"),
            &map,
            false
        ));
        assert!(should_skip(
            Some("tools/call"),
            Some("unknown"),
            &map,
            false
        ));
        assert!(!should_skip(
            Some("tools/call"),
            Some("send_email"),
            &map,
            true
        ));
    }

    #[test]
    fn read_only_map_from_manifest() {
        let loaded = LoadedSession {
            path: "x.db".into(),
            session: SessionRow {
                id: 1,
                uid: "t-1".into(),
                server_name: "t".into(),
                started_at_us: 0,
                ended_at_us: None,
                transport: "stdio".into(),
                protocol_version: None,
                client_info: None,
                server_info: None,
                command: "fake".into(),
                dropped_records: 0,
            },
            frames: vec![],
            manifests: vec![ManifestRow {
                rowid: 1,
                session_id: 1,
                ts_us: 0,
                hash: "h".into(),
                canonical: r#"[{"name":"echo","annotations":{"readOnlyHint":true}},{"name":"send_email","annotations":{"readOnlyHint":false}}]"#.into(),
                est_tokens: 1,
            }],
        };
        let map = read_only_map(&loaded);
        assert_eq!(map.get("echo"), Some(&true));
        assert_eq!(map.get("send_email"), Some(&false));
    }

    #[test]
    fn redacted_recording_matches_live_secret_but_real_diff_still_differs() {
        // The recording was redacted at capture time; the live server returns
        // the raw secret. Re-redacting the live response must bridge that.
        let expected = r#"{"jsonrpc":"2.0","id":7,"result":{"content":[{"type":"text","text":"[REDACTED]"}],"token":"[REDACTED]"}}"#;
        let actual = r#"{"jsonrpc":"2.0","id":7,"result":{"content":[{"type":"text","text":"sk-1234567890abcdef"}],"token":"sk-1234567890abcdef"}}"#;
        assert_eq!(
            compare_response(expected, actual),
            ResponseMatch::AfterRedaction
        );

        // Same redaction, but a non-secret field changed: still a difference.
        let expected =
            r#"{"id":8,"result":{"content":[{"type":"text","text":"[REDACTED]"}],"status":"ok"}}"#;
        let actual = r#"{"id":8,"result":{"content":[{"type":"text","text":"sk-1234567890abcdef"}],"status":"failed"}}"#;
        assert_eq!(compare_response(expected, actual), ResponseMatch::Different);

        // Unchanged responses are an exact match, not a redaction match.
        assert_eq!(compare_response(expected, expected), ResponseMatch::Exact);
    }

    #[test]
    fn response_id_matches_numeric_and_string_echoes() {
        let numeric: Value = serde_json::json!({"id": 3, "result": {}});
        let string: Value = serde_json::json!({"id": "3", "result": {}});
        assert!(response_id_matches(&numeric, 3));
        assert!(response_id_matches(&string, 3));
        assert!(!response_id_matches(&numeric, 4));
        assert!(!response_id_matches(&serde_json::json!({"result": {}}), 3));
    }

    #[test]
    fn wait_or_kill_returns_within_timeout_for_long_running_child() {
        #[cfg(windows)]
        let mut child = Command::new("cmd")
            .args(["/c", "ping", "-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleeper");
        #[cfg(not(windows))]
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleeper");

        let start = std::time::Instant::now();
        let status = wait_or_kill(&mut child, Duration::from_millis(300)).expect("wait_or_kill");
        let elapsed = start.elapsed();
        assert!(!status.success(), "killed child must not exit successfully");
        assert!(
            elapsed < Duration::from_secs(5),
            "wait_or_kill took {elapsed:?}, expected ~300ms"
        );
    }
}
