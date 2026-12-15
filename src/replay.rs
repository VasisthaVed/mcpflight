//! Mock replay (Phase 3, D-015): the recording *is* the server.
//!
//! `mcpflight replay` serves a recorded session as a stdio MCP server:
//! requests are matched by method + canonical arguments, repeated
//! identical calls are answered in recorded order, server notifications
//! recorded before a response are emitted at the same anchor, and
//! anything unrecorded gets a clean JSON-RPC error. The real upstream
//! server is never contacted, so replay can never cause side effects.

use std::io::{BufRead, BufReader, Write};

use serde_json::Value;

use crate::frame::{Direction, Frame, FrameKind};
use crate::stats::LoadedSession;
use crate::store::{FrameRow, Result};

/// One recorded request, its response, and notifications emitted before it.
pub struct Exchange {
    pub request_idx: usize,
    pub response_idx: Option<usize>,
    pub pre_notifications: Vec<usize>,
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
                pending_pre.push(idx);
            }
            _ => {}
        }
    }
    exchanges
}

/// Canonical match key for a request: method + canonical params JSON.
pub fn request_key(method: &str, params: Option<&Value>) -> String {
    let p = params.map(|v| v.to_string()).unwrap_or_default();
    format!("{method}\n{p}")
}

fn key_of_row(row: &FrameRow) -> String {
    let method = row.method.clone().unwrap_or_default();
    let params = serde_json::from_str::<Value>(&row.raw)
        .ok()
        .and_then(|v| v.get("params").cloned());
    request_key(&method, params.as_ref())
}

fn key_of_line(raw: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return String::new();
    };
    let method = v.get("method").and_then(Value::as_str).unwrap_or("");
    request_key(method, v.get("params"))
}

/// Find the first unused exchange matching `key`. Strict-order preference:
/// exchanges are searched in recorded order, identical repeats consume in
/// order (mcp-cassette / mcporter semantics).
pub fn find_exchange(
    frames: &[FrameRow],
    exchanges: &[Exchange],
    used: &[bool],
    key: &str,
) -> Option<usize> {
    exchanges
        .iter()
        .enumerate()
        .find(|(pos, ex)| !used[*pos] && key_of_row(&frames[ex.request_idx]) == key)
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
pub fn serve_mock(loaded: &LoadedSession) -> Result<()> {
    let frames = &loaded.frames;
    let exchanges = build_exchanges(frames);
    let mut used = vec![false; exchanges.len()];

    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let Some(frame) = Frame::parse(Direction::ClientToServer, &line) else {
            continue;
        };
        if frame.kind != FrameKind::Request {
            continue; // notifications need no answer
        }
        let key = key_of_line(&frame.raw);
        let id = incoming_id(&frame.raw);
        match find_exchange(frames, &exchanges, &used, &key) {
            Some(ex_idx) => {
                used[ex_idx] = true;
                let exchange = &exchanges[ex_idx];
                for &nidx in &exchange.pre_notifications {
                    writeln!(out, "{}", frames[nidx].raw)?;
                }
                match exchange.response_idx {
                    Some(ridx) => writeln!(out, "{}", with_id(&frames[ridx].raw, &id))?,
                    None => writeln!(
                        out,
                        "{}",
                        serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32000, "message": "mcpflight replay: recorded request had no response"}
                        })
                    )?,
                }
            }
            None => writeln!(
                out,
                "{}",
                serde_json::json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": {"code": -32000, "message": format!("mcpflight replay: no recorded response for {} (strict mock replay)", frame.method.as_deref().unwrap_or("?"))}
                })
            )?,
        }
        out.flush()?;
    }
    Ok(())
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
    fn builds_exchanges_with_pre_notifications() {
        let f = frames();
        let ex = build_exchanges(&f);
        assert_eq!(ex.len(), 2);
        assert_eq!(ex[0].response_idx, Some(2));
        // The notification recorded between list request and response is
        // anchored to the *next* exchange in our wire-order model.
        assert_eq!(ex[1].pre_notifications, vec![1]);
    }

    #[test]
    fn strict_matching_consumes_in_order() {
        let f = frames();
        let ex = build_exchanges(&f);
        let mut used = vec![false; ex.len()];
        let key = key_of_line(
            r#"{"jsonrpc":"2.0","id":99,"method":"tools/call","params":{"arguments":{"text":"hi"},"name":"echo"}}"#,
        );
        // Key-order differences in params must not matter (canonicalization).
        let found = find_exchange(&f, &ex, &used, &key);
        assert_eq!(found, Some(1));
        used[1] = true;
        assert_eq!(find_exchange(&f, &ex, &used, &key), None);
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
        };
    }
}
