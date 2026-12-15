# PLAN.md - the human plan

> Public name: **mcpflight** (D-013; registration is task P0-1). Folder codename: `mcp-lens`.
> Evidence behind the 2026-12-14 fixes: `docs/research/06-fix-study.md`.

## 1. The problem

MCP is now the default way AI agents reach tools (~47k servers in the official registry,
~500M monthly SDK downloads, every major client supports it). But it is a black box:

- You cannot see what was actually sent over the wire (validated across Reddit, dev.to, issue trackers).
- Context/token cost per server or tool is invisible: 13 servers = 392 tool definitions = 31% of a 128K window gone before the first prompt.
- Config sprawls across every client, auth is the #1 time sink (per the MCP maintainers themselves).
- Tool schemas silently change ("rug pulls"): 40.6% of multi-version registry servers changed what they advertise between versions.
- There are 382 MCP-related CVEs in NVD to Oct 2026.

## 2. Why now

The `2026-07-28` spec reset the field (stateless core, header routing, Logging deprecated,
no in-band server telemetry). OTel MCP semantic conventions exist but are Development-status and
few open-source tools emit them. Commercial APM vendors (Sentry, Datadog, Vercel) are entering via
SDK instrumentation - nobody owns transparent local capture + replay *with* OTel export.

## 3. What we build (v0)

A local-first, client-agnostic **MCP traffic lens** in Rust. It is installed **per server**
in the host's MCP config as a shim - never around the agent process (D-014):

```json
{ "mcpServers": { "filesystem": { "command": "mcpflight",
  "args": ["wrap", "--server-name", "filesystem", "--", "npx", "-y", "@modelcontextprotocol/server-filesystem"] } } }
```

```
mcpflight wrap [--server-name N] -- <server command>   # transparent stdio capture, per-session store
mcpflight stats [session]                              # p50/p95 latency, error rate, context tax
mcpflight tui [session]                                # live timeline across all registered sessions
mcpflight replay <session> --fail-on-error             # SAFE mock replay (upstream never runs)
mcpflight verify --live <session>                      # opt-in live re-fire, gated (Phase 3+)
mcpflight export <session> --format jsonl              # portable traces
```

The README hero metric is the **context tax** (D-016): estimated tokens of all tool
definitions in a session, measured from captured `tools/list` payloads, labeled with the
estimator (`o200k_base`).

Not v0: blocking/enforcement, gateway routing, hosted fleet mode, HTTP transport capture.

## 4. Differentiation - narrowed honestly (2026-12-14 study)

Two of the original six gaps are **already built by competitors** (mcpscope: fleet dashboard,
replay gates, schema diff; mcp-cassette: mock replay, contract snapshots incl. annotations,
poisoning lint) — and both sit at 1–4 stars. Features alone do not win. Our actual wedge:

1. **Rust single binary + terminal-native TUI** — competitors are browser UIs (Node/Go).
2. **OTel MCP-semconv-native export** (phase 4) — plugs into Sentry/Datadog/Grafana; nobody
   emits it yet.
3. **Token cost measured on the wire** from real sessions (not static config audits like
   tare-mcp / mcp-checkup, also 0–4★).
4. **Spec-2026-07-28 correct** in both eras (legacy + modern relayed byte-faithfully).
5. Local-first privacy: redacted by default, no telemetry, per-session store files.

One-sentence positioning: *"See what your agent's tools actually did - in your terminal,
with the token bill attached - without sending your prompts to a vendor."*

## 5. Phases

| Phase | Goal | Exit criteria | Est. |
|---|---|---|---|
| **P0 Foundation** | Name registration, repo, CI, frame parser, fake server | CI green; parser snapshot tests | 1-2 d |
| **P1 Capture core** | Per-server transparent relay, session registry, SQLite recorder (per-session files), pairing, redaction, JSONL export | Bytes pass unchanged under load; drop counter works; Windows process-tree kill test passes | 4-6 d |
| **P2 Stats + TUI** | `stats` (incl. context tax P2-6) and live multi-session `tui` | Golden stats tests; TUI snapshot tests; README demo GIF with the context-tax number | 4-5 d |
| **P3 Replay + verify** | Mock `replay` with `--fail-on-error` / `--max-latency-ms`; gated live `verify` (P3-4) | Replay tests in CI; mock replay never contacts upstream (asserted) | 3 d |
| **P4 OTel export** | Map frames to MCP semconv spans/metrics; OTLP export (feature flag) | Span snapshot matches semconv; collector round-trip documented | 2-3 d |
| **P5 Baselines + rules** | Manifest hash/drift (incl. annotations), 10 anomaly rules, evaluation protocol | Each rule has positive+negative fixtures; precision reported at realistic base rate | 1-2 wk |
| **P6 Launch** | Docs, cargo-dist release, v0.1.0, launch kit | crates.io + GitHub release; HN/Reddit posts; awesome-list PR | 3-5 d |

Total to public v0.1: **~8-12 weeks part-time** (revised 2026-12-14; the earlier 4-6 week
estimate ignored Windows process handling and TUI cost).

## 6. Success metrics (leading first)

- v0.1 shipped with demo GIF + one-command install
- 100 GitHub stars in month 1 (context: excellent competitors sit at 1-4 stars — this
  requires distribution work, not just features)
- 10 external issues, 3 external contributors by month 2
- ≥1k crate downloads/month after launch
- One OTel/observability integration request from a real user = product-market signal

Stars are noisy; adoption evidence (issues, PRs, integrations) is the real metric.

## 7. Top risks

| Risk | Mitigation |
|---|---|
| Name/brand collision | `mcpflight` sweep clean (D-013); register in P0-1 before public artifacts |
| Crowded lane of excellent 1-4★ tools (mcp-cassette, mcpscope) | Narrow wedge (§4); lead with the context-tax number + TUI demo, not a feature list |
| Official Inspector absorbs features | Compete on passive capture, analytics, replay, OTel - not interactive testing |
| APM vendors move down-stack | Local-first privacy, open formats, CI workflows |
| Spec churn | Relay raw frames (transport-agnostic); track spec in docs/decisions |
| Proxy handles secrets | Redacted default, no telemetry, loopback only, threat model in P6, CVE lesson (Inspector RCE) |
| **Live replay re-executes side effects** | Mock replay is the default and never contacts upstream (D-015); live verify is a separate gated command |
| Multi-process store contention | Per-session store files + registry (D-014); no shared writer in v0 |
| Token estimates wrong | Label estimator + basis (D-016); canonical methodology documented |
| Fake "done" claims | Evidence-based ledger (`docs/FIX_STATUS.yaml`); phase-gate verification in P0-P2, per-task from P3 |

## 8. How we work

Paper trail by design (`CONTRIBUTING.md`, `DECISIONS.md`, `docs/FIX_STATUS.yaml`,
`docs/engineering/CODING_TRAIL.md`). Every task: spec → implement → evidence → verify →
commit. Verification is per-task from Phase 3; P0-P2 verify at phase gates to keep the MVP
fast (see CODING_TRAIL §4). One logical change per commit.

## 9. Open decisions

- [ ] P0-1: actually register `mcpflight` (GitHub org, crates.io reservation on first publish, domain)
- [ ] Folder rename `E:\PROJECTS\mcp-lens` → `E:\PROJECTS\mcpflight` after P0-1
- [ ] HTTP transport capture in v0.x vs later (66% of registry servers have remote endpoints — reassess after P2)
- [ ] Shared single DB vs per-session files: revisit only if cross-session queries hurt (D-014)
