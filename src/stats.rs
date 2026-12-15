//! Aggregation over recorded sessions: latency percentiles, error rates,
//! and the **context tax** — estimated tokens of tool definitions per
//! server/tool, measured from captured `tools/list` payloads (D-016).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::store::{FrameRow, ManifestRow, Result, SessionRow, Store};

/// Estimate tokens with the `o200k_base` BPE (the encoding used by
/// GPT-4o/GPT-5-class models; a documented proxy for other tokenizers,
/// ±~10%). Always label the estimator when surfacing numbers.
pub fn estimate_tokens(text: &str) -> usize {
    tiktoken_rs::o200k_base_singleton()
        .encode_ordinary(text)
        .len()
}

/// One tool's share of the context tax.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolCost {
    pub name: String,
    pub est_tokens: usize,
}

/// Context tax for a session: token estimates from its latest manifest.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContextTax {
    pub total_est_tokens: usize,
    pub manifest_hash: String,
    pub tools: Vec<ToolCost>,
    /// Always this label in user-facing output (D-016).
    pub estimator: String,
}

/// Aggregated statistics for one session.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionStats {
    pub uid: String,
    pub server_name: String,
    pub started_at_us: i64,
    pub frames: usize,
    pub requests: usize,
    pub tool_calls: usize,
    pub errors: usize,
    pub latency_p50_us: Option<i64>,
    pub latency_p95_us: Option<i64>,
    pub distinct_tools: Vec<String>,
    pub context_tax: Option<ContextTax>,
}

/// A session loaded from disk: identity + frames + manifests.
#[derive(Clone)]
pub struct LoadedSession {
    pub path: PathBuf,
    pub session: SessionRow,
    pub frames: Vec<FrameRow>,
    pub manifests: Vec<ManifestRow>,
}

impl LoadedSession {
    pub fn stats(&self) -> SessionStats {
        compute_stats(&self.session, &self.frames, &self.manifests)
    }
}

/// Percentile over a sorted-as-given slice (nearest-rank, ceil).
pub fn percentile(values: &[i64], p: f64) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (p * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    Some(sorted[idx])
}

/// Extract `params.name` from a `tools/call` frame row.
pub fn frame_tool_name(row: &FrameRow) -> Option<String> {
    if row.method.as_deref() != Some("tools/call") {
        return None;
    }
    let value: Value = serde_json::from_str(&row.raw).ok()?;
    value
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Per-tool token estimates from a manifest's canonical tools JSON.
pub fn context_tax_for_manifest(manifest: &ManifestRow) -> Option<ContextTax> {
    let tools: Value = serde_json::from_str(&manifest.canonical).ok()?;
    let tools = tools.as_array()?;
    let mut costs = Vec::new();
    let mut total = 0usize;
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("<unnamed>")
            .to_string();
        let mut subset = serde_json::Map::new();
        for key in ["name", "description", "input_schema"] {
            if let Some(v) = tool.get(key) {
                subset.insert(key.to_string(), v.clone());
            }
        }
        // Also accept the MCP-native inputSchema spelling.
        if !subset.contains_key("input_schema")
            && let Some(v) = tool.get("inputSchema")
        {
            subset.insert("input_schema".to_string(), v.clone());
        }
        let canonical = Value::Object(subset).to_string();
        let tokens = estimate_tokens(&canonical);
        total += tokens;
        costs.push(ToolCost {
            name,
            est_tokens: tokens,
        });
    }
    costs.sort_by(|a, b| b.est_tokens.cmp(&a.est_tokens).then(a.name.cmp(&b.name)));
    Some(ContextTax {
        total_est_tokens: total,
        manifest_hash: manifest.hash.clone(),
        tools: costs,
        estimator: "o200k_base (estimate)".to_string(),
    })
}

/// Compute stats for one loaded session from in-memory rows.
pub fn compute_stats(
    session: &SessionRow,
    frames: &[FrameRow],
    manifests: &[ManifestRow],
) -> SessionStats {
    let requests = frames.iter().filter(|f| f.kind == "request").count();
    let tool_calls = frames
        .iter()
        .filter(|f| f.method.as_deref() == Some("tools/call"))
        .count();
    let errors = frames.iter().filter(|f| f.is_error).count();
    let latencies: Vec<i64> = frames.iter().filter_map(|f| f.latency_us).collect();

    let mut tool_counts: BTreeMap<String, usize> = BTreeMap::new();
    for f in frames {
        if let Some(name) = frame_tool_name(f) {
            *tool_counts.entry(name).or_default() += 1;
        }
    }

    SessionStats {
        uid: session.uid.clone(),
        server_name: session.server_name.clone(),
        started_at_us: session.started_at_us,
        frames: frames.len(),
        requests,
        tool_calls,
        errors,
        latency_p50_us: percentile(&latencies, 0.50),
        latency_p95_us: percentile(&latencies, 0.95),
        distinct_tools: tool_counts.into_keys().collect(),
        context_tax: manifests.last().and_then(context_tax_for_manifest),
    }
}

/// Human-readable stats block for one session.
pub fn format_stats_text(s: &SessionStats) -> String {
    let mut out = String::new();
    out.push_str(&format!("{} ({})\n", s.server_name, s.uid));
    out.push_str(&format!(
        "  frames={} requests={} tool_calls={} errors={}\n",
        s.frames, s.requests, s.tool_calls, s.errors
    ));
    match (s.latency_p50_us, s.latency_p95_us) {
        (Some(p50), Some(p95)) => {
            out.push_str(&format!(
                "  latency p50={:.1}ms p95={:.1}ms\n",
                p50 as f64 / 1000.0,
                p95 as f64 / 1000.0
            ));
        }
        _ => out.push_str("  latency n/a (no paired responses)\n"),
    }
    if !s.distinct_tools.is_empty() {
        out.push_str(&format!("  tools: {}\n", s.distinct_tools.join(", ")));
    }
    match &s.context_tax {
        Some(tax) => {
            out.push_str(&format!(
                "  context tax: ~{} tokens [{}] across {} tools (manifest {})\n",
                tax.total_est_tokens,
                tax.estimator,
                tax.tools.len(),
                &tax.manifest_hash[..12.min(tax.manifest_hash.len())]
            ));
            for tool in tax.tools.iter().take(5) {
                out.push_str(&format!("    {:<32} ~{}\n", tool.name, tool.est_tokens));
            }
            if tax.tools.len() > 5 {
                out.push_str(&format!("    … +{} more\n", tax.tools.len() - 5));
            }
        }
        None => out.push_str("  context tax: n/a (no tools/list captured)\n"),
    }
    out
}

/// Load every session store in `dir`, newest first. Unreadable files are
/// skipped (a half-written store must not break listing).
pub fn load_sessions(dir: &Path) -> Vec<LoadedSession> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("db") {
            continue;
        }
        let Ok(store) = Store::open_existing(&path) else {
            continue;
        };
        let Ok(sessions) = store.list_sessions() else {
            continue;
        };
        for session in sessions {
            let frames = store.load_frames(session.id).unwrap_or_default();
            let manifests = store.load_manifests(session.id).unwrap_or_default();
            out.push(LoadedSession {
                path: path.clone(),
                session,
                frames,
                manifests,
            });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.session.started_at_us));
    out
}

/// Resolve a user-supplied session query (exact uid, or unique prefix;
/// `None` = all sessions).
pub fn resolve_sessions<'a>(
    loaded: &'a [LoadedSession],
    query: Option<&str>,
) -> Result<Vec<&'a LoadedSession>> {
    match query {
        None => Ok(loaded.iter().collect()),
        Some(q) => {
            let exact: Vec<&LoadedSession> = loaded.iter().filter(|l| l.session.uid == q).collect();
            if !exact.is_empty() {
                return Ok(exact);
            }
            let prefix: Vec<&LoadedSession> = loaded
                .iter()
                .filter(|l| l.session.uid.starts_with(q))
                .collect();
            match prefix.len() {
                1 => Ok(prefix),
                0 => Err(format!("no session matching '{q}' (try `mcpflight sessions`)").into()),
                n => Err(format!("session prefix '{q}' is ambiguous ({n} matches)").into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{FrameRow, ManifestRow, SessionRow};

    fn frame_row(
        seq: i64,
        kind: &str,
        method: Option<&str>,
        latency: Option<i64>,
        raw: &str,
        is_error: bool,
    ) -> FrameRow {
        FrameRow {
            rowid: seq + 1,
            session_id: 1,
            seq,
            ts_us: seq * 1000,
            direction: if kind == "request" {
                "c2s".into()
            } else {
                "s2c".into()
            },
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: Some(seq.to_string()),
            request_id: None,
            latency_us: latency,
            result_type: None,
            is_error,
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.to_string(),
        }
    }

    fn session() -> SessionRow {
        SessionRow {
            id: 1,
            uid: "echo-1".into(),
            server_name: "echo".into(),
            started_at_us: 0,
            ended_at_us: Some(10_000),
            transport: "stdio".into(),
            protocol_version: None,
            client_info: None,
            server_info: None,
            command: "fake-server".into(),
        }
    }

    #[test]
    fn percentile_nearest_rank() {
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[10], 0.5), Some(10));
        assert_eq!(percentile(&[40, 10, 30, 20], 0.5), Some(20));
        assert_eq!(percentile(&[40, 10, 30, 20], 0.95), Some(40));
    }

    #[test]
    fn tokenizer_counts_nonempty() {
        assert!(estimate_tokens("hello world, this is a test of tokens") > 3);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn compute_stats_and_context_tax() {
        let frames = vec![
            frame_row(
                0,
                "request",
                Some("tools/list"),
                None,
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
                false,
            ),
            frame_row(
                1,
                "response",
                None,
                Some(2000),
                r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
                false,
            ),
            frame_row(
                2,
                "request",
                Some("tools/call"),
                None,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#,
                false,
            ),
            frame_row(
                3,
                "response",
                None,
                Some(4000),
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[],"isError":true}}"#,
                true,
            ),
        ];
        let manifest = ManifestRow {
            rowid: 1,
            session_id: 1,
            ts_us: 0,
            hash: "abc123".into(),
            canonical: r#"[{"name":"echo","description":"Echo text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]"#.into(),
            est_tokens: 42,
        };
        let stats = compute_stats(&session(), &frames, &[manifest]);
        assert_eq!(stats.frames, 4);
        assert_eq!(stats.tool_calls, 1);
        assert_eq!(stats.errors, 1);
        assert_eq!(stats.latency_p50_us, Some(2000));
        assert_eq!(stats.latency_p95_us, Some(4000));
        assert_eq!(stats.distinct_tools, vec!["echo".to_string()]);
        let tax = stats.context_tax.as_ref().expect("tax expected");
        assert_eq!(tax.tools.len(), 1);
        assert_eq!(tax.tools[0].name, "echo");
        assert!(tax.total_est_tokens > 0);
        assert!(tax.estimator.contains("o200k_base"));
        let text = format_stats_text(&stats);
        assert!(text.contains("context tax"));
        assert!(text.contains("o200k_base"));
    }
}
