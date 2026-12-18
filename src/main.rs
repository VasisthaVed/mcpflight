//! mcpflight CLI entry point.
//!
//! stdout discipline: `wrap` and `replay` reserve stdout for protocol
//! frames; every other command prints human output to stdout and
//! diagnostics/errors to stderr.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

use mcpflight::config;
use mcpflight::export::{
    default_out_name, export_jsonl, metrics_payload, otlp_payload, post_otlp, post_otlp_metrics,
};
use mcpflight::redact::RedactPolicy;
use mcpflight::relay::{WrapOptions, wrap};
use mcpflight::replay::serve_mock_with;
use mcpflight::rules::audit_session;
use mcpflight::stats::{
    Projection, Tokenizer, context_tax_advice, context_tax_breakdown, estimator_label,
    format_stats_text, load_sessions, resolve_sessions, tax_diff,
};
use mcpflight::store::Result;
use mcpflight::verify::{VerifyOptions, verify_live};

#[derive(Parser)]
#[command(
    name = "mcpflight",
    version,
    about = "Observability for MCP: capture, measure, and replay Model Context Protocol traffic",
    long_about = "mcpflight sits per-server between an MCP client and an MCP server, \
records every JSON-RPC frame unchanged, and lets you measure latency, errors, and \
context tax (the tokens tool definitions burn before the first prompt)."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Capture traffic for one MCP server (per-server shim in host config).
    /// With --url, run as an HTTP capture proxy instead of a stdio shim.
    Wrap {
        /// Label for this server in stats/TUI (default: guessed from command).
        #[arg(long)]
        server_name: Option<String>,
        /// Payload capture policy: off | redacted | full (default: redacted).
        #[arg(long, default_value = "redacted")]
        capture_content: String,
        /// Upstream Streamable HTTP endpoint to proxy to (http or https).
        /// Point your client's MCP URL at --listen instead. Cannot combine
        /// with a server command.
        #[arg(long, conflicts_with = "command")]
        url: Option<String>,
        /// Loopback address the HTTP proxy listens on.
        #[arg(long, default_value = "127.0.0.1:8765")]
        listen: String,
        /// The MCP server command to wrap, after `--`.
        #[arg(required_unless_present = "url", trailing_var_arg = true)]
        command: Vec<String>,
    },
    /// Put the wrap shim in front of this host's MCP servers (backs up configs).
    Init {
        /// Config file(s) to edit; default: auto-detect Claude Code/Desktop/Cursor.
        #[arg(long)]
        config: Vec<PathBuf>,
        /// Show what would change without writing anything.
        #[arg(long)]
        dry_run: bool,
        /// Apply without the confirmation prompt.
        #[arg(long)]
        yes: bool,
    },
    /// Aggregate latency, errors, and context tax from recorded sessions.
    Stats {
        /// Restrict to one session (uid or unique prefix); default: all.
        session: Option<String>,
        /// Machine-readable JSON output.
        #[arg(long)]
        json: bool,
        /// Tokenizer for context-tax estimates: o200k | cl100k.
        #[arg(long, default_value = "o200k")]
        tokenizer: String,
        /// Tool projection for context-tax estimates: anthropic | raw.
        #[arg(long, default_value = "anthropic")]
        projection: String,
        /// Context window size for the tax share, e.g. 200k or 1000000.
        #[arg(long)]
        window: Option<String>,
        /// Show the tax breakdown and evidence-backed savings estimates.
        #[arg(long)]
        advise: bool,
        /// Compare against another session's latest manifest (uid or prefix).
        #[arg(long)]
        diff: Option<String>,
    },
    /// Multi-session timeline in the terminal (live tail, detail pane, filters).
    Tui {
        /// Restrict to one session (uid or unique prefix); default: all.
        session: Option<String>,
    },
    /// Safely replay a session from its recording (mock server; upstream never runs).
    Replay {
        /// Session to replay (uid or unique prefix).
        session: String,
        /// CI gate: exit with code 1 if any served exchange produced an error
        /// response (recorded JSON-RPC error, `isError: true` result, or a
        /// request the recording could not answer).
        #[arg(long)]
        fail_on_error: bool,
        /// CI gate: exit with code 1 if any recorded response served during
        /// this replay took longer than N milliseconds (strictly greater).
        #[arg(long, value_name = "N")]
        max_latency_ms: Option<u64>,
        /// JSON pointer to strip before matching (repeatable), e.g.
        /// --ignore-pointer /params/traceId for volatile per-run fields
        /// beyond the built-in `_meta` handling.
        #[arg(long = "ignore-pointer", value_name = "POINTER")]
        ignore_pointers: Vec<String>,
    },
    /// Check a session against a live server. Without --live: drift-check
    /// tools/list only (no calls executed). With --live: re-fire recorded
    /// calls and diff (gated).
    Verify {
        /// Actually execute recorded calls against the live server (re-runs
        /// tool calls!). Omit for the no-call drift check.
        #[arg(long)]
        live: bool,
        /// With --live: also re-fire tools not annotated read-only.
        #[arg(long)]
        allow_mutating: bool,
        /// Session to verify.
        session: String,
        /// The live server command, after `--`.
        #[arg(required = true, trailing_var_arg = true)]
        command: Vec<String>,
    },
    /// Export a session as JSONL, OTel spans (JSON), or OTLP push.
    Export {
        /// Session to export (uid or unique prefix).
        session: String,
        /// Format: jsonl | otel | otlp.
        #[arg(long, default_value = "jsonl")]
        format: String,
        /// Write to this file instead of stdout (otlp ignores this).
        #[arg(long)]
        out: Option<PathBuf>,
        /// OTLP collector endpoint for --format otlp.
        #[arg(long, default_value = "http://127.0.0.1:4318")]
        endpoint: String,
    },
    /// Run a read-only SQL query against one session store.
    Query {
        /// Session to query (uid or unique prefix).
        session: String,
        /// SQL to run (SELECT expected; the store is opened read-only).
        #[arg(long)]
        sql: String,
        /// Maximum rows returned.
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        /// Human table output instead of JSON.
        #[arg(long)]
        table: bool,
    },
    /// List recorded sessions.
    Sessions {
        /// Machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Delete old session stores (retention policy).
    Prune {
        /// Delete stores older than this (e.g. 30d, 12h).
        #[arg(long)]
        older_than: Option<String>,
        /// Delete oldest stores until the sessions dir is under this size (e.g. 500MB).
        #[arg(long)]
        max_size: Option<String>,
        /// Show what would be deleted without deleting.
        #[arg(long)]
        dry_run: bool,
    },
    /// Audit sessions for anomalies (manifest drift, suspicious tools, loops…).
    Audit {
        /// Restrict to one session; default: all.
        session: Option<String>,
        /// Machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Check config paths, permissions, and storage.
    Doctor {
        /// Machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Print a shell completion script to stdout.
    Completions {
        /// Target shell.
        shell: clap_complete::Shell,
    },
    /// Print the man page (roff) to stdout.
    Man,
}

fn load_resolved(query: Option<&str>) -> Result<Vec<mcpflight::stats::LoadedSession>> {
    let dir = config::ensure_sessions_dir()?;
    let loaded = load_sessions(&dir);
    if loaded.is_empty() {
        return Err(format!(
            "no sessions recorded yet (looked in {}) - run a server through `mcpflight wrap` first",
            dir.display()
        )
        .into());
    }
    let resolved = resolve_sessions(&loaded, query)?;
    Ok(resolved.into_iter().cloned().collect())
}

fn load_one(query: &str) -> Result<mcpflight::stats::LoadedSession> {
    let mut v = load_resolved(Some(query))?;
    if v.len() != 1 {
        return Err(format!("session '{query}' is ambiguous").into());
    }
    Ok(v.remove(0))
}

fn write_out(out_path: &Option<PathBuf>, text: &str) -> Result<()> {
    match out_path {
        Some(p) => {
            std::fs::write(p, text)?;
            eprintln!("mcpflight: wrote {}", p.display());
        }
        None => {
            print!("{text}");
        }
    }
    Ok(())
}

/// Number of spans in an OTLP/JSON payload built by `otlp_payload`.
fn otlp_span_count(payload: &serde_json::Value) -> usize {
    payload["resourceSpans"][0]["scopeSpans"][0]["spans"]
        .as_array()
        .map(|a| a.len())
        .unwrap_or(0)
}

fn cmd_wrap(
    server_name: Option<String>,
    capture_content: &str,
    url: Option<&str>,
    listen: &str,
    command: &[String],
) -> Result<ExitCode> {
    let Some(policy) = RedactPolicy::parse(capture_content) else {
        eprintln!(
            "mcpflight wrap: --capture-content must be off|redacted|full (got '{capture_content}')"
        );
        return Ok(ExitCode::from(2));
    };
    if url.is_some() && !command.is_empty() {
        eprintln!("mcpflight wrap: --url cannot be combined with a server command");
        return Ok(ExitCode::from(2));
    }
    // Keyed manifest hashes (D-033): a failure here degrades to unkeyed
    // hashing instead of blocking capture.
    let manifest_key = match config::load_or_create_key() {
        Ok(key) => Some(key),
        Err(e) => {
            eprintln!(
                "mcpflight wrap: manifest key unavailable ({e}); manifest hashes fall back to unkeyed sha256"
            );
            None
        }
    };
    let opts = WrapOptions {
        server_name,
        policy,
        manifest_key,
    };
    let code = match url {
        Some(u) => mcpflight::http::wrap_http(&opts, u, listen)?,
        None => wrap(&opts, command)?,
    };
    Ok(ExitCode::from(code.clamp(0, 255) as u8))
}

/// Parse a token count like `200000`, `200k` or `1m`.
fn parse_token_count(text: &str) -> Result<usize> {
    let text = text.trim().to_lowercase();
    let (number, scale) = if let Some(rest) = text.strip_suffix('m') {
        (rest, 1_000_000)
    } else if let Some(rest) = text.strip_suffix('k') {
        (rest, 1_000)
    } else {
        (text.as_str(), 1)
    };
    number
        .parse::<f64>()
        .ok()
        .filter(|n| *n > 0.0)
        .map(|n| (n * scale as f64) as usize)
        .ok_or_else(|| {
            format!("invalid token count '{text}' (expected e.g. 200000, 200k, 1m)").into()
        })
}

fn cmd_stats(
    query: Option<&str>,
    json: bool,
    tokenizer: &str,
    projection: &str,
    window: Option<&str>,
    advise: bool,
    diff: Option<&str>,
) -> Result<ExitCode> {
    let tokenizer = Tokenizer::parse(tokenizer)
        .ok_or_else(|| format!("unknown tokenizer '{tokenizer}' (expected o200k|cl100k)"))?;
    let projection = Projection::parse(projection)
        .ok_or_else(|| format!("unknown projection '{projection}' (expected anthropic|raw)"))?;
    let window = window.map(parse_token_count).transpose()?;
    let sessions = load_resolved(query)?;
    let stats: Vec<_> = sessions
        .iter()
        .map(|s| s.stats_with(tokenizer, projection))
        .collect();
    let previous = match diff {
        Some(other) => Some(load_one(other)?),
        None => None,
    };
    if json {
        if window.is_none() && !advise && previous.is_none() {
            println!("{}", serde_json::to_string_pretty(&stats)?);
            return Ok(ExitCode::SUCCESS);
        }
        let mut rows = Vec::new();
        for (session, stat) in sessions.iter().zip(&stats) {
            let mut row = serde_json::json!({ "stats": stat });
            if let Some(window) = window {
                row["window_tokens"] = window.into();
                row["window_share"] = stat
                    .context_tax
                    .as_ref()
                    .map(|t| t.total_est_tokens as f64 / window as f64)
                    .into();
            }
            if advise && let Some(manifest) = session.manifests.last() {
                row["tax_breakdown"] =
                    serde_json::to_value(context_tax_breakdown(manifest, tokenizer))?;
                row["tax_advice"] = serde_json::to_value(context_tax_advice(manifest, tokenizer))?;
            }
            if let Some(previous) = &previous {
                row["tax_diff"] = serde_json::to_value(tax_diff(previous, session, tokenizer))?;
            }
            rows.push(row);
        }
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        let mut fleet_tax = 0usize;
        for (session, stat) in sessions.iter().zip(&stats) {
            print!("{}", format_stats_text(stat));
            if let Some(tax) = &stat.context_tax {
                fleet_tax += tax.total_est_tokens;
                if let Some(window) = window {
                    println!(
                        "  context window: {} tokens - context tax is {:.1}% of the window",
                        window,
                        tax.total_est_tokens as f64 * 100.0 / window as f64
                    );
                }
            }
            if advise && let Some(manifest) = session.manifests.last() {
                if let Some(breakdown) = context_tax_breakdown(manifest, tokenizer) {
                    let share = |part: usize| {
                        if breakdown.total_est_tokens == 0 {
                            0.0
                        } else {
                            part as f64 * 100.0 / breakdown.total_est_tokens as f64
                        }
                    };
                    println!(
                        "  tax breakdown: schema {:.0}% ({} tok) descriptions {:.0}% ({}) names {:.0}% ({}) structure {} tok",
                        share(breakdown.schema_est_tokens),
                        breakdown.schema_est_tokens,
                        share(breakdown.descriptions_est_tokens),
                        breakdown.descriptions_est_tokens,
                        share(breakdown.names_est_tokens),
                        breakdown.names_est_tokens,
                        breakdown.structure_est_tokens
                    );
                }
                let advice = context_tax_advice(manifest, tokenizer);
                if advice.is_empty() {
                    println!("  advice: nothing to trim - the tool definitions are already lean");
                } else {
                    println!("  advice (estimates, same tokenizer):");
                    for tip in advice {
                        println!(
                            "    {:<24} -{} tokens  {}",
                            tip.rule, tip.saved_est_tokens, tip.note
                        );
                    }
                }
            }
            if let Some(previous) = &previous
                && let Some(diff) = tax_diff(previous, session, tokenizer)
            {
                let signed = |n: i64| format!("{n:+}");
                println!(
                    "  vs {}: {} tokens",
                    diff.previous_uid,
                    signed(diff.total_delta_tokens)
                );
                if !diff.added.is_empty() {
                    println!("    added:   {}", diff.added.join(", "));
                }
                if !diff.removed.is_empty() {
                    println!("    removed: {}", diff.removed.join(", "));
                }
                if !diff.changed.is_empty() {
                    let changed: Vec<String> = diff
                        .changed
                        .iter()
                        .map(|(name, delta)| format!("{name} ({delta:+})"))
                        .collect();
                    println!("    changed: {}", changed.join(", "));
                }
            }
        }
        if stats.len() > 1 {
            println!(
                "fleet context tax: ~{fleet_tax} tokens [{}]",
                estimator_label(tokenizer, projection)
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_sessions(json: bool) -> Result<ExitCode> {
    let dir = config::ensure_sessions_dir()?;
    let loaded = load_sessions(&dir);
    if json {
        let rows: Vec<_> = loaded
            .iter()
            .map(|l| {
                serde_json::json!({
                    "uid": l.session.uid,
                    "server_name": l.session.server_name,
                    "started_at_us": l.session.started_at_us,
                    "ended": l.session.ended_at_us.is_some(),
                    "frames": l.frames.len(),
                    "errors": l.frames.iter().filter(|f| f.is_error).count(),
                    "dropped_records": l.session.dropped_records,
                    "size_bytes": mcpflight::retention::store_size(&l.path),
                    "path": l.path.display().to_string(),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else if loaded.is_empty() {
        println!("no sessions recorded yet (looked in {})", dir.display());
    } else {
        for l in &loaded {
            let started = mcpflight::store::format_ts_us(l.session.started_at_us);
            let state = if l.session.ended_at_us.is_some() {
                "done"
            } else {
                "running"
            };
            println!(
                "{:<48} {:<20} {} frames={} errors={} dropped={} [{}]",
                l.session.uid,
                l.session.server_name,
                started,
                l.frames.len(),
                l.frames.iter().filter(|f| f.is_error).count(),
                l.session.dropped_records,
                state
            );
        }
        // Same file may appear once per session; count each store once.
        let mut paths: Vec<&Path> = loaded.iter().map(|l| l.path.as_path()).collect();
        paths.sort();
        paths.dedup();
        let total: u64 = paths
            .iter()
            .map(|p| mcpflight::retention::store_size(p))
            .sum();
        println!(
            "\ntotal: {} across {} store file(s) - `mcpflight prune --older-than 30d` to reclaim",
            mcpflight::retention::human_bytes(total),
            paths.len()
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `mcpflight prune`: delete old session stores under explicit policies.
fn cmd_prune(older_than: Option<&str>, max_size: Option<&str>, dry_run: bool) -> Result<ExitCode> {
    use mcpflight::retention;
    if older_than.is_none() && max_size.is_none() {
        return Err(
            "nothing to do: pass --older-than <e.g. 30d> and/or --max-size <e.g. 500MB>".into(),
        );
    }
    let age = older_than.map(retention::parse_duration).transpose()?;
    let cap = max_size.map(retention::parse_size).transpose()?;
    let files = retention::scan(&config::sessions_dir());
    let before: u64 = files.iter().map(|f| f.size_bytes).sum();
    let doomed = retention::plan_prune(&files, mcpflight::store::now_us(), age, cap);
    let mut freed = 0u64;
    for &i in &doomed {
        let f = &files[i];
        if dry_run {
            println!(
                "would delete  {:<40} {:>10}  {}",
                f.uid,
                retention::human_bytes(f.size_bytes),
                f.path.display()
            );
        } else {
            match retention::delete_store(&f.path) {
                Ok(bytes) => {
                    freed += bytes;
                    println!(
                        "deleted       {:<40} {:>10}",
                        f.uid,
                        retention::human_bytes(bytes)
                    );
                }
                Err(e) => eprintln!("could not delete {}: {e}", f.path.display()),
            }
        }
    }
    let active = files.iter().filter(|f| f.active).count();
    println!(
        "{} store file(s), {} total, {} active capture(s) kept - {}",
        files.len(),
        retention::human_bytes(before),
        active,
        if dry_run {
            format!("dry run: {} store(s) would be deleted", doomed.len())
        } else {
            format!(
                "{} store(s) deleted, {} freed",
                doomed.len(),
                retention::human_bytes(freed)
            )
        }
    );
    Ok(ExitCode::SUCCESS)
}

fn cmd_query(session: &str, sql: &str, limit: usize, table: bool) -> Result<ExitCode> {
    let loaded = load_one(session)?;
    let mut store = mcpflight::store::Store::open_existing(&loaded.path)?;
    let (columns, rows) = store.run_query(sql, limit)?;
    if table {
        let widths: Vec<usize> = columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                rows.iter()
                    .map(|r| display_value(&r[i]).len())
                    .max()
                    .unwrap_or(0)
                    .max(c.len())
            })
            .collect();
        let line = |cells: &[String]| {
            cells
                .iter()
                .zip(&widths)
                .map(|(c, w)| format!("{c:<width$}", width = w))
                .collect::<Vec<_>>()
                .join("  ")
        };
        println!("{}", line(&columns));
        for row in &rows {
            println!(
                "{}",
                line(&row.iter().map(display_value).collect::<Vec<_>>())
            );
        }
    } else {
        let objects: Vec<serde_json::Value> = rows
            .iter()
            .map(|r| {
                let mut obj = serde_json::Map::new();
                for (i, c) in columns.iter().enumerate() {
                    obj.insert(c.clone(), r[i].clone());
                }
                serde_json::Value::Object(obj)
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&objects)?);
    }
    Ok(ExitCode::SUCCESS)
}

fn display_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn cmd_export(
    query: &str,
    format: &str,
    out: &Option<PathBuf>,
    endpoint: &str,
) -> Result<ExitCode> {
    let loaded = load_one(query)?;
    match format {
        "jsonl" => {
            let text = export_jsonl(&loaded);
            write_out(out, &text)?;
        }
        "otel" => {
            let payload = otlp_payload(&loaded);
            let text = serde_json::to_string_pretty(&payload)?;
            let text = format!("{text}\n");
            if out.is_none() {
                eprintln!(
                    "mcpflight export: {} spans (default name {})",
                    otlp_span_count(&payload),
                    default_out_name(&loaded, format)
                );
            }
            write_out(out, &text)?;
        }
        "otlp" => {
            let payload = otlp_payload(&loaded);
            let n = otlp_span_count(&payload);
            post_otlp(endpoint, &payload)?;
            post_otlp_metrics(endpoint, &metrics_payload(&loaded))?;
            eprintln!("mcpflight export: posted {n} spans and 2 metric histograms to {endpoint}");
        }
        other => {
            eprintln!("mcpflight export: unknown format '{other}' (expected jsonl|otel|otlp)");
            return Ok(ExitCode::from(2));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_verify(
    live: bool,
    allow_mutating: bool,
    query: &str,
    command: &[String],
) -> Result<ExitCode> {
    let loaded = load_one(query)?;
    if !live {
        // Default path (P3-8): drift check only. No recorded call is
        // re-fired, so this is safe against production servers and CI.
        eprintln!(
            "mcpflight verify: drift check (no tool calls will be executed) against: {}",
            command.join(" ")
        );
        let report = mcpflight::verify::drift_check(&loaded, command)?;
        if report.drifted {
            println!("drift: live tools/list differs from the latest recording");
            println!(
                "  recorded manifest: {}",
                &report.recorded_hash[..12.min(report.recorded_hash.len())]
            );
            println!(
                "  live manifest:     {} ({} tools)",
                report
                    .live_hashes
                    .first()
                    .map(|h| &h[..12.min(h.len())])
                    .unwrap_or("?"),
                report.tool_count
            );
            return Ok(ExitCode::from(1));
        }
        println!(
            "drift: live tools/list matches the latest recording ({} tools)",
            report.tool_count
        );
        return Ok(ExitCode::SUCCESS);
    }
    eprintln!(
        "mcpflight verify: LIVE mode - recorded calls will execute against: {}",
        command.join(" ")
    );
    let report = verify_live(&loaded, command, &VerifyOptions { allow_mutating })?;
    println!(
        "checked={} matched={} matched_after_redaction={} differed={} skipped_mutating={} missing_response={}",
        report.checked,
        report.matched,
        report.matched_after_redaction,
        report.differed,
        report.skipped_mutating,
        report.missing_response
    );
    for d in &report.diffs {
        println!("  DIFF {d}");
    }
    Ok(if report.differed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_replay(
    fail_on_error: bool,
    max_latency_ms: Option<u64>,
    ignore_pointers: &[String],
    query: &str,
) -> Result<ExitCode> {
    let loaded = load_one(query)?;
    let report = serve_mock_with(&loaded, ignore_pointers)?;
    let mut failed = false;
    if fail_on_error && report.errors > 0 {
        eprintln!(
            "mcpflight replay: --fail-on-error: {} error response(s) served",
            report.errors
        );
        failed = true;
    }
    if let Some(limit_ms) = max_latency_ms
        && let Some(max_us) = report.max_latency_us
    {
        let limit_us = i64::try_from(limit_ms.saturating_mul(1000)).unwrap_or(i64::MAX);
        if max_us > limit_us {
            eprintln!(
                "mcpflight replay: --max-latency-ms: served response took {max_us}us (limit {limit_ms}ms)"
            );
            failed = true;
        }
    }
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_audit(query: Option<&str>, json: bool) -> Result<ExitCode> {
    let sessions = load_resolved(query)?;
    let mut all_findings: Vec<Vec<mcpflight::rules::Finding>> =
        sessions.iter().map(audit_session).collect();
    for (idx, finding) in mcpflight::rules::cross_server_shadowing(&sessions) {
        all_findings[idx].push(finding);
    }
    if json {
        let mut rows = Vec::new();
        for (s, findings) in sessions.iter().zip(&all_findings) {
            for f in findings {
                rows.push(serde_json::json!({
                    "session": s.session.uid,
                    "rule": f.rule,
                    "severity": f.severity,
                    "message": f.message,
                    "frame_seq": f.frame_seq,
                    "owasp": f.owasp,
                }));
            }
        }
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        for (s, findings) in sessions.iter().zip(&all_findings) {
            for f in findings {
                let tag = f
                    .owasp
                    .as_deref()
                    .map(|o| format!(" ({o})"))
                    .unwrap_or_default();
                println!(
                    "[{}] {}{tag} {}: {}",
                    f.severity.to_uppercase(),
                    f.rule,
                    s.session.uid,
                    f.message
                );
            }
        }
    }
    let has_error = all_findings
        .iter()
        .any(|fs| fs.iter().any(|f| f.severity == "error"));
    Ok(if has_error {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

/// Check whether `dir` accepts new files by writing and removing a probe.
/// A missing/unwritable directory is a diagnosis, not an error to abort on.
fn probe_writable(dir: &Path) -> bool {
    let probe = dir.join(".doctor-probe");
    if std::fs::write(&probe, b"ok").is_err() {
        return false;
    }
    let _ = std::fs::remove_file(&probe);
    true
}

fn cmd_doctor(json: bool) -> Result<ExitCode> {
    let home = config::home_dir();
    let dir = config::ensure_sessions_dir()?;
    let writable = probe_writable(&dir);
    let count = load_sessions(&dir).len();
    if json {
        println!(
            "{}",
            serde_json::json!({
                "version": env!("CARGO_PKG_VERSION"),
                "home": home.display().to_string(),
                "sessions_dir": dir.display().to_string(),
                "sessions_dir_writable": writable,
                "recorded_sessions": count,
            })
        );
    } else {
        println!("mcpflight {}", env!("CARGO_PKG_VERSION"));
        println!("home:           {}", home.display());
        println!("sessions dir:   {} (writable: {writable})", dir.display());
        println!("recorded:       {count} session(s)");
        if !writable {
            println!(
                "diagnosis:      sessions dir is not writable - `mcpflight wrap` cannot record new sessions"
            );
        }
    }
    Ok(if writable {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// `mcpflight init`: wrap every stdio server in the host's JSON MCP configs.
fn cmd_init(config: &[PathBuf], dry_run: bool, yes: bool) -> Result<ExitCode> {
    let paths = if config.is_empty() {
        mcpflight::init::detect_configs()
    } else {
        config.to_vec()
    };
    if paths.is_empty() {
        eprintln!(
            "mcpflight init: no MCP config found (looked for ~/.claude.json, ~/.cursor/mcp.json, \
             %APPDATA%/Claude/claude_desktop_config.json); pass --config <path>"
        );
        return Ok(ExitCode::FAILURE);
    }
    let reports = mcpflight::init::run_init(&paths, dry_run, yes)?;
    let wrapped: usize = reports.iter().map(|r| r.wrapped.len()).sum();
    let backups: usize = reports.iter().filter(|r| r.backup.is_some()).count();
    if dry_run {
        eprintln!(
            "mcpflight init: dry run - {wrapped} server(s) would be wrapped across {} file(s)",
            reports.len()
        );
    } else {
        eprintln!(
            "mcpflight init: wrapped {wrapped} server(s) in {backups} file(s) (backups kept next to each config)"
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result: Result<ExitCode> = (|| match &cli.command {
        Commands::Wrap {
            server_name,
            capture_content,
            url,
            listen,
            command,
        } => cmd_wrap(
            server_name.clone(),
            capture_content,
            url.as_deref(),
            listen,
            command,
        ),
        Commands::Init {
            config,
            dry_run,
            yes,
        } => cmd_init(config, *dry_run, *yes),
        Commands::Stats {
            session,
            json,
            tokenizer,
            projection,
            window,
            advise,
            diff,
        } => cmd_stats(
            session.as_deref(),
            *json,
            tokenizer,
            projection,
            window.as_deref(),
            *advise,
            diff.as_deref(),
        ),
        Commands::Tui { session } => {
            let sessions = load_resolved(session.as_deref())?;
            mcpflight::tui::run(sessions)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Replay {
            session,
            fail_on_error,
            max_latency_ms,
            ignore_pointers,
        } => cmd_replay(*fail_on_error, *max_latency_ms, ignore_pointers, session),
        Commands::Verify {
            live,
            allow_mutating,
            session,
            command,
        } => cmd_verify(*live, *allow_mutating, session, command),
        Commands::Export {
            session,
            format,
            out,
            endpoint,
        } => cmd_export(session, format, out, endpoint),
        Commands::Sessions { json } => cmd_sessions(*json),
        Commands::Query {
            session,
            sql,
            limit,
            table,
        } => cmd_query(session, sql, *limit, *table),
        Commands::Prune {
            older_than,
            max_size,
            dry_run,
        } => cmd_prune(older_than.as_deref(), max_size.as_deref(), *dry_run),
        Commands::Audit { session, json } => cmd_audit(session.as_deref(), *json),
        Commands::Doctor { json } => cmd_doctor(*json),
        Commands::Completions { shell } => {
            clap_complete::generate(
                *shell,
                &mut Cli::command(),
                "mcpflight",
                &mut std::io::stdout(),
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::Man => {
            let man = clap_mangen::Man::new(Cli::command());
            man.render(&mut std::io::stdout())?;
            Ok(ExitCode::SUCCESS)
        }
    })();
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("mcpflight: error: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_writable_detects_file_in_place_of_dir() {
        let dir = std::env::temp_dir().join(format!(
            "mcpflight-doctor-probe-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(probe_writable(&dir));

        // A path whose parent is a regular file cannot be written to.
        let file = dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        assert!(!probe_writable(&file));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn completions_and_manpage_render_the_cli() {
        let mut bash = Vec::new();
        clap_complete::generate(
            clap_complete::Shell::Bash,
            &mut Cli::command(),
            "mcpflight",
            &mut bash,
        );
        let bash = String::from_utf8(bash).unwrap();
        assert!(bash.contains("mcpflight"), "bash completions name the bin");
        assert!(bash.contains("wrap"), "subcommands complete");

        let mut man = Vec::new();
        clap_mangen::Man::new(Cli::command())
            .render(&mut man)
            .unwrap();
        let man = String::from_utf8(man).unwrap();
        assert!(man.contains(".TH"), "man page has a header");
        assert!(man.contains("mcpflight"));
        assert!(man.contains("drift"), "man documents the verify modes");
    }
}
