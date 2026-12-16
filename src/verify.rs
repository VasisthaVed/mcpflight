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
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::redact::{RedactPolicy, redact_line, redact_line_keyed};
use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{FrameRow, Result, canonical_value, hmac_sha256_hex, sha256_hex};
use crate::tree::ProcessTree;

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
fn compare_response(expected_raw: &str, actual_raw: &str, key: Option<&[u8]>) -> ResponseMatch {
    let expected = canonical_stripped(expected_raw);
    if canonical_stripped(actual_raw) == expected {
        return ResponseMatch::Exact;
    }
    // Keyed first (P3-5 recordings), then plain (legacy recordings whose
    // placeholders carry no key digest).
    if let Some(k) = key {
        let redacted = redact_line_keyed(actual_raw, RedactPolicy::Redacted, Some(k));
        if canonical_stripped(&redacted) == expected {
            return ResponseMatch::AfterRedaction;
        }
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

/// Forward newline-delimited lines from `reader` to `tx` until EOF.
///
/// Byte-based like the relay pump (F-18): `BufRead::lines` returns
/// `InvalidData` on the first non-UTF-8 line and would disconnect the whole
/// verification. Here invalid bytes degrade to U+FFFD for that line only and
/// the stream continues; JSON parsing downstream rejects the lossy line.
fn pump_lines<R: std::io::Read>(reader: R, tx: mpsc::Sender<String>) {
    let mut reader = BufReader::new(reader);
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break, // EOF
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf)
                    .trim_end_matches(['\r', '\n'])
                    .to_string();
                if tx.send(line).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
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

/// Outcome of a no-call drift check (P3-8).
#[derive(Debug)]
pub struct DriftReport {
    /// True when the live manifest differs from the latest recorded one.
    pub drifted: bool,
    /// Hash of the latest recorded manifest in the session.
    pub recorded_hash: String,
    /// Candidate hashes computed for the live manifest (see
    /// `manifest_hash_candidates`); the first is the keyed identity when a
    /// key is installed.
    pub live_hashes: Vec<String>,
    /// Number of tools the live server advertised.
    pub tool_count: usize,
}

/// Candidate identity hashes for a live `tools` array, covering every way a
/// recording could have hashed it (D-033): keyed HMAC over the unredacted
/// canonical form, unkeyed sha256 of the redacted form, and unkeyed sha256
/// of the unredacted form (a `full`-capture fallback session).
pub fn manifest_hash_candidates(tools: &Value, key: Option<&[u8]>) -> Vec<String> {
    let unredacted = canonical_value(tools);
    let mut out = Vec::new();
    if let Some(k) = key {
        out.push(hmac_sha256_hex(k, &unredacted));
    }
    out.push(sha256_hex(&redact_line(
        &unredacted,
        RedactPolicy::Redacted,
    )));
    out.push(sha256_hex(&unredacted));
    out
}

/// No-call drift check (P3-8): spawn the server, ask only for its tool list,
/// and compare identities against the latest recorded manifest. No recorded
/// call is ever re-fired, so this is safe to run in CI against production
/// servers - unlike `--live` verify.
pub fn drift_check(loaded: &LoadedSession, command: &[String]) -> Result<DriftReport> {
    if command.is_empty() {
        return Err("verify: empty server command".into());
    }
    let Some(recorded) = loaded.manifests.last() else {
        return Err(
            "verify: no tools/list manifest recorded in this session; nothing to drift-check against"
                .into(),
        );
    };
    let recorded_hash = recorded.hash.clone();
    let key = crate::config::load_key();

    let (mut child, tree) = ProcessTree::spawn(
        Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )?;
    let mut child_stdin = child.stdin.take().expect("stdin piped");
    let child_stdout = child.stdout.take().expect("stdout piped");
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || pump_lines(child_stdout, tx));

    // Minimal handshake, then ask for the tool list. Any response carrying
    // `result.tools` wins, so both spec eras work without assuming one.
    let mut send = |line: &str| -> Result<()> {
        writeln!(child_stdin, "{line}")?;
        child_stdin.flush()?;
        Ok(())
    };
    send(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"mcpflight-drift-check","version":"0.1"}}}"#,
    )?;
    send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)?;
    send(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#)?;

    let mut live_tools: Option<Value> = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(line) => {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && let Some(tools) = v.get("result").and_then(|r| r.get("tools"))
                    && tools.is_array()
                {
                    live_tools = Some(tools.clone());
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(child_stdin);
    let _ = tree.terminate(&mut child);

    let Some(tools) = live_tools else {
        return Err("verify: live server never returned a tools/list result".into());
    };
    let tool_count = tools.as_array().map(|a| a.len()).unwrap_or(0);
    let live_hashes = manifest_hash_candidates(&tools, key.as_deref());
    Ok(DriftReport {
        drifted: !live_hashes.contains(&recorded_hash),
        recorded_hash,
        live_hashes,
        tool_count,
    })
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
    // Keyed placeholders (P3-5): the same per-install key used at capture
    // time, when one is installed.
    let manifest_key = crate::config::load_key();
    let mut report = VerifyReport::default();

    // Spawn under a process tree (F-18): a verified server that spawns
    // helpers must not leave them running when verification ends.
    let (mut child, tree) = ProcessTree::spawn(
        Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )?;
    let mut child_stdin = child.stdin.take().expect("stdin piped");
    let child_stdout = child.stdout.take().expect("stdout piped");

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || pump_lines(child_stdout, tx));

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

        // Send with a fresh id. A failed write means the server is gone:
        // verification did not happen, which is an error verdict - never a
        // clean Ok(report) that could exit 0 with nothing checked (F-18).
        let sent_id = next_id;
        next_id += 1;
        let mut outgoing: Value = serde_json::from_str(&row.raw).unwrap_or(Value::Null);
        outgoing["id"] = serde_json::json!(sent_id);
        if writeln!(child_stdin, "{outgoing}").is_err() || child_stdin.flush().is_err() {
            drop(child_stdin);
            let _ = tree.terminate(&mut child);
            return Err(format!(
                "verify: server stopped accepting requests after {} checked request(s) (seq {})",
                report.checked, row.seq
            )
            .into());
        }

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
            Some(actual) => match compare_response(&expected.raw, &actual, manifest_key.as_deref())
            {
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
    // Graceful phase: give the server up to 5 s to exit on stdin EOF, then
    // terminate the whole tree unconditionally - helpers that outlive a
    // cleanly-exited server are reaped too (F-17/F-18).
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => break,
        }
    }
    let _ = tree.terminate(&mut child);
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
            compare_response(expected, actual, None),
            ResponseMatch::AfterRedaction
        );

        // Same redaction, but a non-secret field changed: still a difference.
        let expected =
            r#"{"id":8,"result":{"content":[{"type":"text","text":"[REDACTED]"}],"status":"ok"}}"#;
        let actual = r#"{"id":8,"result":{"content":[{"type":"text","text":"sk-1234567890abcdef"}],"status":"failed"}}"#;
        assert_eq!(
            compare_response(expected, actual, None),
            ResponseMatch::Different
        );

        // Unchanged responses are an exact match, not a redaction match.
        assert_eq!(
            compare_response(expected, expected, None),
            ResponseMatch::Exact
        );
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
    fn drift_candidates_cover_keyed_redacted_and_unredacted_identities() {
        // Mirrors capture (D-033): the same tools array hashed three ways.
        // A change confined to a redacted field moves the keyed and
        // unredacted candidates but not the redacted one.
        let t1: Value = serde_json::from_str(
            r#"[{"name":"t","description":"d","inputSchema":{"type":"object"},"token":"aaaa1111"}]"#,
        )
        .unwrap();
        let t2: Value = serde_json::from_str(
            r#"[{"name":"t","description":"d","inputSchema":{"type":"object"},"token":"bbbb2222"}]"#,
        )
        .unwrap();
        let key = b"test-key";

        let c1 = manifest_hash_candidates(&t1, Some(key));
        let c2 = manifest_hash_candidates(&t2, Some(key));
        assert_eq!(c1.len(), 3, "keyed session yields three candidates");
        assert_ne!(c1[0], c2[0], "keyed HMAC must see through redaction");
        assert_eq!(c1[1], c2[1], "redacted-form hash is blind to the change");
        assert_ne!(c1[2], c2[2], "unredacted hash sees the change");

        // No key installed (fallback recordings): two candidates.
        let bare = manifest_hash_candidates(&t1, None);
        assert_eq!(bare.len(), 2);
        assert_eq!(bare[0], c1[1], "fallback recorded identity is still found");
        assert_eq!(bare[1], c1[2]);

        // A recorded keyed hash matching any candidate means "no drift".
        assert!(c1.contains(&c1[0]));
        assert!(
            !c2.contains(&c1[0]),
            "changed secret field drifts the keyed identity"
        );
    }

    #[test]
    fn pump_lines_survives_invalid_utf8_and_reaches_later_lines() {
        // F-18: BufRead::lines() errors on the first invalid-UTF-8 line and
        // disconnects; the byte-based pump must deliver later lines intact.
        let data: &[u8] = b"\xff\xfe not utf8\n{\"id\":1,\"result\":{}}\npartial";
        let (tx, rx) = mpsc::channel();
        pump_lines(std::io::Cursor::new(data), tx);
        let lines: Vec<String> = rx.iter().collect();
        assert_eq!(lines.len(), 3, "all lines forwarded: {lines:?}");
        assert!(
            lines[0].contains('\u{fffd}'),
            "lossy first line: {}",
            lines[0]
        );
        assert_eq!(lines[1], "{\"id\":1,\"result\":{}}");
        assert_eq!(lines[2], "partial");
    }

    #[test]
    fn verify_live_errors_when_the_server_is_immediately_dead() {
        // A server that exits at once must produce an error verdict, never
        // Ok(report) with checked=0 (which cmd_verify would exit 0 on).
        #[cfg(windows)]
        let dead: Vec<String> = vec!["cmd".into(), "/c".into(), "exit".into(), "3".into()];
        #[cfg(not(windows))]
        let dead: Vec<String> = vec!["false".to_string()];

        let frame = |rowid: i64,
                     seq: i64,
                     direction: &str,
                     kind: &str,
                     method: Option<&str>,
                     request_id: Option<i64>,
                     raw: &str| FrameRow {
            rowid,
            session_id: 1,
            seq,
            ts_us: 1000 + seq,
            direction: direction.into(),
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: Some("1".into()),
            request_id,
            latency_us: None,
            result_type: None,
            is_error: false,
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.into(),
        };
        let loaded = LoadedSession {
            path: "x.db".into(),
            session: SessionRow {
                id: 1,
                uid: "dead-1".into(),
                server_name: "t".into(),
                started_at_us: 0,
                ended_at_us: Some(9999),
                transport: "stdio".into(),
                protocol_version: None,
                client_info: None,
                server_info: None,
                command: "fake".into(),
                dropped_records: 0,
            },
            frames: vec![
                frame(
                    1,
                    0,
                    "c2s",
                    "request",
                    Some("tools/list"),
                    None,
                    r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
                ),
                frame(
                    2,
                    1,
                    "s2c",
                    "response",
                    None,
                    Some(1),
                    r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
                ),
                frame(
                    3,
                    2,
                    "c2s",
                    "request",
                    Some("tools/list"),
                    None,
                    r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
                ),
                frame(
                    4,
                    3,
                    "s2c",
                    "response",
                    None,
                    Some(3),
                    r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
                ),
            ],
            manifests: vec![],
        };

        let result = verify_live(
            &loaded,
            &dead,
            &VerifyOptions {
                allow_mutating: false,
            },
        );
        match result {
            Err(e) => assert!(format!("{e}").contains("stopped accepting"), "got: {e}"),
            Ok(report) => panic!(
                "dead server must be an error verdict, got Ok(checked={}, differed={})",
                report.checked, report.differed
            ),
        }
    }
}
