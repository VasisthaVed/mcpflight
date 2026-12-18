//! Session export: JSONL transcripts and OpenTelemetry span mapping (P4).
//!
//! Span names and attributes follow the OTel MCP semantic conventions
//! (`mcp.method.name`, `gen_ai.tool.name`, `error.type`,
//! `jsonrpc.request.id`, `network.transport`), so payloads plug into
//! OTLP collectors (Sentry, Datadog, Grafana, …) without competing with
//! them. The OTLP poster uses a raw `TcpStream` HTTP/1.1 request — no HTTP
//! dependency for a loopback collector push.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::{Value, json};

use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{FrameRow, Result, SessionRow, sha256_hex};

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

/// Transport attributes for the captured session: stdio is a pipe; the HTTP
/// capture proxy speaks plain HTTP/1.1 over TCP to a local MCP endpoint.
fn transport_attributes(session: &SessionRow) -> Vec<Value> {
    if session.transport == "http" {
        vec![
            attr_string("network.transport", "tcp"),
            attr_string("network.protocol.name", "http"),
            attr_string("network.protocol.version", "1.1"),
        ]
    } else {
        vec![attr_string("network.transport", "pipe")]
    }
}

/// `params.name` for `prompts/get` (the semconv `gen_ai.prompt.name`).
fn frame_prompt_name(row: &FrameRow) -> Option<String> {
    if row.method.as_deref() != Some("prompts/get") {
        return None;
    }
    let value: Value = serde_json::from_str(&row.raw).ok()?;
    value
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The request id as the semconv wants it: the plain string form
/// (`1` -> `"1"`, `"abc"` -> `abc`), never the JSON-quoted storage form.
fn rpc_id_text(row: &FrameRow) -> Option<String> {
    let stored = row.rpc_id.as_deref()?;
    match serde_json::from_str::<Value>(stored) {
        Ok(Value::String(s)) => Some(s),
        _ => Some(stored.to_string()),
    }
}

/// What the paired response says about one request.
#[derive(Default)]
struct ReqOutcome {
    latency_us: Option<i64>,
    /// JSON-RPC error code (an `error` response).
    error_code: Option<i64>,
    error_message: Option<String>,
    /// `result.isError: true` (the JSON-RPC call succeeded, the tool failed).
    tool_is_error: bool,
}

fn outcomes(loaded: &LoadedSession) -> HashMap<i64, ReqOutcome> {
    let mut map: HashMap<i64, ReqOutcome> = HashMap::new();
    for f in &loaded.frames {
        let Some(req) = f.request_id else {
            continue;
        };
        let outcome = map.entry(req).or_default();
        if let Some(lat) = f.latency_us {
            outcome.latency_us = Some(lat);
        }
        if f.is_error {
            match f.error_code {
                Some(code) => {
                    outcome.error_code = Some(code);
                    if let Ok(v) = serde_json::from_str::<Value>(&f.raw)
                        && let Some(msg) = v.pointer("/error/message").and_then(Value::as_str)
                    {
                        outcome.error_message = Some(msg.to_string());
                    }
                }
                None => outcome.tool_is_error = true,
            }
        }
    }
    map
}

/// W3C trace context carried in `params._meta` (unprefixed keys, SEP-414).
/// Returns `(trace_id, parent_span_id)` when the header is well formed.
fn trace_parent(row: &FrameRow) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(&row.raw).ok()?;
    let header = value
        .get("params")?
        .get("_meta")?
        .get("traceparent")?
        .as_str()?;
    let mut parts = header.split('-');
    let _version = parts.next()?;
    let trace_id = parts.next()?;
    let span_id = parts.next()?;
    let hex = |s: &str, len: usize| {
        s.len() == len && s.chars().all(|c| c.is_ascii_hexdigit()) && s.chars().any(|c| c != '0')
    };
    if hex(trace_id, 32) && hex(span_id, 16) {
        Some((trace_id.to_string(), span_id.to_string()))
    } else {
        None
    }
}

/// Map a session's request frames to OTLP spans (one span per request,
/// duration from its paired response when present).
///
/// Each span models the **initiator** of the exchange (`mcp.client` per the
/// OTel MCP semconv, kind CLIENT): for client->server requests that is the MCP
/// client; for server-initiated ones (legacy sampling/roots) it is the MCP
/// server. A wire tap measures the round trip from the sender, so the
/// initiator's view is the one it can report honestly - the receiver-side
/// `mcp.server` span needs in-process instrumentation to separate processing
/// from transport.
///
/// When the request carries W3C trace context in `_meta`, the span joins the
/// caller's trace (its parent is the caller's span); otherwise every span
/// shares a per-session root trace id.
pub fn spans_for_session(loaded: &LoadedSession) -> Vec<Value> {
    let outcomes = outcomes(loaded);
    let trace_root = &sha256_hex(&loaded.session.uid)[..32];
    let mut spans = Vec::new();
    for f in &loaded.frames {
        if f.kind != "request" {
            continue;
        }
        let method = f.method.clone().unwrap_or_else(|| "unknown".to_string());
        let tool = frame_tool_name(f);
        let prompt = frame_prompt_name(f);
        let span_name = match (&tool, &prompt) {
            (Some(t), _) => format!("{method} {t}"),
            (None, Some(p)) => format!("{method} {p}"),
            (None, None) => method.clone(),
        };
        let span_id_full = sha256_hex(&format!("{}:{}", loaded.session.uid, f.rowid));
        let span_id = &span_id_full[..16];
        let start_ns = (f.ts_us.saturating_mul(1000)) as u64;
        let outcome = outcomes.get(&f.rowid);
        let latency_us = outcome.and_then(|o| o.latency_us).unwrap_or(0);
        let end_ns = start_ns + (latency_us.max(0) as u64) * 1000;
        let (trace_id, parent_span_id) = match trace_parent(f) {
            Some((trace, parent)) => (trace, Some(parent)),
            None => (trace_root.to_string(), None),
        };

        let mut attrs = vec![attr_string("mcp.method.name", &method)];
        attrs.extend(transport_attributes(&loaded.session));
        attrs.push(attr_string("mcp.session.id", &loaded.session.uid));
        if let Some(rpc) = rpc_id_text(f) {
            attrs.push(attr_string("jsonrpc.request.id", &rpc));
        }
        if let Some(proto) = &loaded.session.protocol_version {
            attrs.push(attr_string("mcp.protocol.version", proto));
        }
        if let Some(t) = &tool {
            attrs.push(attr_string("gen_ai.tool.name", t));
            attrs.push(attr_string("gen_ai.operation.name", "execute_tool"));
        }
        if let Some(p) = &prompt {
            attrs.push(attr_string("gen_ai.prompt.name", p));
        }

        let mut status = None;
        if let Some(o) = outcome {
            if let Some(code) = o.error_code {
                let code_text = code.to_string();
                attrs.push(attr_string("rpc.status_code", &code_text));
                attrs.push(attr_string("error.type", &code_text));
                status = Some(json!({
                    "code": 2,
                    "message": o.error_message.clone().unwrap_or_else(|| format!("JSON-RPC error {code}")),
                }));
            } else if o.tool_is_error {
                attrs.push(attr_string("error.type", "_OTHER"));
                status = Some(json!({ "code": 2, "message": "tool error" }));
            }
        }

        let mut span = json!({
            "traceId": trace_id,
            "spanId": span_id,
            "name": span_name,
            "kind": 3,
            "startTimeUnixNano": start_ns.to_string(),
            "endTimeUnixNano": end_ns.to_string(),
            "attributes": attrs,
        });
        // Status is omitted on success: UNSET is the correct default and the
        // semconv forbids instrumentation-set OK.
        if let Some(status) = status {
            span["status"] = status;
        }
        if let Some(parent) = parent_span_id {
            span["parentSpanId"] = Value::String(parent);
        }
        spans.push(span);
    }
    spans
}

/// Resource attributes for a captured session: the captured server is the
/// service, mcpflight is the telemetry producer. Session and protocol ids are
/// span attributes, never resource attributes (semconv).
fn resource_attributes(loaded: &LoadedSession) -> Vec<Value> {
    let mut attrs = vec![
        attr_string("service.name", &loaded.session.server_name),
        attr_string("telemetry.sdk.name", "mcpflight"),
        attr_string("telemetry.sdk.language", "rust"),
        attr_string("telemetry.sdk.version", env!("CARGO_PKG_VERSION")),
    ];
    if let Some(info) = &loaded.session.server_info
        && let Ok(value) = serde_json::from_str::<Value>(info)
        && let Some(version) = value.get("version").and_then(Value::as_str)
    {
        attrs.push(attr_string("service.version", version));
    }
    attrs
}

/// Build a full OTLP/JSON traces payload for one session.
pub fn otlp_payload(loaded: &LoadedSession) -> Value {
    json!({
        "resourceSpans": [{
            "resource": { "attributes": resource_attributes(loaded) },
            "scopeSpans": [{
                "scope": { "name": "mcpflight", "version": env!("CARGO_PKG_VERSION") },
                "spans": spans_for_session(loaded)
            }]
        }]
    })
}

/// Histogram bucket boundaries in seconds, from the OTel MCP semconv.
const DURATION_BUCKETS_S: [f64; 14] = [
    0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0,
];

/// One OTLP/JSON histogram data point with the semconv bucket layout.
fn histogram_point(attributes: Vec<Value>, samples_s: &[f64], start_ns: u64, end_ns: u64) -> Value {
    let mut bucket_counts = vec![0u64; DURATION_BUCKETS_S.len() + 1];
    for sample in samples_s {
        let idx = DURATION_BUCKETS_S
            .iter()
            .position(|bound| sample <= bound)
            .unwrap_or(DURATION_BUCKETS_S.len());
        bucket_counts[idx] += 1;
    }
    json!({
        "attributes": attributes,
        "startTimeUnixNano": start_ns.to_string(),
        "timeUnixNano": end_ns.to_string(),
        "count": samples_s.len().to_string(),
        "sum": samples_s.iter().sum::<f64>(),
        "bucketCounts": bucket_counts.iter().map(u64::to_string).collect::<Vec<_>>(),
        "explicitBounds": DURATION_BUCKETS_S,
        "min": samples_s.iter().copied().fold(f64::INFINITY, f64::min),
        "max": samples_s.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

/// OTLP/JSON metrics payload for one session: the two client-side MCP
/// histograms a tap can honestly observe. Server-side durations need
/// in-process instrumentation - a tap cannot separate processing from
/// transport - so they are deliberately not fabricated.
pub fn metrics_payload(loaded: &LoadedSession) -> Value {
    let outcomes = outcomes(loaded);
    let started_us = loaded.session.started_at_us;
    let ended_us = loaded.session.ended_at_us.unwrap_or_else(|| {
        loaded
            .frames
            .last()
            .map(|f| f.ts_us)
            .unwrap_or(loaded.session.started_at_us)
    });
    let start_ns = started_us.max(0) as u64 * 1000;
    let end_ns = ended_us.max(0) as u64 * 1000;

    // Operation durations grouped by (method, tool, error.type).
    let mut groups: BTreeMap<(String, Option<String>, Option<String>), Vec<f64>> = BTreeMap::new();
    for f in &loaded.frames {
        if f.kind != "request" {
            continue;
        }
        let Some(outcome) = outcomes.get(&f.rowid) else {
            continue;
        };
        let Some(latency_us) = outcome.latency_us else {
            continue;
        };
        let method = f.method.clone().unwrap_or_else(|| "unknown".to_string());
        let tool = frame_tool_name(f);
        let error = outcome
            .error_code
            .map(|c| c.to_string())
            .or_else(|| outcome.tool_is_error.then(|| "_OTHER".to_string()));
        groups
            .entry((method, tool, error))
            .or_default()
            .push(latency_us as f64 / 1_000_000.0);
    }
    let mut operation_points = Vec::new();
    for ((method, tool, error), samples) in groups {
        let mut attrs = vec![attr_string("mcp.method.name", &method)];
        attrs.extend(transport_attributes(&loaded.session));
        if let Some(t) = &tool {
            attrs.push(attr_string("gen_ai.tool.name", t));
            attrs.push(attr_string("gen_ai.operation.name", "execute_tool"));
        }
        if let Some(e) = &error {
            attrs.push(attr_string("error.type", e));
        }
        if let Some(p) = &loaded.session.protocol_version {
            attrs.push(attr_string("mcp.protocol.version", p));
        }
        operation_points.push(histogram_point(attrs, &samples, start_ns, end_ns));
    }

    let session_s = (ended_us - started_us).max(0) as f64 / 1_000_000.0;
    let mut session_attrs = transport_attributes(&loaded.session);
    if let Some(p) = &loaded.session.protocol_version {
        session_attrs.push(attr_string("mcp.protocol.version", p));
    }
    let session_point = histogram_point(session_attrs, &[session_s], start_ns, end_ns);

    json!({
        "resourceMetrics": [{
            "resource": { "attributes": resource_attributes(loaded) },
            "scopeMetrics": [{
                "scope": { "name": "mcpflight", "version": env!("CARGO_PKG_VERSION") },
                "metrics": [
                    {
                        "name": "mcp.client.operation.duration",
                        "description": "The duration of the MCP request or notification as observed on the sender from the time it was sent until the response or ack is received.",
                        "unit": "s",
                        "histogram": { "aggregationTemporality": 1, "dataPoints": operation_points }
                    },
                    {
                        "name": "mcp.client.session.duration",
                        "description": "The duration of the MCP session as observed on the MCP client.",
                        "unit": "s",
                        "histogram": { "aggregationTemporality": 1, "dataPoints": [session_point] }
                    }
                ]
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

/// POST an OTLP JSON payload to `path` on the collector.
fn post_json(host_port: &str, path: &str, payload: &Value) -> Result<()> {
    let body = payload.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = connect_with_timeout(host_port)?;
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
        Err(format!("OTLP collector returned HTTP {status}: {host_port}{path}").into())
    }
}

/// POST an OTLP JSON traces payload to a loopback collector over plain HTTP.
/// Accepts `host:port`, `http://host:port`, or `http://host:port/path` where
/// the host is `localhost` or a loopback IP literal (enforced, F-19).
/// HTTPS and non-loopback hosts are rejected explicitly (no TLS stack and
/// no plaintext egress by design in v0); use `--format otel` JSON export for
/// remote backends.
pub fn post_otlp(endpoint: &str, payload: &Value) -> Result<()> {
    let (host_port, path) = parse_endpoint(endpoint)?;
    post_json(&host_port, &path, payload)
}

/// POST an OTLP JSON metrics payload to the same collector; when the
/// endpoint did not name a path, the default traces path is swapped for the
/// metrics receiver.
pub fn post_otlp_metrics(endpoint: &str, payload: &Value) -> Result<()> {
    let (host_port, path) = parse_endpoint(endpoint)?;
    let path = if path == "/v1/traces" {
        "/v1/metrics".to_string()
    } else {
        path
    };
    post_json(&host_port, &path, payload)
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

        // Success: status is omitted entirely (UNSET is the default and the
        // semconv forbids instrumentation-set OK).
        assert!(spans[0].get("status").is_none());

        let call = &spans[1];
        assert_eq!(call["name"], "tools/call echo");
        assert_eq!(call["status"]["code"], 2);
        let attrs = call["attributes"].as_array().unwrap();
        let keys: Vec<&str> = attrs.iter().filter_map(|a| a["key"].as_str()).collect();
        assert!(keys.contains(&"mcp.method.name"));
        assert!(keys.contains(&"gen_ai.tool.name"));
        assert!(keys.contains(&"mcp.protocol.version"));
        assert!(keys.contains(&"error.type"));
        let error_type = attrs
            .iter()
            .find(|a| a["key"] == "error.type")
            .and_then(|a| a["value"]["stringValue"].as_str());
        assert_eq!(error_type, Some("_OTHER"), "tool errors are not RPC errors");

        // OTLP payload wraps spans under resourceSpans, session id is a span
        // attribute - never a resource attribute.
        let payload = otlp_payload(&l);
        assert_eq!(
            payload["resourceSpans"][0]["scopeSpans"][0]["spans"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let resource = payload["resourceSpans"][0]["resource"]["attributes"]
            .as_array()
            .unwrap();
        assert!(!resource.iter().any(|a| a["key"] == "mcp.session.id"));
    }

    #[test]
    fn span_kind_is_client_for_the_initiator_in_both_directions() {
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
        // semconv: the *initiator* emits `mcp.client` (kind CLIENT) even when
        // the initiator is the MCP server (legacy server->client requests).
        for span in &spans {
            assert_eq!(span["kind"], 3);
        }
        assert_eq!(spans[2]["name"], "sampling/createMessage");
    }

    #[test]
    fn traceparent_in_meta_parents_the_span() {
        let mut l = loaded();
        l.frames[0].raw = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"traceparent":"00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"}}}"#.into();
        let spans = spans_for_session(&l);
        assert_eq!(spans[0]["traceId"], "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(spans[0]["parentSpanId"], "00f067aa0ba902b7");
        // A span without trace context is a root of the per-session trace.
        assert!(spans[1].get("parentSpanId").is_none());
    }

    #[test]
    fn transport_attributes_follow_session_transport() {
        let mut http = loaded();
        http.session.transport = "http".into();
        let spans = spans_for_session(&http);
        let attrs = spans[0]["attributes"].as_array().unwrap();
        let get = |key: &str| {
            attrs
                .iter()
                .find(|a| a["key"] == key)
                .and_then(|a| a["value"]["stringValue"].as_str())
                .map(str::to_string)
        };
        assert_eq!(get("network.transport").as_deref(), Some("tcp"));
        assert_eq!(get("network.protocol.name").as_deref(), Some("http"));

        let stdio = loaded();
        let spans = spans_for_session(&stdio);
        assert!(
            spans[0]["attributes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["key"] == "network.transport" && a["value"]["stringValue"] == "pipe")
        );
    }

    #[test]
    fn metrics_payload_follows_histogram_invariants() {
        let l = loaded();
        let payload = metrics_payload(&l);
        let metrics = payload["resourceMetrics"][0]["scopeMetrics"][0]["metrics"]
            .as_array()
            .unwrap();
        let names: Vec<&str> = metrics.iter().filter_map(|m| m["name"].as_str()).collect();
        assert_eq!(
            names,
            vec![
                "mcp.client.operation.duration",
                "mcp.client.session.duration"
            ]
        );
        let mut operation_samples = 0u64;
        for metric in metrics {
            for point in metric["histogram"]["dataPoints"].as_array().unwrap() {
                let bounds = point["explicitBounds"].as_array().unwrap().len();
                let counts = point["bucketCounts"].as_array().unwrap();
                assert_eq!(counts.len(), bounds + 1, "bucketCounts = bounds + 1");
                let count: u64 = point["count"].as_str().unwrap().parse().unwrap();
                let bucket_sum: u64 = counts
                    .iter()
                    .map(|c| c.as_str().unwrap().parse::<u64>().unwrap())
                    .sum();
                assert_eq!(count, bucket_sum, "count = sum(bucketCounts)");
                if metric["name"] == "mcp.client.operation.duration" {
                    operation_samples += count;
                }
            }
        }
        // Two paired requests (tools/list 2ms, tools/call 5ms) -> two samples.
        assert_eq!(operation_samples, 2);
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
