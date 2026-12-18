//! Aggregation over recorded sessions: latency percentiles, error rates,
//! and the **context tax** — estimated tokens of tool definitions per
//! server/tool, measured from captured `tools/list` payloads (D-016).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::frame::{MethodClass, ResultTypeClass};
use crate::store::{FrameRow, ManifestRow, Result, SessionRow, Store};

/// Version of the context-tax counting method. Bump whenever the headline
/// definition, anchoring or default projection changes, so two numbers can
/// never be compared without knowing they were produced the same way.
pub const CONTEXT_TAX_METHOD_VERSION: &str = "2";

/// BPE tokenizer used for context-tax estimates.
///
/// `O200k` is the default (GPT-4o/GPT-5 class, a documented proxy for other
/// models); `Cl100k` is the older GPT-4/3.5 encoding. Both come from
/// `tiktoken-rs`, so numbers stay reproducible offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tokenizer {
    #[default]
    O200k,
    Cl100k,
}

impl Tokenizer {
    /// Parse the CLI spelling: `"o200k"` or `"cl100k"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "o200k" => Some(Self::O200k),
            "cl100k" => Some(Self::Cl100k),
            _ => None,
        }
    }

    /// CLI spelling (inverse of [`Tokenizer::parse`]).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::O200k => "o200k",
            Self::Cl100k => "cl100k",
        }
    }

    /// tiktoken encoding name, used in user-facing estimator labels.
    pub const fn encoding_name(self) -> &'static str {
        match self {
            Self::O200k => "o200k_base",
            Self::Cl100k => "cl100k_base",
        }
    }

    /// Count tokens in `text` with this tokenizer.
    pub fn count(self, text: &str) -> usize {
        let bpe = match self {
            Self::O200k => tiktoken_rs::o200k_base_singleton(),
            Self::Cl100k => tiktoken_rs::cl100k_base_singleton(),
        };
        bpe.encode_ordinary(text).len()
    }
}

/// Which part of each tool definition is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    /// `{name, description, input_schema}` - the subset Anthropic's tools API
    /// carries (the default, matching D-016).
    #[default]
    Anthropic,
    /// The full captured tool object, including `title`, `annotations`, ...
    Raw,
}

impl Projection {
    /// Parse the CLI spelling: `"anthropic"` or `"raw"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "anthropic" => Some(Self::Anthropic),
            "raw" => Some(Self::Raw),
            _ => None,
        }
    }

    /// CLI spelling (inverse of [`Projection::parse`]).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Raw => "raw",
        }
    }
}

/// Estimate tokens with the default `o200k_base` BPE (the encoding used by
/// GPT-4o/GPT-5-class models; a documented proxy for other tokenizers,
/// ±~10%). Always label the estimator when surfacing numbers.
pub fn estimate_tokens(text: &str) -> usize {
    Tokenizer::default().count(text)
}

/// User-facing estimator label: `encoding/projection/vN (estimate)`.
pub fn estimator_label(tokenizer: Tokenizer, projection: Projection) -> String {
    format!(
        "{}/{}/v{} (estimate)",
        tokenizer.encoding_name(),
        projection.as_str(),
        CONTEXT_TAX_METHOD_VERSION
    )
}

/// One tool's anchored marginal: `count([tool]) - count([])`.
///
/// Signed on purpose: the tokenizer can merge across the array framing, so a
/// tool may cost *fewer* tokens than the empty-array anchor. Marginals are a
/// diagnostic breakdown, not an allocation - they do not sum to the
/// whole-manifest headline.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolCost {
    pub name: String,
    pub marginal_est_tokens: i64,
}

/// Per-tool runtime statistics (P2-8): calls, paired errors, latency
/// percentiles from paired responses, and total payload bytes on the wire
/// for that tool (requests + paired responses).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolStats {
    pub name: String,
    pub calls: usize,
    pub errors: usize,
    pub latency_p50_us: Option<i64>,
    pub latency_p95_us: Option<i64>,
    pub latency_p99_us: Option<i64>,
    /// Sum of request and paired-response `payload_bytes`.
    pub payload_bytes: i64,
}

/// Context tax for a session: token estimates from its latest manifest.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContextTax {
    /// Headline: tokens of the ENTIRE canonical tools array as sent.
    pub total_est_tokens: usize,
    /// Estimator label carried by every surfaced number.
    pub estimator: String,
    pub tokenizer: Tokenizer,
    pub projection: Projection,
    pub method_version: &'static str,
    pub manifest_hash: String,
    /// Per-tool anchored marginals (`sum != total_est_tokens`).
    pub tools: Vec<ToolCost>,
}

/// Where the context tax goes, summed across tools (diagnostic split; the
/// parts may not sum exactly to the headline because tokenizers merge across
/// boundaries).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxBreakdown {
    pub names_est_tokens: usize,
    pub descriptions_est_tokens: usize,
    pub schema_est_tokens: usize,
    /// JSON structure around the parts.
    pub structure_est_tokens: usize,
    pub total_est_tokens: usize,
}

/// A virtual, non-destructive optimization of the tool definitions.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxAdvice {
    /// Stable rule id.
    pub rule: String,
    /// Estimated tokens saved, same tokenizer as the headline.
    pub saved_est_tokens: i64,
    /// What the rule does and how far to trust the number.
    pub note: String,
}

/// Manifest growth between two sessions (latest snapshot of each).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxDiff {
    pub previous_uid: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// (tool, token delta) for changed definitions; positive = grew.
    pub changed: Vec<(String, i64)>,
    pub total_delta_tokens: i64,
}

/// Split the latest manifest's tax into names, descriptions, schema and
/// structure. `None` when the session has no manifest.
pub fn context_tax_breakdown(manifest: &ManifestRow, tokenizer: Tokenizer) -> Option<TaxBreakdown> {
    let tools: Vec<Value> = serde_json::from_str(&manifest.canonical).ok()?;
    let (mut names, mut descriptions, mut schemas) = (String::new(), String::new(), String::new());
    for tool in &tools {
        if let Some(name) = tool.get("name").and_then(Value::as_str) {
            names.push_str(name);
            names.push(' ');
        }
        if let Some(description) = tool.get("description").and_then(Value::as_str) {
            descriptions.push_str(description);
            descriptions.push(' ');
        }
        if let Some(schema) = tool.get("inputSchema") {
            schemas.push_str(&schema.to_string());
        }
    }
    let total = tokenizer.count(&manifest.canonical);
    let names = tokenizer.count(&names);
    let descriptions = tokenizer.count(&descriptions);
    let schema = tokenizer.count(&schemas);
    Some(TaxBreakdown {
        names_est_tokens: names,
        descriptions_est_tokens: descriptions,
        schema_est_tokens: schema,
        structure_est_tokens: total.saturating_sub(names + descriptions + schema),
        total_est_tokens: total,
    })
}

/// Recursively drop JSON Schema metadata a model cannot act on
/// (`$schema`, per-property `title`, `examples`).
fn strip_schema_metadata(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("$schema");
            map.remove("title");
            map.remove("examples");
            for child in map.values_mut() {
                strip_schema_metadata(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_schema_metadata),
        _ => {}
    }
}

/// `anyOf: [X, {"type":"null"}], default: null` -> `X` as an optional
/// property (just leave it out of `required`).
fn flatten_nullable_unions(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let flattened = match map.get("anyOf") {
                Some(Value::Array(branches)) => {
                    let non_null: Vec<Value> = branches
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) != Some("null"))
                        .cloned()
                        .collect();
                    if non_null.len() == 1 && non_null.len() != branches.len() {
                        Some(non_null[0].clone())
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(Value::Object(inner)) = flattened {
                map.remove("anyOf");
                if map.get("default").is_some_and(Value::is_null) {
                    map.remove("default");
                }
                for (key, value) in inner {
                    map.entry(key).or_insert(value);
                }
            }
            for child in map.values_mut() {
                flatten_nullable_unions(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(flatten_nullable_unions),
        _ => {}
    }
}

/// Cut every description to its first sentence (160 chars max).
fn trim_descriptions(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(description)) = map.get_mut("description") {
                let first = description
                    .split_inclusive(['.', '!', '?'])
                    .next()
                    .unwrap_or(description.as_str())
                    .trim()
                    .chars()
                    .take(160)
                    .collect::<String>();
                if first.len() < description.len() {
                    *description = first;
                }
            }
            for child in map.values_mut() {
                trim_descriptions(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(trim_descriptions),
        _ => {}
    }
}

fn collect_fragments(value: &Value, out: &mut HashMap<String, usize>) {
    match value {
        Value::Object(_) => {
            *out.entry(value.to_string()).or_default() += 1;
            if let Value::Object(map) = value {
                for child in map.values() {
                    collect_fragments(child, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_fragments(item, out)),
        _ => {}
    }
}

/// Estimate savings from the standard, evidence-backed optimizations.
///
/// Every rule is virtual: the manifest is transformed in memory and
/// re-tokenized, nothing on disk changes. Numbers are estimates under the
/// same tokenizer as the headline, not billing-exact claims.
pub fn context_tax_advice(manifest: &ManifestRow, tokenizer: Tokenizer) -> Vec<TaxAdvice> {
    let Ok(tools) = serde_json::from_str::<Vec<Value>>(&manifest.canonical) else {
        return Vec::new();
    };
    let baseline = tokenizer.count(&manifest.canonical) as i64;
    let measure = |value: &Value| tokenizer.count(&value.to_string()) as i64;
    let mut advice = Vec::new();

    let mut stripped = Value::Array(tools.clone());
    strip_schema_metadata(&mut stripped);
    let after_meta = measure(&stripped);
    if baseline > after_meta {
        advice.push(TaxAdvice {
            rule: "strip-schema-metadata".into(),
            saved_est_tokens: baseline - after_meta,
            note: "$schema, per-property title and examples - metadata the model cannot act on"
                .into(),
        });
    }

    let mut flattened = stripped.clone();
    flatten_nullable_unions(&mut flattened);
    let after_flat = measure(&flattened);
    if after_meta > after_flat {
        advice.push(TaxAdvice {
            rule: "flatten-nullable-unions".into(),
            saved_est_tokens: after_meta - after_flat,
            note: "anyOf[T, null] + default:null -> plain optional property".into(),
        });
    }

    let mut fragments: HashMap<String, usize> = HashMap::new();
    collect_fragments(&Value::Array(tools.clone()), &mut fragments);
    let mut fragment_savings = 0i64;
    let mut fragment_count = 0usize;
    for (fragment, occurrences) in fragments {
        if occurrences >= 2 {
            let tokens = tokenizer.count(&fragment) as i64;
            if tokens >= 20 {
                fragment_savings += tokens * (occurrences as i64 - 1);
                fragment_count += 1;
            }
        }
    }
    if fragment_savings > 0 {
        advice.push(TaxAdvice {
            rule: "dedupe-shared-fragments".into(),
            saved_est_tokens: fragment_savings,
            note: format!(
                "{fragment_count} schema fragment(s) repeat across tools - consolidate via $defs or a shared schema"
            ),
        });
    }

    let mut trimmed = Value::Array(tools.clone());
    trim_descriptions(&mut trimmed);
    let after_desc = measure(&trimmed);
    if baseline > after_desc {
        advice.push(TaxAdvice {
            rule: "trim-descriptions".into(),
            saved_est_tokens: baseline - after_desc,
            note: "aggressive upper bound - keep the 'when not to call' sentence".into(),
        });
    }

    let names_only = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(", ");
    let upfront = tokenizer.count(&names_only) as i64;
    if baseline > upfront {
        advice.push(TaxAdvice {
            rule: "progressive-discovery".into(),
            saved_est_tokens: baseline - upfront,
            note: "if the client defers tools (tool search), only names load upfront".into(),
        });
    }

    advice.sort_by(|a, b| {
        b.saved_est_tokens
            .cmp(&a.saved_est_tokens)
            .then(a.rule.cmp(&b.rule))
    });
    advice
}

/// Compare the latest manifests of two sessions by tool name.
pub fn tax_diff(
    previous: &LoadedSession,
    current: &LoadedSession,
    tokenizer: Tokenizer,
) -> Option<TaxDiff> {
    let parse = |session: &LoadedSession| -> Option<BTreeMap<String, Value>> {
        let manifest = session.manifests.last()?;
        let tools: Vec<Value> = serde_json::from_str(&manifest.canonical).ok()?;
        Some(
            tools
                .into_iter()
                .filter_map(|t| Some((t.get("name")?.as_str()?.to_string(), t)))
                .collect(),
        )
    };
    let previous_tools = parse(previous)?;
    let current_tools = parse(current)?;
    let (mut added, mut removed, mut changed) = (Vec::new(), Vec::new(), Vec::new());
    let mut total_delta = 0i64;
    for (name, tool) in &current_tools {
        match previous_tools.get(name) {
            None => {
                added.push(name.clone());
                total_delta += tokenizer.count(&tool.to_string()) as i64;
            }
            Some(old) if old != tool => {
                let delta = tokenizer.count(&tool.to_string()) as i64
                    - tokenizer.count(&old.to_string()) as i64;
                changed.push((name.clone(), delta));
                total_delta += delta;
            }
            _ => {}
        }
    }
    for (name, tool) in &previous_tools {
        if !current_tools.contains_key(name) {
            removed.push(name.clone());
            total_delta -= tokenizer.count(&tool.to_string()) as i64;
        }
    }
    Some(TaxDiff {
        previous_uid: previous.session.uid.clone(),
        added,
        removed,
        changed,
        total_delta_tokens: total_delta,
    })
}

/// Which MCP protocol era(s) a capture contains (D-011: both are relayed
/// untouched, so a capture may legitimately contain both).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Era {
    /// `initialize` handshake / `protocolVersion` in a result (2025-11-25 and earlier).
    Legacy,
    /// Per-request `_meta` metadata or `server/discover` (2026-07-28 and later).
    Modern,
    /// Both eras observed in one capture (dual-era server or mixed client).
    Mixed,
}

impl Era {
    pub fn as_str(self) -> &'static str {
        match self {
            Era::Legacy => "legacy",
            Era::Modern => "modern",
            Era::Mixed => "mixed",
        }
    }
}

/// Detect the protocol era(s) present in a session from its frames.
///
/// Markers are structural, not version-string based, so future revisions in
/// the same era keep working: a handshake (`initialize`, `params.clientInfo`,
/// a result `protocolVersion`) is legacy; per-request `_meta` protocol
/// metadata, `server/discover`, or a result `_meta.serverInfo` is modern.
/// With no evidence at all the capture is labelled legacy (the pre-2026
/// default).
pub fn detect_era(frames: &[FrameRow]) -> Era {
    fn meta<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
        value
            .get("params")
            .and_then(|p| p.get("_meta"))
            .and_then(|m| m.get(key))
            .or_else(|| value.get("result")?.get("_meta")?.get(key))
    }
    let mut legacy = false;
    let mut modern = false;
    for f in frames {
        let is_handshake = matches!(
            f.method.as_deref(),
            Some("initialize") | Some("notifications/initialized")
        );
        let is_discover = f.method.as_deref() == Some("server/discover");
        legacy |= is_handshake;
        modern |= is_discover;
        if legacy && modern {
            return Era::Mixed;
        }
        let Ok(value) = serde_json::from_str::<Value>(&f.raw) else {
            continue;
        };
        if value
            .get("params")
            .and_then(|p| p.get("clientInfo"))
            .is_some()
            || value
                .get("result")
                .and_then(|r| r.get("protocolVersion"))
                .is_some()
        {
            legacy = true;
        }
        if meta(&value, "io.modelcontextprotocol/protocolVersion").is_some()
            || meta(&value, "io.modelcontextprotocol/serverInfo").is_some()
        {
            modern = true;
        }
        if legacy && modern {
            return Era::Mixed;
        }
    }
    if modern { Era::Modern } else { Era::Legacy }
}

/// A 2026-07-28 MRTR retry: a brand-new request id carrying `inputResponses`
/// (and echoing the server's opaque `requestState`). No ordinary request has
/// these fields, so the test is field-driven rather than method-driven.
pub fn is_mrtr_retry(row: &FrameRow) -> bool {
    if row.kind != "request" {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(&row.raw) else {
        return false;
    };
    let Some(params) = value.get("params") else {
        return false;
    };
    params.get("inputResponses").is_some() || params.get("requestState").is_some()
}

/// One `taskId`'s continuation effect on the frame samples.
#[derive(Default)]
struct TaskChains {
    /// Creation request rowid -> duration of the whole task chain.
    creation_duration: HashMap<i64, i64>,
    /// Poll request rowids, no longer independent latency samples.
    poll_requests: HashSet<i64>,
}

/// A string at a JSON pointer in a stored frame, if present.
fn json_str_at(raw: &str, pointer: &str) -> Option<String> {
    let value: Value = serde_json::from_str(raw).ok()?;
    value.pointer(pointer)?.as_str().map(str::to_string)
}

/// Reconstruct task-extension chains (2026-07-28 `io.modelcontextprotocol/tasks`).
///
/// A `tools/call` answering `resultType: "task"` starts an operation that
/// continues through `tasks/get|update|cancel` rounds, all keyed by `taskId`.
/// The chain is one logical operation: its duration runs from the creating
/// request to the last poll response, and the polls are not independent
/// samples. Chains without an observed creation request are left alone -
/// we never invent a start we did not see.
fn task_chains(frames: &[FrameRow]) -> TaskChains {
    let mut out = TaskChains::default();
    let ts_by_rowid: HashMap<i64, i64> = frames.iter().map(|f| (f.rowid, f.ts_us)).collect();
    // taskId -> the request that created it.
    let mut creation: HashMap<String, i64> = HashMap::new();
    for f in frames {
        if f.kind == "response"
            && f.result_type.as_deref() == Some("task")
            && let Some(task) = json_str_at(&f.raw, "/result/taskId")
            && let Some(request) = f.request_id
        {
            creation.entry(task).or_insert(request);
        }
    }
    if creation.is_empty() {
        return out;
    }
    // Poll request rowid -> taskId (only for chains we saw start).
    let mut poll_task: HashMap<i64, String> = HashMap::new();
    for f in frames {
        if f.kind == "request"
            && MethodClass::of(f.method.as_deref().unwrap_or_default()) == MethodClass::Task
            && let Some(task) = json_str_at(&f.raw, "/params/taskId")
            && creation.contains_key(&task)
        {
            poll_task.insert(f.rowid, task);
        }
    }
    let mut last_end: HashMap<&str, i64> = HashMap::new();
    for f in frames {
        if let Some(task) = f.request_id.and_then(|request| poll_task.get(&request))
            && let Some(latency) = f.latency_us
        {
            let end = f.ts_us + latency;
            let entry = last_end.entry(task.as_str()).or_insert(end);
            *entry = (*entry).max(end);
        }
    }
    for (task, request) in creation {
        let Some(end) = last_end.get(task.as_str()).copied() else {
            continue; // no poll observed: nothing to aggregate
        };
        let start = ts_by_rowid.get(&request).copied().unwrap_or(end);
        out.creation_duration.insert(request, (end - start).max(0));
        out.poll_requests.extend(
            poll_task
                .iter()
                .filter(|(_, t)| **t == task)
                .map(|(r, _)| *r),
        );
    }
    out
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
    /// Records dropped by the capture channel (persisted by `wrap`).
    pub dropped_records: i64,
    pub latency_p50_us: Option<i64>,
    pub latency_p95_us: Option<i64>,
    /// Protocol era(s) observed in the capture (D-011).
    pub era: Era,
    /// Long-lived `subscriptions/listen` streams; excluded from latency.
    pub listen_streams: usize,
    /// Responses whose `resultType` is neither a core value nor a known
    /// extension value - the spec treats them as invalid.
    pub unrecognized_result_types: usize,
    pub distinct_tools: Vec<String>,
    /// Per-tool runtime breakdown sorted by calls desc, then name.
    pub tool_stats: Vec<ToolStats>,
    /// How many manifest snapshots were captured in this session.
    pub manifest_snapshots: usize,
    /// Stored-estimate growth from first to latest manifest (signed tokens);
    /// `None` with fewer than two snapshots.
    pub context_tax_growth_tokens: Option<i64>,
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
    /// Stats with the default tokenizer/projection.
    pub fn stats(&self) -> SessionStats {
        self.stats_with(Tokenizer::default(), Projection::default())
    }

    /// Stats with an explicit context-tax tokenizer/projection.
    pub fn stats_with(&self, tokenizer: Tokenizer, projection: Projection) -> SessionStats {
        compute_stats_with(
            &self.session,
            &self.frames,
            &self.manifests,
            tokenizer,
            projection,
        )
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

/// Project one captured tool object for counting.
///
/// `Anthropic` keeps only what Anthropic's tools API carries, normalizing the
/// MCP-native `inputSchema` spelling to `input_schema`; `Raw` keeps the whole
/// object unchanged.
fn project_tool(tool: &Value, projection: Projection) -> Value {
    match projection {
        Projection::Raw => tool.clone(),
        Projection::Anthropic => {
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
            Value::Object(subset)
        }
    }
}

/// Context tax with the default tokenizer and projection.
pub fn context_tax_for_manifest(manifest: &ManifestRow) -> Option<ContextTax> {
    context_tax_for_manifest_with(manifest, Tokenizer::default(), Projection::default())
}

/// Whole-manifest context tax from a manifest's canonical tools JSON.
///
/// The headline is the token count of the entire projected tools array (what
/// the model actually receives). Each per-tool value is an anchored marginal,
/// `count([tool]) - count([])`, which isolates one tool's cost but does not
/// add up to the headline.
pub fn context_tax_for_manifest_with(
    manifest: &ManifestRow,
    tokenizer: Tokenizer,
    projection: Projection,
) -> Option<ContextTax> {
    let tools: Value = serde_json::from_str(&manifest.canonical).ok()?;
    let tools = tools.as_array()?;
    let projected: Vec<Value> = tools.iter().map(|t| project_tool(t, projection)).collect();

    // Headline: the ENTIRE array, not the sum of per-tool counts.
    let total = tokenizer.count(&Value::Array(projected.clone()).to_string());
    // Anchor: the empty-array framing every single-tool count includes.
    let anchor = tokenizer.count("[]");

    let mut costs = Vec::with_capacity(tools.len());
    for (tool, projected_tool) in tools.iter().zip(&projected) {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("<unnamed>")
            .to_string();
        let single = tokenizer.count(&Value::Array(vec![projected_tool.clone()]).to_string());
        costs.push(ToolCost {
            name,
            marginal_est_tokens: single as i64 - anchor as i64,
        });
    }
    costs.sort_by(|a, b| {
        b.marginal_est_tokens
            .cmp(&a.marginal_est_tokens)
            .then(a.name.cmp(&b.name))
    });

    Some(ContextTax {
        total_est_tokens: total,
        estimator: estimator_label(tokenizer, projection),
        tokenizer,
        projection,
        method_version: CONTEXT_TAX_METHOD_VERSION,
        manifest_hash: manifest.hash.clone(),
        tools: costs,
    })
}

/// Compute stats for one loaded session from in-memory rows.
pub fn compute_stats(
    session: &SessionRow,
    frames: &[FrameRow],
    manifests: &[ManifestRow],
) -> SessionStats {
    compute_stats_with(
        session,
        frames,
        manifests,
        Tokenizer::default(),
        Projection::default(),
    )
}

/// Compute stats for one loaded session with an explicit context-tax
/// tokenizer/projection.
pub fn compute_stats_with(
    session: &SessionRow,
    frames: &[FrameRow],
    manifests: &[ManifestRow],
    tokenizer: Tokenizer,
    projection: Projection,
) -> SessionStats {
    // Long-lived streams (`subscriptions/listen`) keep one request open for
    // minutes: their "latency" is stream lifetime, not call latency, so they
    // stay out of every percentile.
    let listen_requests: std::collections::HashSet<i64> = frames
        .iter()
        .filter(|f| {
            f.method
                .as_deref()
                .is_some_and(|m| MethodClass::of(m) == MethodClass::Listen)
        })
        .map(|f| f.rowid)
        .collect();
    // MRTR retries are new request ids for one logical call: count them once.
    let retry_requests: std::collections::HashSet<i64> = frames
        .iter()
        .filter(|f| is_mrtr_retry(f))
        .map(|f| f.rowid)
        .collect();
    // Task-extension chains collapse to one sample; polls are not independent.
    let chains = task_chains(frames);
    let requests = frames.iter().filter(|f| f.kind == "request").count();
    let tool_calls = frames
        .iter()
        .filter(|f| f.method.as_deref() == Some("tools/call"))
        .filter(|f| !retry_requests.contains(&f.rowid))
        .count();
    let errors = frames.iter().filter(|f| f.is_error).count();
    let unrecognized_result_types = frames
        .iter()
        .filter(|f| {
            matches!(
                ResultTypeClass::of(f.result_type.as_deref()),
                ResultTypeClass::Unrecognized(_)
            )
        })
        .count();
    let latencies: Vec<i64> = frames
        .iter()
        .filter(|f| {
            f.request_id.is_none_or(|rid| {
                !listen_requests.contains(&rid) && !chains.poll_requests.contains(&rid)
            })
        })
        .filter_map(|f| {
            // A task-creating request is sampled once, as the whole chain.
            f.request_id
                .and_then(|rid| chains.creation_duration.get(&rid).copied())
                .or(f.latency_us)
        })
        .collect();

    let mut tool_counts: BTreeMap<String, usize> = BTreeMap::new();
    for f in frames {
        if let Some(name) = frame_tool_name(f) {
            *tool_counts.entry(name).or_default() += 1;
        }
    }

    // Per-tool runtime stats (P2-8): requests carry the tool name; responses
    // attribute errors/latency/bytes through their pairing back to it.
    let tool_stats = {
        #[derive(Default)]
        struct Agg {
            calls: usize,
            errors: usize,
            latencies: Vec<i64>,
            payload_bytes: i64,
        }
        let mut by_tool: BTreeMap<String, Agg> = BTreeMap::new();
        let mut request_tool: std::collections::HashMap<i64, String> =
            std::collections::HashMap::new();
        for f in frames {
            if let Some(name) = frame_tool_name(f) {
                request_tool.insert(f.rowid, name.clone());
                let agg = by_tool.entry(name).or_default();
                if !retry_requests.contains(&f.rowid) {
                    agg.calls += 1;
                }
                agg.payload_bytes += f.payload_bytes;
            }
        }
        for f in frames {
            if let Some(req) = f.request_id
                && let Some(name) = request_tool.get(&req)
            {
                let agg = by_tool.entry(name.clone()).or_default();
                if f.is_error {
                    agg.errors += 1;
                }
                agg.payload_bytes += f.payload_bytes;
                let effective = f
                    .request_id
                    .and_then(|rid| chains.creation_duration.get(&rid).copied())
                    .or(f.latency_us);
                if let Some(lat) = effective {
                    agg.latencies.push(lat);
                }
            }
        }
        let mut stats: Vec<ToolStats> = by_tool
            .into_iter()
            .map(|(name, agg)| ToolStats {
                name,
                calls: agg.calls,
                errors: agg.errors,
                latency_p50_us: percentile(&agg.latencies, 0.50),
                latency_p95_us: percentile(&agg.latencies, 0.95),
                latency_p99_us: percentile(&agg.latencies, 0.99),
                payload_bytes: agg.payload_bytes,
            })
            .collect();
        stats.sort_by(|a, b| b.calls.cmp(&a.calls).then(a.name.cmp(&b.name)));
        stats
    };

    let context_tax_growth_tokens = match (manifests.first(), manifests.last()) {
        (Some(first), Some(last)) if manifests.len() >= 2 => {
            Some(last.est_tokens - first.est_tokens)
        }
        _ => None,
    };

    SessionStats {
        uid: session.uid.clone(),
        server_name: session.server_name.clone(),
        started_at_us: session.started_at_us,
        frames: frames.len(),
        requests,
        tool_calls,
        errors,
        dropped_records: session.dropped_records,
        latency_p50_us: percentile(&latencies, 0.50),
        latency_p95_us: percentile(&latencies, 0.95),
        era: detect_era(frames),
        listen_streams: listen_requests.len(),
        unrecognized_result_types,
        distinct_tools: tool_counts.into_keys().collect(),
        tool_stats,
        manifest_snapshots: manifests.len(),
        context_tax_growth_tokens,
        context_tax: manifests
            .last()
            .and_then(|m| context_tax_for_manifest_with(m, tokenizer, projection)),
    }
}

/// Format a latency percentile in ms, or `-` when there were no samples.
fn fmt_ms(us: Option<i64>) -> String {
    match us {
        Some(v) => format!("{:.1}ms", v as f64 / 1000.0),
        None => "-".to_string(),
    }
}

/// Human-readable stats block for one session.
pub fn format_stats_text(s: &SessionStats) -> String {
    let mut out = String::new();
    out.push_str(&format!("{} ({})\n", s.server_name, s.uid));
    out.push_str(&format!(
        "  frames={} requests={} tool_calls={} errors={} dropped={} era={}\n",
        s.frames,
        s.requests,
        s.tool_calls,
        s.errors,
        s.dropped_records,
        s.era.as_str()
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
    if s.listen_streams > 0 {
        out.push_str(&format!(
            "  long-lived streams: {} (subscriptions/listen, excluded from latency)\n",
            s.listen_streams
        ));
    }
    if s.unrecognized_result_types > 0 {
        out.push_str(&format!(
            "  unrecognized resultType values: {} (treated as invalid)\n",
            s.unrecognized_result_types
        ));
    }
    if !s.tool_stats.is_empty() {
        for t in &s.tool_stats {
            out.push_str(&format!(
                "  tool {:<24} calls={} errors={} p50={} p95={} p99={} bytes={}\n",
                t.name,
                t.calls,
                t.errors,
                fmt_ms(t.latency_p50_us),
                fmt_ms(t.latency_p95_us),
                fmt_ms(t.latency_p99_us),
                t.payload_bytes,
            ));
        }
    }
    if let Some(growth) = s.context_tax_growth_tokens {
        out.push_str(&format!(
            "  context tax growth (stored estimates): {growth:+} tokens across {} manifest snapshot(s)\n",
            s.manifest_snapshots
        ));
    }
    match &s.context_tax {
        Some(tax) => {
            // Headline first: the whole array, then anchored marginals.
            out.push_str(&format!(
                "  context tax: ~{} tokens [{}] across {} tools (manifest {})\n",
                tax.total_est_tokens,
                tax.estimator,
                tax.tools.len(),
                &tax.manifest_hash[..12.min(tax.manifest_hash.len())]
            ));
            out.push_str(&format!(
                "    marginals: count([tool]) - count([]), may be negative, sum != total [{}]\n",
                tax.estimator
            ));
            out.push_str(
                "    lower bound: payloads are redacted before storage, so the manifest may differ from what the server sent\n",
            );
            for tool in tax.tools.iter().take(5) {
                out.push_str(&format!(
                    "    {:<32} {:+} [{}]\n",
                    tool.name, tool.marginal_est_tokens, tax.estimator
                ));
            }
            if tax.tools.len() > 5 {
                out.push_str(&format!(
                    "    … +{} more [{}]\n",
                    tax.tools.len() - 5,
                    tax.estimator
                ));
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
    use crate::store::{FrameRow, ManifestRow, SessionRow, Store};

    /// Assert `tools` is sorted by descending marginal, ties broken by
    /// ascending name (the order the context-tax report promises).
    fn assert_sorted_desc_then_name(tools: &[ToolCost]) {
        for pair in tools.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            assert!(
                a.marginal_est_tokens > b.marginal_est_tokens
                    || (a.marginal_est_tokens == b.marginal_est_tokens && a.name < b.name),
                "expected marginal-desc/name-asc order, got {a:?} before {b:?}"
            );
        }
    }

    /// Independent whole-manifest count: serialize the (projected) tools array
    /// with `serde_json` and count it directly with tiktoken, bypassing
    /// [`context_tax_for_manifest_with`].
    fn independent_count(canonical: &str, tokenizer: Tokenizer, projection: Projection) -> usize {
        let tools: Value = serde_json::from_str(canonical).unwrap();
        let projected: Vec<Value> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| project_tool(t, projection))
            .collect();
        let text = Value::Array(projected).to_string();
        let bpe = match tokenizer {
            Tokenizer::O200k => tiktoken_rs::o200k_base_singleton(),
            Tokenizer::Cl100k => tiktoken_rs::cl100k_base_singleton(),
        };
        bpe.encode_ordinary(&text).len()
    }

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
            dropped_records: 0,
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
    fn detects_protocol_era_from_frames() {
        let legacy = frame_row(
            0,
            "request",
            Some("initialize"),
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"old-client"}}}"#,
            false,
        );
        let modern = frame_row(
            0,
            "request",
            Some("tools/call"),
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo","_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
            false,
        );
        assert_eq!(detect_era(std::slice::from_ref(&legacy)), Era::Legacy);
        assert_eq!(detect_era(std::slice::from_ref(&modern)), Era::Modern);
        assert_eq!(detect_era(&[legacy, modern]), Era::Mixed);
        // No evidence: the pre-2026 default.
        assert_eq!(detect_era(&[]), Era::Legacy);
    }

    #[test]
    fn listen_streams_and_mrtr_retries_do_not_skew_stats() {
        // One ordinary tool call (2ms), one MRTR retry round (4ms), and one
        // long-lived subscriptions/listen stream (60s).
        let call = frame_row(
            0,
            "request",
            Some("tools/call"),
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ask"}}"#,
            false,
        );
        let mut call_resp = frame_row(
            1,
            "response",
            None,
            Some(2_000),
            r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required"}}"#,
            false,
        );
        call_resp.request_id = Some(call.rowid);
        let retry = frame_row(
            2,
            "request",
            Some("tools/call"),
            None,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"ask","inputResponses":{"q":{"action":"accept"}}}}"#,
            false,
        );
        let mut retry_resp = frame_row(
            3,
            "response",
            None,
            Some(4_000),
            r#"{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","content":[{"type":"text","text":"hi"}]}}"#,
            false,
        );
        retry_resp.request_id = Some(retry.rowid);
        let listen = frame_row(
            4,
            "request",
            Some("subscriptions/listen"),
            None,
            r#"{"jsonrpc":"2.0","id":3,"method":"subscriptions/listen","params":{}}"#,
            false,
        );
        let mut listen_end = frame_row(
            5,
            "response",
            None,
            Some(60_000_000),
            r#"{"jsonrpc":"2.0","id":3,"result":{"resultType":"complete"}}"#,
            false,
        );
        listen_end.request_id = Some(listen.rowid);

        let frames = vec![call, call_resp, retry, retry_resp, listen, listen_end];
        let stats = compute_stats(&session(), &frames, &[]);
        assert_eq!(stats.tool_calls, 1, "an MRTR retry is one logical call");
        assert_eq!(stats.listen_streams, 1);
        assert_eq!(
            stats.latency_p50_us,
            Some(2_000),
            "the listen stream is excluded from latency"
        );
        assert_eq!(stats.latency_p95_us, Some(4_000));
        assert_eq!(stats.tool_stats[0].calls, 1);
        assert_eq!(stats.tool_stats[0].latency_p95_us, Some(4_000));
    }

    #[test]
    fn task_chains_aggregate_polls_into_one_operation() {
        let create = frame_row(
            0,
            "request",
            Some("tools/call"),
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"long_job"}}"#,
            false,
        );
        let mut created = frame_row(
            1,
            "response",
            None,
            Some(1_000),
            r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"task","taskId":"T-1"}}"#,
            false,
        );
        created.request_id = Some(create.rowid);
        created.result_type = Some("task".into());
        let poll1 = frame_row(
            2,
            "request",
            Some("tasks/get"),
            None,
            r#"{"jsonrpc":"2.0","id":2,"method":"tasks/get","params":{"taskId":"T-1"}}"#,
            false,
        );
        let mut poll1_resp = frame_row(
            3,
            "response",
            None,
            Some(3_000),
            r#"{"jsonrpc":"2.0","id":2,"result":{"taskId":"T-1","status":"working"}}"#,
            false,
        );
        poll1_resp.request_id = Some(poll1.rowid);
        let poll2 = frame_row(
            4,
            "request",
            Some("tasks/get"),
            None,
            r#"{"jsonrpc":"2.0","id":3,"method":"tasks/get","params":{"taskId":"T-1"}}"#,
            false,
        );
        let mut poll2_resp = frame_row(
            5,
            "response",
            None,
            Some(1_000),
            r#"{"jsonrpc":"2.0","id":3,"result":{"taskId":"T-1","status":"completed"}}"#,
            false,
        );
        poll2_resp.request_id = Some(poll2.rowid);

        let frames = vec![create, created, poll1, poll1_resp, poll2, poll2_resp];
        let stats = compute_stats(&session(), &frames, &[]);
        // One operation from t=0 to the last poll response end (5000+1000).
        assert_eq!(
            stats.latency_p50_us,
            Some(6_000),
            "polls are not independent samples"
        );
        assert_eq!(stats.tool_calls, 1);
        assert_eq!(stats.tool_stats[0].name, "long_job");
        assert_eq!(stats.tool_stats[0].calls, 1);
        assert_eq!(
            stats.tool_stats[0].latency_p50_us,
            Some(6_000),
            "the chain duration lands on the tool"
        );
    }

    #[test]
    fn unrecognized_result_type_values_are_counted() {
        let mut odd = frame_row(
            1,
            "response",
            None,
            Some(1_000),
            r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"x-vendor/fancy"}}"#,
            false,
        );
        odd.result_type = Some("x-vendor/fancy".into());
        let normal = frame_row(
            3,
            "response",
            None,
            Some(1_000),
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[]}}"#,
            false,
        );
        let stats = compute_stats(&session(), &[odd, normal], &[]);
        assert_eq!(stats.unrecognized_result_types, 1);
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
        assert_eq!(tax.estimator, "o200k_base/anthropic/v2 (estimate)");
        assert_eq!(tax.tokenizer, Tokenizer::O200k);
        assert_eq!(tax.projection, Projection::Anthropic);
        assert_eq!(tax.method_version, CONTEXT_TAX_METHOD_VERSION);
        let text = format_stats_text(&stats);
        assert!(text.contains("context tax"));
        assert!(text.contains("o200k_base"));
        assert!(text.contains("marginals"));
    }

    #[test]
    fn per_tool_stats_aggregate_calls_errors_and_latency() {
        let echo_req = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo","arguments":{}}}"#;
        let other_req = r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"other","arguments":{}}}"#;
        let ok_resp = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[]}}"#;
        let err_resp = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[],"isError":true}}"#;

        let mut frames = vec![
            frame_row(0, "request", Some("tools/call"), None, echo_req, false),
            frame_row(1, "response", None, Some(1000), ok_resp, false),
            frame_row(2, "request", Some("tools/call"), None, echo_req, false),
            frame_row(3, "response", None, Some(3000), err_resp, true),
            frame_row(4, "request", Some("tools/call"), None, echo_req, false),
            frame_row(5, "response", None, Some(2000), ok_resp, false),
            frame_row(6, "request", Some("tools/call"), None, other_req, false),
            frame_row(7, "response", None, Some(9000), ok_resp, false),
        ];
        // Pair responses to their requests (rowid = seq + 1 in this helper).
        for i in [1usize, 3, 5, 7] {
            frames[i].request_id = Some(frames[i - 1].rowid);
        }

        let manifest = |rowid: i64, ts_us: i64, est_tokens: i64| ManifestRow {
            rowid,
            session_id: 1,
            ts_us,
            hash: format!("h{rowid}"),
            canonical: r#"[{"name":"echo","description":"Echo.","inputSchema":{"type":"object"}}]"#
                .into(),
            est_tokens,
        };
        let stats = compute_stats(
            &session(),
            &frames,
            &[manifest(1, 0, 100), manifest(2, 5000, 145)],
        );

        assert_eq!(stats.tool_stats.len(), 2);
        let echo = &stats.tool_stats[0];
        assert_eq!(echo.name, "echo", "sorted by calls desc");
        assert_eq!(echo.calls, 3);
        assert_eq!(echo.errors, 1);
        // Latencies [1000, 3000, 2000] -> sorted [1000, 2000, 3000].
        assert_eq!(echo.latency_p50_us, Some(2000));
        assert_eq!(echo.latency_p95_us, Some(3000));
        assert_eq!(echo.latency_p99_us, Some(3000));
        let echo_bytes: i64 = [echo_req.len() * 3, ok_resp.len() * 2 + err_resp.len()]
            .iter()
            .sum::<usize>() as i64;
        assert_eq!(echo.payload_bytes, echo_bytes);

        let other = &stats.tool_stats[1];
        assert_eq!(other.name, "other");
        assert_eq!(other.calls, 1);
        assert_eq!(other.errors, 0);
        assert_eq!(other.latency_p50_us, Some(9000));

        assert_eq!(stats.manifest_snapshots, 2);
        assert_eq!(stats.context_tax_growth_tokens, Some(45));

        let text = format_stats_text(&stats);
        assert!(text.contains("tool echo"), "per-tool line: {text}");
        assert!(
            text.contains("calls=3 errors=1"),
            "per-tool counters: {text}"
        );
        assert!(text.contains("context tax growth"), "growth line: {text}");
    }

    /// Golden context-tax test over a seeded two-server fleet (P2-6).
    ///
    /// The golden token numbers are pinned to the fixed `o200k_base` tokenizer,
    /// so they only move if a tool definition or the estimation methodology
    /// changes - exactly the drift a golden test should catch.
    #[test]
    fn context_tax_golden_multi_server() {
        let dir =
            std::env::temp_dir().join(format!("mcpflight-test-{}-context-tax", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet.db");
        let _ = std::fs::remove_file(&path);

        // Two servers, different tool ladders. `alpha` mixes both schema
        // spellings: `inputSchema` (MCP-native) and `input_schema`.
        // `beta` carries a long description so sizes genuinely differ.
        let alpha_tools = r#"[
            {"name":"alpha_read","description":"Read a text file from disk.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"File path."}},"required":["path"]}},
            {"name":"alpha_write","description":"Write text to a file, replacing existing content.","input_schema":{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}},
            {"name":"alpha_tiny","description":"Ping.","inputSchema":{"type":"object","properties":{}}}
        ]"#;
        let beta_tools = r#"[
            {"name":"beta_search","description":"Search the indexed corpus for documents matching a query and return the top hits.","inputSchema":{"type":"object","properties":{"query":{"type":"string","description":"Search query."},"limit":{"type":"integer","description":"Maximum hits."}},"required":["query"]}},
            {"name":"beta_fetch","description":"Fetch a URL.","inputSchema":{"type":"object","properties":{"url":{"type":"string"}},"required":["url"]}}
        ]"#;

        let store = Store::open(&path).unwrap();
        let alpha = store
            .create_session("alpha-1", "alpha", "alpha-server", "stdio", 1_000)
            .unwrap();
        let beta = store
            .create_session("beta-1", "beta", "beta-server", "stdio", 2_000)
            .unwrap();
        store
            .insert_manifest(alpha, 1_100, "hash-alpha", alpha_tools, 0)
            .unwrap();
        store
            .insert_manifest(beta, 2_100, "hash-beta", beta_tools, 0)
            .unwrap();
        store.end_session(alpha, 1_500).unwrap();
        store.end_session(beta, 2_500).unwrap();
        drop(store);

        // Read them back the way `stats` does (read-only, fleet scan).
        let loaded = load_sessions(&dir);
        assert_eq!(loaded.len(), 2, "two seeded sessions must load");
        let stats_for = |name: &str| {
            loaded
                .iter()
                .find(|l| l.session.server_name == name)
                .unwrap_or_else(|| panic!("session for {name} not loaded"))
                .stats()
        };
        let alpha_tax = stats_for("alpha").context_tax.expect("alpha context tax");
        let beta_tax = stats_for("beta").context_tax.expect("beta context tax");

        // Estimator label and manifest identity are carried through verbatim.
        assert_eq!(alpha_tax.estimator, "o200k_base/anthropic/v2 (estimate)");
        assert_eq!(beta_tax.estimator, "o200k_base/anthropic/v2 (estimate)");
        assert_eq!(alpha_tax.manifest_hash, "hash-alpha");
        assert_eq!(beta_tax.manifest_hash, "hash-beta");

        // Tools are sorted by descending marginal, ties by name.
        assert_sorted_desc_then_name(&alpha_tax.tools);
        assert_sorted_desc_then_name(&beta_tax.tools);
        assert_eq!(alpha_tax.tools.len(), 3);
        assert_eq!(beta_tax.tools.len(), 2);

        // Marginals are not an allocation: their sum differs from the headline.
        let alpha_sum: i64 = alpha_tax.tools.iter().map(|t| t.marginal_est_tokens).sum();
        let beta_sum: i64 = beta_tax.tools.iter().map(|t| t.marginal_est_tokens).sum();
        assert_ne!(alpha_sum, alpha_tax.total_est_tokens as i64);
        assert_ne!(beta_sum, beta_tax.total_est_tokens as i64);

        // GOLDEN values from the fixed o200k_base tokenizer + anthropic
        // projection + method v2 (whole-manifest headline, anchored marginals).
        assert_eq!(alpha_tax.total_est_tokens, 114);
        assert_eq!(beta_tax.total_est_tokens, 97);
        let fleet_sum = alpha_tax.total_est_tokens + beta_tax.total_est_tokens;
        assert_eq!(fleet_sum, 211, "fleet context tax = sum over sessions");

        // GOLDEN marginals, in report order (descending marginal, name asc).
        let alpha_marginals: Vec<(&str, i64)> = alpha_tax
            .tools
            .iter()
            .map(|t| (t.name.as_str(), t.marginal_est_tokens))
            .collect();
        assert_eq!(
            alpha_marginals,
            vec![("alpha_write", 50), ("alpha_read", 43), ("alpha_tiny", 24)]
        );
        let beta_marginals: Vec<(&str, i64)> = beta_tax
            .tools
            .iter()
            .map(|t| (t.name.as_str(), t.marginal_est_tokens))
            .collect();
        assert_eq!(
            beta_marginals,
            vec![("beta_search", 63), ("beta_fetch", 35)]
        );

        // The golden headline is an independent whole-array count, not the
        // marginal sum (117 vs 114, 98 vs 97).
        assert_eq!(
            alpha_tax.total_est_tokens,
            independent_count(alpha_tools, Tokenizer::O200k, Projection::Anthropic)
        );
        assert_eq!(
            beta_tax.total_est_tokens,
            independent_count(beta_tools, Tokenizer::O200k, Projection::Anthropic)
        );

        // Projection: raw keeps the whole tool object, so its whole-manifest
        // total is at least the anthropic subset's, and every anthropic field
        // value survives in the raw object.
        let alpha_manifest = loaded
            .iter()
            .find(|l| l.session.server_name == "alpha")
            .unwrap()
            .manifests
            .last()
            .unwrap();
        let raw_tax =
            context_tax_for_manifest_with(alpha_manifest, Tokenizer::O200k, Projection::Raw)
                .expect("raw projection");
        let golden_tools: Value = serde_json::from_str(alpha_tools).unwrap();
        for tool in golden_tools.as_array().unwrap() {
            let subset = project_tool(tool, Projection::Anthropic).to_string();
            let raw = project_tool(tool, Projection::Raw).to_string();
            for value in serde_json::from_str::<Value>(&subset)
                .unwrap()
                .as_object()
                .unwrap()
                .values()
            {
                assert!(
                    raw.contains(&value.to_string()),
                    "anthropic value {value} missing from raw {raw}"
                );
            }
        }
        assert!(
            raw_tax.total_est_tokens >= alpha_tax.total_est_tokens,
            "raw={} anthropic={}",
            raw_tax.total_est_tokens,
            alpha_tax.total_est_tokens
        );

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(dir.join("fleet.db-wal"));
        let _ = std::fs::remove_file(dir.join("fleet.db-shm"));
    }

    /// A two-tool manifest used by the tokenizer/marginal/projection tests.
    fn manifest_with(canonical: &str) -> ManifestRow {
        ManifestRow {
            rowid: 1,
            session_id: 1,
            ts_us: 0,
            hash: "h".into(),
            canonical: canonical.into(),
            est_tokens: 1,
        }
    }

    fn session_with_manifest(canonical: &str) -> LoadedSession {
        LoadedSession {
            path: "x.db".into(),
            session: session(),
            frames: vec![],
            manifests: vec![manifest_with(canonical)],
        }
    }

    #[test]
    fn tax_breakdown_splits_components() {
        let manifest = manifest_with(
            r#"[{"name":"echo","description":"Echo text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]"#,
        );
        let breakdown = context_tax_breakdown(&manifest, Tokenizer::O200k).unwrap();
        assert!(breakdown.names_est_tokens > 0);
        assert!(breakdown.descriptions_est_tokens > 0);
        assert!(breakdown.schema_est_tokens > 0);
        assert_eq!(
            breakdown.total_est_tokens,
            Tokenizer::O200k.count(&manifest.canonical)
        );
    }

    #[test]
    fn tax_advice_finds_metadata_fragments_and_discovery() {
        // $schema/title/examples are removable, the same property schema
        // repeats across both tools, and the long description has a
        // cuttable second sentence.
        let tool = r#"{"name":"a","description":"Do a thing. This second sentence is cuttable and talks about details the model does not need every turn.","inputSchema":{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"owner":{"title":"Owner","type":"string","examples":["alice"]}}}}"#;
        let tool2 = tool.replace("\"name\":\"a\"", "\"name\":\"b\"");
        let manifest = manifest_with(&format!("[{tool},{tool2}]"));
        let advice = context_tax_advice(&manifest, Tokenizer::O200k);
        let rules: Vec<&str> = advice.iter().map(|a| a.rule.as_str()).collect();
        assert!(rules.contains(&"strip-schema-metadata"), "{rules:?}");
        assert!(rules.contains(&"dedupe-shared-fragments"), "{rules:?}");
        assert!(rules.contains(&"progressive-discovery"), "{rules:?}");
        for tip in &advice {
            assert!(tip.saved_est_tokens > 0, "{tip:?}");
        }
    }

    #[test]
    fn tax_diff_reports_added_removed_changed() {
        let previous =
            session_with_manifest(r#"[{"name":"echo","description":"old"},{"name":"gone"}]"#);
        let current = session_with_manifest(
            r#"[{"name":"echo","description":"a much longer description than before, with extra words"},{"name":"fresh"}]"#,
        );
        let diff = tax_diff(&previous, &current, Tokenizer::O200k).unwrap();
        assert_eq!(diff.added, vec!["fresh"]);
        assert_eq!(diff.removed, vec!["gone"]);
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].0, "echo");
        assert!(
            diff.changed[0].1 > 0,
            "longer description grew: {:?}",
            diff.changed[0]
        );
    }

    fn sample_manifest() -> ManifestRow {
        ManifestRow {
            rowid: 1,
            session_id: 1,
            ts_us: 0,
            hash: "sample".into(),
            canonical: r#"[{"name":"read","description":"Read a text file from disk.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"File path."}},"required":["path"]}},{"name":"write","description":"Write text to a file, replacing existing content.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}}]"#.into(),
            est_tokens: 0,
        }
    }

    #[test]
    fn tokenizer_parse_roundtrip() {
        for t in [Tokenizer::O200k, Tokenizer::Cl100k] {
            assert_eq!(Tokenizer::parse(t.as_str()), Some(t));
        }
        assert_eq!(Tokenizer::parse("gpt2"), None);
        assert_eq!(Tokenizer::default(), Tokenizer::O200k);
        for p in [Projection::Anthropic, Projection::Raw] {
            assert_eq!(Projection::parse(p.as_str()), Some(p));
        }
        assert_eq!(Projection::parse("openai"), None);
        assert_eq!(Projection::default(), Projection::Anthropic);
    }

    #[test]
    fn cl100k_differs_from_o200k() {
        let manifest = sample_manifest();
        let o200k =
            context_tax_for_manifest_with(&manifest, Tokenizer::O200k, Projection::Anthropic)
                .expect("o200k tax");
        let cl100k =
            context_tax_for_manifest_with(&manifest, Tokenizer::Cl100k, Projection::Anthropic)
                .expect("cl100k tax");

        // Different BPE merges, same manifest: the numbers must differ.
        assert_ne!(o200k.total_est_tokens, cl100k.total_est_tokens);
        // Each headline equals an independent whole-manifest count.
        assert_eq!(
            o200k.total_est_tokens,
            independent_count(&manifest.canonical, Tokenizer::O200k, Projection::Anthropic)
        );
        assert_eq!(
            cl100k.total_est_tokens,
            independent_count(
                &manifest.canonical,
                Tokenizer::Cl100k,
                Projection::Anthropic
            )
        );
        // Every surfaced number is labeled with its tokenizer/projection/version.
        assert_eq!(o200k.estimator, "o200k_base/anthropic/v2 (estimate)");
        assert_eq!(cl100k.estimator, "cl100k_base/anthropic/v2 (estimate)");
        assert_eq!(o200k.method_version, CONTEXT_TAX_METHOD_VERSION);
    }

    #[test]
    fn marginals_are_anchored_not_an_allocation() {
        let manifest = sample_manifest();
        let tax = context_tax_for_manifest_with(&manifest, Tokenizer::O200k, Projection::Anthropic)
            .expect("tax");
        assert!(tax.tools.len() >= 2, "need a multi-tool manifest");

        let tools: Value = serde_json::from_str(&manifest.canonical).unwrap();
        let tools = tools.as_array().unwrap();
        let anchor = Tokenizer::O200k.count("[]");
        for cost in &tax.tools {
            let tool = tools
                .iter()
                .find(|t| t.get("name").and_then(Value::as_str) == Some(cost.name.as_str()))
                .expect("reported tool exists");
            let single = Tokenizer::O200k
                .count(&Value::Array(vec![project_tool(tool, Projection::Anthropic)]).to_string());
            assert_eq!(cost.marginal_est_tokens, single as i64 - anchor as i64);
        }

        // Marginals overlap in the shared framing: they do not add up.
        let sum: i64 = tax.tools.iter().map(|t| t.marginal_est_tokens).sum();
        assert_ne!(sum, tax.total_est_tokens as i64);
    }

    #[test]
    fn raw_projection_contains_anthropic_fields() {
        let manifest = sample_manifest();
        let anthropic =
            context_tax_for_manifest_with(&manifest, Tokenizer::O200k, Projection::Anthropic)
                .expect("anthropic tax");
        let raw = context_tax_for_manifest_with(&manifest, Tokenizer::O200k, Projection::Raw)
            .expect("raw tax");

        let tools: Value = serde_json::from_str(&manifest.canonical).unwrap();
        for tool in tools.as_array().unwrap() {
            let subset = project_tool(tool, Projection::Anthropic);
            let full = project_tool(tool, Projection::Raw);
            let full_text = full.to_string();
            for (key, value) in subset.as_object().unwrap() {
                assert!(
                    full_text.contains(&value.to_string()),
                    "anthropic {key} value {value} missing from raw {full_text}"
                );
            }
        }
        // Raw can only add tokens, so its headline is at least the subset's.
        assert!(
            raw.total_est_tokens >= anthropic.total_est_tokens,
            "raw={} anthropic={}",
            raw.total_est_tokens,
            anthropic.total_est_tokens
        );
    }
}
