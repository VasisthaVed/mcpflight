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
use std::net::TcpStream;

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

        spans.push(json!({
            "traceId": trace_id,
            "spanId": span_id,
            "name": span_name,
            "kind": 3, // SPAN_KIND_CLIENT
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

/// POST an OTLP JSON payload to a collector endpoint over plain HTTP.
/// Accepts `host:port`, `http://host:port`, or `http://host:port/path`.
/// HTTPS is rejected explicitly (no TLS stack by design in v0).
pub fn post_otlp(endpoint: &str, payload: &Value) -> Result<()> {
    let (host_port, path) = parse_endpoint(endpoint)?;
    let body = payload.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(&host_port)?;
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
    match ep.split_once('/') {
        Some((host, rest)) => Ok((host.to_string(), format!("/{rest}"))),
        None => Ok((ep.to_string(), "/v1/traces".to_string())),
    }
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
    use crate::stats::LoadedSession;
    use crate::store::{FrameRow, SessionRow};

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
    }
}
