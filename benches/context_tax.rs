//! Bench: context-tax counting over a synthetic 50-tool manifest (P2-7).
//!
//! The manifest is fixed and built once in untimed setup; each iteration
//! re-counts the whole projected tools array plus the anchored marginals with
//! the selected tokenizer. Both `o200k_base` and `cl100k_base` are measured so
//! a tokenizer choice can be weighed against its cost.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use serde_json::{Value, json};

use mcpflight::stats::{Projection, Tokenizer, context_tax_for_manifest_with};
use mcpflight::store::ManifestRow;

/// Tools in the synthetic manifest.
const TOOLS: usize = 50;

/// A realistic-ish manifest: every tool has a description and an object schema
/// with a few typed properties and required fields.
fn synthetic_manifest(n: usize) -> ManifestRow {
    let tools: Vec<Value> = (0..n)
        .map(|i| {
            json!({
                "name": format!("tool_{i:02}"),
                "description": format!(
                    "Synthetic tool {i} that reads or writes documents in the workspace and returns a summary."
                ),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative path."},
                        "limit": {"type": "integer", "description": "Maximum entries to return."},
                        "recursive": {"type": "boolean", "description": "Descend into directories."},
                        "filters": {
                            "type": "array",
                            "items": {"type": "string"},
                            "description": "Glob filters applied to entries."
                        }
                    },
                    "required": ["path"]
                }
            })
        })
        .collect();
    ManifestRow {
        rowid: 1,
        session_id: 1,
        ts_us: 0,
        hash: "bench-context-tax".into(),
        canonical: Value::Array(tools).to_string(),
        est_tokens: 0,
    }
}

fn context_tax(c: &mut Criterion) {
    let manifest = synthetic_manifest(TOOLS);
    let mut group = c.benchmark_group("context_tax");
    for tokenizer in [Tokenizer::O200k, Tokenizer::Cl100k] {
        group.bench_function(format!("{TOOLS}_tools/{}", tokenizer.as_str()), |b| {
            b.iter(|| {
                black_box(context_tax_for_manifest_with(
                    black_box(&manifest),
                    tokenizer,
                    Projection::Anthropic,
                ))
            });
        });
    }
    group.finish();
}

criterion_group!(benches, context_tax);
criterion_main!(benches);
