# 06 - Fix Study: topology, store contention, replay safety, token cost

**Date:** 2026-12-14
**Why:** the v0 plan (PLAN.md / ARCHITECTURE.md) contained unverified assumptions. This note
records what the web actually says about each weak point, with sources, and what we changed.
Decisions landed: D-013..D-016 in `DECISIONS.md`.

## Q1. Where does the proxy sit? (fleet topology)

**Finding:** every working stdio MCP proxy inserts itself *per server*, in the host's MCP
config, in front of the server command — never in front of the agent.

- mcp-scope: "Put `npx -y @srujanchidarla/mcp-scope --` in front of the server command" in
  Claude Code / Cursor / VS Code / Codex config. Each wrapped server gets its own UI port
  (7337+). Running sessions register in `~/.mcp-scope/sessions/` so `ls` can find them;
  `--name` labels the session (default guessed from the command). Fleet dashboard is on
  their roadmap — currently one UI per server.
  Source: https://github.com/srujanchidarla/mcp-scope (README)
- mcpscope (td-02/mcp-observer): a dashboard process plus one worker proxy per server; all
  workers write traces into one shared SQLite DB. This *is* a fleet view already.
  Source: https://github.com/td-02/mcp-observer
- mcp-cassette: "wherever your client config points at the server command, wrap it" —
  `mcp-cassette record -o session.cassette.jsonl -- npx -y @modelcontextprotocol/server-github`.
  One cassette file per server/session.
  Source: https://mcpcassette.dev/

**Consequence for us:** `wrap` takes a *server* command only. Fleet view = aggregation over
per-session records discovered via a session registry directory. `--server-name` flag
(default: guessed from command basename, like mcp-scope).

## Q2. Many shim processes, one store? (SQLite contention)

**Finding:** WAL allows many readers + exactly one writer at a time (https://www.sqlite.org/wal.html).
With `busy_timeout=5000`, two competing writers measured 3,212–3,323 writes/s with **0 busy
errors**, vs ~283k–315k errors at `busy_timeout=0` (https://zeroexp.dev/library/sqlite-busy-timeout).
Rules that matter: set `busy_timeout` on *every* connection, start write transactions with
`BEGIN IMMEDIATE`, keep transactions short, never do slow work inside a transaction.
mcpscope runs exactly this in production shape: WAL + `synchronous=NORMAL` + `busy_timeout=5000`
with multiple worker processes on one DB (td-02/mcp-observer performance notes).

**Decision (D-014):** one store file *per session* (`~/.mcpflight/sessions/<id>.db` plus a
small registry entry), containing lock contention by construction. `stats`/`tui` aggregate by
scanning the registry. Shared-single-DB (mcpscope-style) remains a documented alternative if
cross-session queries get slow.

## Q3. Replay safety (side effects)

**Finding:** the ecosystem converged on two different operations that our plan conflated:

- **Mock replay (default, safe):** the recording is served as the server; the real upstream
  never runs. mcp-cassette `replay`: "anything unrecorded gets a clear JSON-RPC error",
  deterministic, no network (https://mcpcassette.dev/). mcporter: strict order matching,
  fail at first divergence (https://mcporter.sh/record-replay.html). L2M testing guide:
  strict should be the default; lenient (fall through to live) "brings back the flakiness
  and the side effects you were avoiding" (https://lsquarem.com/docs/learn/testing/testing-mcp-tools).
- **Live verify (opt-in, dangerous):** mcp-cassette `verify` re-fires recorded requests at
  the real server and diffs answers — a separate command. mcp-scope live replay warns in
  its own docs: "Send to server sends a real request, so a tool with side effects runs again."

**Decision (D-015):** `replay` = mock-by-default, strict, upstream never contacted.
`verify --live` = separate, gated (see Q4). Live replay of mutating tools is never default.

## Q4. Can annotations tell us which tools are safe to re-fire live?

**Finding:** MCP tool annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`,
`openWorldHint`) are official risk vocabulary — but the MCP maintainers warn explicitly:
hints are **untrusted**, a server can claim `readOnlyHint: true` and delete files anyway,
and defaults are pessimistic (no annotations ⇒ non-read-only, destructive, non-idempotent,
open-world). Source: https://blog.modelcontextprotocol.io/posts/2026-03-16-tool-annotations/

**Decision:** annotations are displayed and used for drift snapshots (mcp-cassette snapshots
include them), and for *filtering* live verify — tools without `readOnlyHint: true` are
skipped unless `--allow-mutating` is passed. But annotations alone never authorize live
execution: `--live` is an explicit user opt-in. Hints inform; they don't protect.

## Q5. Token cost of tool definitions — methodology and crowding

**Finding:** this niche exists and is measured, e.g.:

- tare-mcp (4★): `measureTools()` estimates Claude + OpenAI cl100k tokens per server/tool,
  budget checks, CLI + session telemetry mode. https://github.com/nishantmodak/tare-mcp
- mcp-checkup (2★): serializes each schema into each provider's wire format, counts with
  tiktoken `o200k_base` (exact for GPT-4o/5 family, ±~10% proxy for Anthropic/Gemini),
  optional exact Anthropic `count_tokens` API mode. https://github.com/mohitgurnani1/mcp-checkup
- mcp-context-cost (2★): canonical compact JSON of the `tools/list` result, `o200k_base`,
  explicitly a *floor/index*, not a client's exact bill; measured Claude divergence
  0.19×–1.93× of the o200k number. https://athakur3.github.io/mcp-context-cost/METHODOLOGY.html

**Decision (D-016):** we capture `tools/list` payloads *on the wire* during real sessions
(no config spawning needed), canonicalize `{name, description, input_schema}`, estimate with
`o200k_base` (tiktoken-rs), and always label the estimator. This is the README hero number —
but note honestly: every standalone token-cost tool sits at 0–4★. Token cost alone does not
win stars; it must ride on top of capture.

## Q6. Windows child-process management in Rust

**Finding:** `tokio-process-tools` 0.11.4 (MIT OR Apache-2.0, MSRV 1.89 — matches ours)
wraps `tokio::process::Command` with: `CREATE_NEW_PROCESS_GROUP` + anonymous Job Object
assignment after spawn, `lossy_without_backpressure()` streams (slow consumer ⇒ drop, never
block the child — exactly our recorder policy), and graceful CTRL_BREAK → TerminateJobObject
escalation. Caveat documented upstream: grandchildren forked in the small window before Job
Object assignment are not captured. Source: https://github.com/lpotthast/tokio-process-tools

**Decision:** P1-1 includes a spike: evaluate `tokio-process-tools` against hand-rolling with
the `windows` crate; pick one, record as ADR. Acceptance includes a Windows process-tree kill test.

## Q7. Competitor update (changes our differentiation claims)

- **mcp-cassette** (ivermin1123, TypeScript, Apache-2.0, **1★**): record (per-server shim →
  JSONL), mock replay, contract snapshot with drift tiers **including annotations**,
  16-rule poisoning lint (OWASP MCP Top 10 / SAFE-MCP), result linting, redaction with
  deterministic placeholders that keep replay matching. This is better than our original
  Phase 3+5 sketch — and it has 1 star. Distribution beats features.
  Source: https://mcpcassette.dev/ , https://github.com/ivermin1123/mcp-cassette
- **mcpscope** (td-02, Go, MIT, **4★**): already ships fleet dashboard, SQLite traces,
  replay `--fail-on-error --max-latency-ms`, schema snapshot/diff, budgets, alerts,
  Prometheus. Our "six gaps" differentiation is partially already built by others.
  Source: https://github.com/td-02/mcp-observer

**Honest repositioning:** the defensible wedge is now: Rust single binary + terminal-native
TUI (competitors are browser UIs), OTel MCP-semconv export (nobody emits it yet), and
token-cost measured from real captured sessions. Anonymous-quality implementations sit at
1–4★; the demo and the launch channel are the product.

## What changed in the docs because of this study

| Doc | Change |
|---|---|
| `DECISIONS.md` | D-003/D-004/D-005 accepted; D-013 name `mcpflight`; D-014 topology+store; D-015 replay modes; D-016 token methodology |
| `docs/design/ARCHITECTURE.md` | §1.1/§2.0 topology (per-server shim, registry, per-session files); recorder never blocks forward path; replay split mock/live; Windows spike |
| `docs/plans/PLAN.md` | commands renamed; hero metric = context tax; differentiation narrowed per Q7; timeline 8–12 wk part-time; risks updated (mcp-cassette, mcpscope) |
| `docs/plans/PLAN.md` | new tasks P1-7 (registry+server-name), P2-6 (context tax), P3-4 (live verify gated); P3-1 becomes mock replay; slimmer verification P0–P2 |
| `docs/FIX_STATUS.yaml` | new tasks added PROPOSED; sync verified |
| `docs/engineering/CODING_TRAIL.md` | review per-task only from P3; phase-gate verification for P0–P2 |
