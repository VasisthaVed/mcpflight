//! Mock replay (Phase 3, D-015): the recording *is* the server.
//!
//! `mcpflight replay` serves a recorded session as a stdio MCP server:
//! requests are matched by method + normalized params (volatile `_meta`,
//! handshake `clientInfo` and redacted values are tolerated), repeated
//! identical calls are answered in recorded order, server notifications
//! recorded while a request was in flight are emitted before that request's
//! response, and anything unrecorded gets a clean JSON-RPC error. The real
//! upstream server is never contacted, so replay can never cause side
//! effects.

use std::io::{BufRead, BufReader, Write};

use serde_json::Value;

use crate::frame::{Direction, Frame, FrameKind};
use crate::stats::LoadedSession;
use crate::store::{FrameRow, Result};

/// Summary of one mock replay run, returned at stdin EOF so the CLI can
/// apply CI gates (`--fail-on-error`, `--max-latency-ms`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplayReport {
    /// Requests answered from the recording (method + canonical params match).
    pub served: usize,
    /// Error responses produced during the run: a served recorded response
    /// that was a JSON-RPC error or carried `isError: true`, or a request the
    /// recording could not answer (mock-generated JSON-RPC error).
    pub errors: usize,
    /// Highest recorded response latency (microseconds) among served
    /// exchanges; `None` when no served response carried a latency.
    pub max_latency_us: Option<i64>,
}

/// One recorded request, its response, and server pushes around it.
pub struct Exchange {
    pub request_idx: usize,
    pub response_idx: Option<usize>,
    /// Server notifications/requests recorded before this exchange's request.
    pub pre_notifications: Vec<usize>,
    /// Server notifications/requests recorded after this exchange's request
    /// but before its response. Emitted between the request and the response.
    pub mid_notifications: Vec<usize>,
}

/// Build exchanges from a session's frames in wire order.
pub fn build_exchanges(frames: &[FrameRow]) -> Vec<Exchange> {
    let mut exchanges: Vec<Exchange> = Vec::new();
    let mut by_request_rowid: std::collections::HashMap<i64, usize> =
        std::collections::HashMap::new();
    let mut pending_pre: Vec<usize> = Vec::new();

    for (idx, f) in frames.iter().enumerate() {
        match (f.direction.as_str(), f.kind.as_str()) {
            ("c2s", "request") => {
                let ex_idx = exchanges.len();
                exchanges.push(Exchange {
                    request_idx: idx,
                    response_idx: None,
                    pre_notifications: std::mem::take(&mut pending_pre),
                    mid_notifications: Vec::new(),
                });
                by_request_rowid.insert(f.rowid, ex_idx);
            }
            ("s2c", "response") | ("s2c", "error") => {
                if let Some(req_rowid) = f.request_id
                    && let Some(&ex_idx) = by_request_rowid.get(&req_rowid)
                {
                    exchanges[ex_idx].response_idx = Some(idx);
                }
                // Unpaired server frames are treated as standalone pushes.
            }
            ("s2c", "notification") | ("s2c", "request") => {
                // Attribute to the most recent unanswered exchange: the server
                // emitted this while that request was in flight, so it belongs
                // between the request and its response. Limitation: with
                // overlapping concurrent requests we cannot tell which one the
                // server was reacting to, so the newest in-flight exchange wins.
                match exchanges.iter().rposition(|ex| ex.response_idx.is_none()) {
                    Some(ex_idx) => exchanges[ex_idx].mid_notifications.push(idx),
                    None => pending_pre.push(idx),
                }
            }
            _ => {}
        }
    }
    exchanges
}

/// Method + params of a request, the inputs to exchange matching.
type RequestShape = (String, Option<Value>);

fn shape_of_row(row: &FrameRow) -> RequestShape {
    let method = row.method.clone().unwrap_or_default();
    let params = serde_json::from_str::<Value>(&row.raw)
        .ok()
        .and_then(|v| v.get("params").cloned());
    (method, params)
}

fn shape_of_line(raw: &str) -> RequestShape {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return (String::new(), None);
    };
    let method = v
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (method, v.get("params").cloned())
}

/// Matching view of params: drop fields that change on every run.
///
/// - `_meta` carries progress tokens and trace ids, which are per-run values.
/// - handshake `clientInfo` names the client process, not the call being made
///   (protocolVersion and capabilities still have to match).
///
/// An object left empty by this normalization is treated as absent, so a
/// recorded call without params still matches a live `{}` or `_meta`-only
/// params.
fn normalize_params(method: &str, params: Option<&Value>) -> Option<Value> {
    let mut params = params?.clone();
    if let Value::Object(map) = &mut params {
        map.remove("_meta");
        if matches!(method, "initialize" | "server/discover") {
            map.remove("clientInfo");
        }
        if map.is_empty() {
            return None;
        }
    }
    Some(params)
}

/// Recorded value matches incoming value, treating a recorded
/// `"[REDACTED]"` string as a wildcard for any incoming value: the redactor
/// replaced a secret only the live client knows. Objects must have the same
/// keys, arrays the same length and elements match positionally; everything
/// else compares exactly.
fn value_matches(recorded: &Value, incoming: &Value) -> bool {
    match (recorded, incoming) {
        (Value::String(r), _) if r == "[REDACTED]" => true,
        (Value::Object(r), Value::Object(i)) => {
            r.len() == i.len()
                && r.iter()
                    .all(|(k, rv)| i.get(k).is_some_and(|iv| value_matches(rv, iv)))
        }
        (Value::Array(r), Value::Array(i)) => {
            r.len() == i.len() && r.iter().zip(i).all(|(rv, iv)| value_matches(rv, iv))
        }
        (r, i) => r == i,
    }
}

fn params_match(method: &str, recorded: Option<&Value>, incoming: Option<&Value>) -> bool {
    match (
        normalize_params(method, recorded),
        normalize_params(method, incoming),
    ) {
        (None, None) => true,
        (Some(r), Some(i)) => value_matches(&r, &i),
        _ => false,
    }
}

fn request_matches(recorded: &FrameRow, method: &str, params: Option<&Value>) -> bool {
    let (recorded_method, recorded_params) = shape_of_row(recorded);
    recorded_method == method && params_match(method, recorded_params.as_ref(), params)
}

/// Find the first unused exchange matching `method` + `params`. Strict-order
/// preference: exchanges are searched in recorded order, identical repeats
/// consume in order (mcp-cassette / mcporter semantics).
pub fn find_exchange(
    frames: &[FrameRow],
    exchanges: &[Exchange],
    used: &[bool],
    method: &str,
    params: Option<&Value>,
) -> Option<usize> {
    exchanges
        .iter()
        .enumerate()
        .find(|(pos, ex)| !used[*pos] && request_matches(&frames[ex.request_idx], method, params))
        .map(|(pos, _)| pos)
}

fn incoming_id(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| v.get("id").cloned())
        .unwrap_or(Value::Null)
}

fn with_id(raw: &str, id: &Value) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(mut v) => {
            v["id"] = id.clone();
            v.to_string()
        }
        Err(_) => raw.to_string(),
    }
}

/// Serve the recording as a mock MCP server on stdio until EOF.
pub fn serve_mock(loaded: &LoadedSession) -> Result<ReplayReport> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    serve_mock_stream(loaded, BufReader::new(stdin.lock()), stdout.lock())
}

/// Serve the recording from `reader` to `out` until EOF, tallying a
/// [`ReplayReport`]. Split from [`serve_mock`] so the tally is testable
/// without touching the process's real stdio.
fn serve_mock_stream(
    loaded: &LoadedSession,
    mut reader: impl BufRead,
    mut out: impl Write,
) -> Result<ReplayReport> {
    let frames = &loaded.frames;
    let exchanges = build_exchanges(frames);
    let mut used = vec![false; exchanges.len()];
    let mut report = ReplayReport::default();

    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        // `parse_bytes` keeps invalid UTF-8 as an Invalid frame instead of
        // failing, so a malformed client line can never kill the mock.
        let Some(frame) = Frame::parse_bytes(Direction::ClientToServer, &buf) else {
            continue;
        };
        if frame.kind != FrameKind::Request {
            continue; // notifications need no answer
        }
        let (method, params) = shape_of_line(&frame.raw);
        let id = incoming_id(&frame.raw);
        match find_exchange(frames, &exchanges, &used, &method, params.as_ref()) {
            Some(ex_idx) => {
                used[ex_idx] = true;
                report.served += 1;
                let exchange = &exchanges[ex_idx];
                for &nidx in exchange
                    .pre_notifications
                    .iter()
                    .chain(&exchange.mid_notifications)
                {
                    writeln!(out, "{}", frames[nidx].raw)?;
                }
                match exchange.response_idx {
                    Some(ridx) => {
                        let response = &frames[ridx];
                        // `is_error` is the recorded classification: JSON-RPC
                        // error or a tool result with `isError: true`.
                        if response.is_error {
                            report.errors += 1;
                        }
                        if let Some(latency_us) = response.latency_us {
                            report.max_latency_us = Some(
                                report
                                    .max_latency_us
                                    .map_or(latency_us, |max| max.max(latency_us)),
                            );
                        }
                        writeln!(out, "{}", with_id(&response.raw, &id))?;
                    }
                    None => {
                        report.errors += 1;
                        writeln!(
                            out,
                            "{}",
                            serde_json::json!({
                                "jsonrpc": "2.0", "id": id,
                                "error": {"code": -32000, "message": "mcpflight replay: recorded request had no response"}
                            })
                        )?;
                    }
                }
            }
            None => {
                report.errors += 1;
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": {"code": -32000, "message": format!("mcpflight replay: no recorded response for {} (strict mock replay)", frame.method.as_deref().unwrap_or("?"))}
                    })
                )?;
            }
        }
        out.flush()?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SessionRow;

    fn row(
        seq: i64,
        dir: &str,
        kind: &str,
        method: Option<&str>,
        raw: &str,
        req: Option<i64>,
    ) -> FrameRow {
        let _ = dir;
        FrameRow {
            rowid: seq + 1,
            session_id: 1,
            seq,
            ts_us: seq * 1000,
            direction: dir.into(),
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: Some(seq.to_string()),
            request_id: req,
            latency_us: None,
            result_type: None,
            is_error: false,
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.into(),
        }
    }

    fn frames() -> Vec<FrameRow> {
        vec![
            row(
                0,
                "c2s",
                "request",
                Some("tools/list"),
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
                None,
            ),
            row(
                1,
                "s2c",
                "notification",
                None,
                r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#,
                None,
            ),
            row(
                2,
                "s2c",
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
                Some(1),
            ),
            row(
                3,
                "c2s",
                "request",
                Some("tools/call"),
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#,
                None,
            ),
            row(
                4,
                "s2c",
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[]}}"#,
                Some(4),
            ),
        ]
    }

    #[test]
    fn notification_between_request_and_response_is_emitted_before_response() {
        let f = frames();
        let ex = build_exchanges(&f);
        assert_eq!(ex.len(), 2);
        assert_eq!(ex[0].response_idx, Some(2));
        // The notification recorded between the list request and its response
        // belongs to that exchange, not to the next one.
        assert!(ex[0].pre_notifications.is_empty());
        assert_eq!(ex[0].mid_notifications, vec![1]);
        assert!(ex[1].pre_notifications.is_empty());

        let input = format!(
            "{}\n",
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{}}"#
        );
        let mut out = Vec::new();
        serve_mock_stream(&loaded(f), input.as_bytes(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].contains("list_changed"), "{text}");
        assert!(lines[1].contains(r#""id":10"#), "{text}");
    }

    #[test]
    fn strict_matching_consumes_in_order() {
        let f = frames();
        let ex = build_exchanges(&f);
        let mut used = vec![false; ex.len()];
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":99,"method":"tools/call","params":{"arguments":{"text":"hi"},"name":"echo"}}"#,
        );
        // Key-order differences in params must not matter.
        let found = find_exchange(&f, &ex, &used, &method, params.as_ref());
        assert_eq!(found, Some(1));
        used[1] = true;
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            None
        );
    }

    #[test]
    fn meta_in_incoming_params_still_matches() {
        let f = frames();
        let ex = build_exchanges(&f);
        let used = vec![false; ex.len()];
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"},"_meta":{"progressToken":"abc","traceparent":"00-xyz"}}}"#,
        );
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            Some(1)
        );
    }

    #[test]
    fn initialize_matches_ignoring_client_info() {
        let f = vec![
            row(
                0,
                "c2s",
                "request",
                Some("initialize"),
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"recorder","version":"0"}}}"#,
                None,
            ),
            row(
                1,
                "s2c",
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                Some(1),
            ),
        ];
        let ex = build_exchanges(&f);
        let used = vec![false; ex.len()];
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":9,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"live-client","version":"9.9"}}}"#,
        );
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            Some(0)
        );

        // A different protocolVersion is still a mismatch.
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":9,"method":"initialize","params":{"protocolVersion":"1999-01-01","capabilities":{},"clientInfo":{"name":"live-client","version":"9.9"}}}"#,
        );
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            None
        );
    }

    #[test]
    fn redacted_argument_matches_any_secret_but_not_a_different_recorded_value() {
        let f = vec![
            row(
                0,
                "c2s",
                "request",
                Some("tools/call"),
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"login","arguments":{"token":"[REDACTED]"}}}"#,
                None,
            ),
            row(
                1,
                "s2c",
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                Some(1),
            ),
            row(
                2,
                "c2s",
                "request",
                Some("tools/call"),
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"login","arguments":{"token":"recorded-literal"}}}"#,
                None,
            ),
            row(
                3,
                "s2c",
                "response",
                None,
                r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
                Some(3),
            ),
        ];
        let ex = build_exchanges(&f);
        let mut used = vec![false; ex.len()];

        // A live secret matches the redacted recording.
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"login","arguments":{"token":"s3cr3t"}}}"#,
        );
        let found = find_exchange(&f, &ex, &used, &method, params.as_ref());
        assert_eq!(found, Some(0));
        used[0] = true;

        // The same live value does NOT match a non-redacted recording.
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            None
        );

        // The recorded literal matches exactly.
        let (method, params) = shape_of_line(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"login","arguments":{"token":"recorded-literal"}}}"#,
        );
        assert_eq!(
            find_exchange(&f, &ex, &used, &method, params.as_ref()),
            Some(1)
        );
    }

    #[test]
    fn invalid_utf8_input_is_skipped_not_fatal() {
        let f = frames();
        let mut input = b"\xff\xfe not utf-8\n".to_vec();
        input.extend_from_slice(br#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{}}"#);
        input.push(b'\n');
        let mut out = Vec::new();
        let report = serve_mock_stream(&loaded(f), input.as_slice(), &mut out).unwrap();
        assert_eq!(report.served, 1);
        assert_eq!(report.errors, 0);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(r#""id":10"#), "{text}");
    }

    #[test]
    fn with_id_rewrites_response_id() {
        let out = with_id(
            r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
            &serde_json::json!("abc"),
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["id"], "abc");
    }

    fn loaded(frames: Vec<FrameRow>) -> LoadedSession {
        LoadedSession {
            path: std::path::PathBuf::from("test.db"),
            session: SessionRow {
                id: 1,
                uid: "x-1".into(),
                server_name: "x".into(),
                started_at_us: 0,
                ended_at_us: None,
                transport: "stdio".into(),
                protocol_version: None,
                client_info: None,
                server_info: None,
                command: "fake".into(),
                dropped_records: 0,
            },
            frames,
            manifests: Vec::new(),
        }
    }

    #[test]
    fn session_row_unused_but_constructible() {
        let _s = SessionRow {
            id: 1,
            uid: "x-1".into(),
            server_name: "x".into(),
            started_at_us: 0,
            ended_at_us: None,
            transport: "stdio".into(),
            protocol_version: None,
            client_info: None,
            server_info: None,
            command: "fake".into(),
            dropped_records: 0,
        };
    }

    #[test]
    fn serve_reports_served_count_and_max_latency() {
        let mut f = frames();
        f[2].latency_us = Some(1500); // tools/list response
        f[4].latency_us = Some(250); // echo response
        let input = format!(
            "{}\n{}\n",
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#
        );
        let mut out = Vec::new();
        let report = serve_mock_stream(&loaded(f), input.as_bytes(), &mut out).unwrap();

        assert_eq!(report.served, 2);
        assert_eq!(report.errors, 0);
        assert_eq!(report.max_latency_us, Some(1500));
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(r#""id":10"#), "id rewrite: {text}");
        assert!(text.contains(r#""id":11"#), "id rewrite: {text}");
    }

    #[test]
    fn serve_counts_error_responses() {
        let mut f = frames();
        f[4].is_error = true; // tool result with isError: true
        f[4].latency_us = Some(700);
        let input = format!(
            "{}\n",
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#
        );
        let mut out = Vec::new();
        let report = serve_mock_stream(&loaded(f), input.as_bytes(), &mut out).unwrap();

        assert_eq!(report.served, 1);
        assert_eq!(report.errors, 1);
        assert_eq!(report.max_latency_us, Some(700));
    }

    #[test]
    fn serve_counts_unmatched_and_unanswered_requests() {
        let mut f = frames();
        f[2].request_id = None; // tools/list request now has no paired response
        let input = format!(
            "{}\n{}\n",
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"missing","arguments":{}}}"#
        );
        let mut out = Vec::new();
        let report = serve_mock_stream(&loaded(f), input.as_bytes(), &mut out).unwrap();

        assert_eq!(report.served, 1);
        assert_eq!(report.errors, 2); // no recorded response + no matching exchange
        assert_eq!(report.max_latency_us, None);
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("mcpflight replay:").count(), 2, "{text}");
    }
}
