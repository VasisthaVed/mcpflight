# DECISIONS.md - decision log

ADR-lite. One entry per decision. Never delete entries - supersede them.

Status: `PROPOSED | ACCEPTED | SUPERSEDED`

---

## D-001 - Working name: `mcp-lens`
- **Status**: SUPERSEDED by D-005 (name taken)
- **Date**: 2026-12-14
- **Context**: Need a name for an MCP observability tool (capture, inspect, replay).
- **Options**: `mcp-lens`, `mcpcap`, `mcp-scope`, `mcp-wireshark`
- **Decision**: `mcp-lens` as working name. Final name to be checked for availability
  (crates.io, npm, GitHub org, domain) before first release.
- **Consequences**: Folder name `E:\PROJECTS\mcp-lens`. Rename later if taken.

## D-002 - Language: Rust
- **Status**: ACCEPTED (user preference)
- **Date**: 2026-12-14
- **Context**: MVP is a local stdio/HTTP proxy + SQLite recorder + TUI.
- **Options**:
  - Rust: fast, single static binary, strong crates (rmcp, ratatui, clap, tokio), high
    GitHub appeal. Cost: slower iteration, longer compile times, steeper learning curve.
  - Python: fastest iteration, user's existing stack. Cost: distribution requires
    Python env, slower startup, less appealing as a standalone binary tool.
- **Decision**: Rust.
- **Consequences**: Budget extra time on plumbing. Mitigate with the official `rmcp`
  SDK, `ratatui` for TUI, `rusqlite` for storage, `tokio` for async. Keep the MVP thin.

## D-003 - Scope v0: observability only, not gateway/security
- **Status**: ACCEPTED
- **Context**: Adjacent lanes are crowded (gateways: Kong/Portkey/IBM; scanners:
  SkillSpector 29k, Snyk agent-scan; compression: headroom 82k).
- **Decision**: v0 = capture + record + stats + TUI + replay. No blocking, no routing,
  no scanning yet.
- **Consequences**: Security rules and gateway features are phase 2+, built on the
  recorded data model.

## D-005 - Rename required before any public artifact
- **Status**: ACCEPTED (name chosen in D-013; registration is task P0-1)
- **Date**: 2026-12-14
- **Context**: `mcp-lens` is already used by an npm package in the same category
  ("Observability and instrumentation layer for MCP", 34 downloads/month) and by
  6+ GitHub projects (research: `docs/research/01-market-landscape.md`). Other
  checked names are also taken.
- **Availability checked 14 Dec 2026** (GitHub/npm/crates.io APIs):
  - TAKEN: `mcp-lens` (npm + GH), `mcpcap` (GH org + PyPI), `mcp-scope` (GH competitor),
    `mcpscope` (crates + npm), `mcp-tap` (npm), `mcp-trace` (npm), `mcpwire` (npm),
    `mcpflow` (npm), `toolwire` (npm)
  - PARTIAL: `mcptap` (npm+crates free; 9 GH repos, top 16★), `agentwire`
    (npm+crates free; 44 GH repos, top 6★)
  - PROMISING (batch 2): `mcpflight` (npm+crates free; 5 GH repos, top 0★),
    `mcpdump` and `mcptape` (npm+crates free; GitHub check pending rate limit)
- **Decision**: `mcp-lens` stays an internal codename only. Final name chosen during
  planning after a full availability sweep (crates.io + npm + PyPI + GitHub + domain).
- **Consequences**: Folder stays `E:\PROJECTS\mcp-lens` until rename. No public repo,
  crate, or npm package under the codename.

## D-004 - Documentation system
- **Status**: ACCEPTED
- **Decision**: `CONTRIBUTING.md` (rules), `DECISIONS.md` (this log), `docs/research/`
  (topic research), `docs/references/` (sources), `docs/design/` (design language +
  diagrams), `docs/plans/` (`PLAN.md`),
  `docs/FIX_STATUS.yaml` (machine-readable status ledger).
- **Consequences**: All contributors must keep these files current (see `CONTRIBUTING.md`).

## D-006 - Capture path: byte-faithful relay, not typed proxy
- **Status**: ACCEPTED
- **Context**: Typed `ServerHandler` forwarding loses unknown methods, exact payloads,
  and needs per-method modeling; an observability tool must record what actually happened.
- **Decision**: Relay raw frames for capture; use `rmcp` for replay and future HTTP work.
- **Source**: `docs/research/03-engineering-practices.md` (relay vs semantic proxy table).
- **Consequences**: Full transparency and low spec-churn exposure; typed queries happen at replay time.

## D-007 - Storage: rusqlite (bundled SQLite) over sqlx
- **Status**: ACCEPTED
- **Context**: Single-writer local tool; sqlx raises MSRV to 1.94.
- **Decision**: `rusqlite` 0.44 with `bundled`, one writer task, batched transactions, WAL.
- **Consequences**: MSRV 1.89; no async DB layer complexity; cross-compiling bundled SQLite
  with cargo-dist/musl needs verification (UNVERIFIED).

## D-008 - License: dual MIT OR Apache-2.0
- **Status**: ACCEPTED
- **Context**: Rust ecosystem default; comparable MCP tools split MIT/Apache-2.0.
- **Decision**: Dual license.
- **Consequences**: Maximum reuse; both license files in repo.

## D-009 - Event model aligned to OTel MCP semantic conventions
- **Status**: ACCEPTED
- **Context**: Semconv exists (Development status); Vercel/Sentry/Datadog consume standard spans.
- **Decision**: Internal frame model maps 1:1 to `mcp.method.name`, `gen_ai.tool.name`,
  `error.type`, `jsonrpc.request.id`, `network.transport`; OTLP export in phase 4.
- **Consequences**: Interoperability without competing with APM backends.

## D-010 - v0 scope: stdio only
- **Status**: ACCEPTED
- **Context**: 99% of packaged local servers use stdio; HTTP servers are remote and
  usually authenticated - a bigger surface to get right.
- **Decision**: v0 captures stdio; Streamable HTTP capture is a later phase.
- **Consequences**: Fast MVP; HTTP users wait.

## D-011 - Target spec 2026-07-28 with legacy 2025-11-25 compatibility
- **Status**: ACCEPTED
- **Context**: The 2026-07-28 spec is stateless-core; legacy clients still deployed.
- **Decision**: Relay both eras untouched; parsing is permissive (unknown fields preserved).
- **Consequences**: Works with old and new peers; no assumption of `initialize` handshake.

## D-012 - Status ledger lives at docs/FIX_STATUS.yaml
- **Status**: ACCEPTED
- **Context**: Research recommends a single status source; user convention (from their
  other projects) is a FIX_STATUS ledger.
- **Decision**: Keep it in `docs/` to keep the repo root clean; CONTRIBUTING.md points to it.
- **Consequences**: Slight deviation from "root STATUS.yaml" best practice, documented here.

## D-013 - Public name: `mcpflight`
- **Status**: ACCEPTED (registration pending, task P0-1)
- **Date**: 2026-12-14
- **Context**: D-005 required a rename. Full availability sweep (14 Dec 2026): domains
  mcpflight.com/.dev/.io/.ai/.app/.org all AVAILABLE (RDAP 404); GitHub user + org
  AVAILABLE; npm/crates.io/PyPI AVAILABLE. Only 5 small GitHub repos use the name (top 0 stars).
- **Decision**: `mcpflight` is the public name. Binary, crate, org, env prefix (`MCPFLIGHT_*`),
  config paths (`~/.mcpflight/`) follow the name. Folder `E:\PROJECTS\mcp-lens` keeps the
  codename until P0-1 completes the registration and the rename.
- **Consequences**: Docs generated from 2026-12-14 use `mcpflight` for user-facing surfaces;
  `mcp-lens` remains only as historical codename in research/decision history.

## D-014 - Topology: per-server shim + per-session store files
- **Status**: ACCEPTED
- **Date**: 2026-12-14
- **Context**: Wrapping the agent process cannot see agent↔server pipes. Working proxies
  (mcp-scope, mcp-cassette, mcpscope) all shim per server command in the host config.
  Multiple shim processes writing one SQLite file contend for its single writer slot.
- **Decision**: `mcpflight wrap [--server-name N] -- <server command>` is installed per
  server in the client config. Each wrap writes its own session store
  (`~/.mcpflight/sessions/<id>.db`) and registers in `~/.mcpflight/sessions/` (registry).
  `stats`/`tui` aggregate across registered sessions = the fleet view.
- **Alternatives rejected**: one shared DB for all writers (viable with WAL + busy_timeout
  + BEGIN IMMEDIATE per mcpscope, but contention is structural; revisit if cross-session
  queries become painful).
- **Source**: `docs/research/06-fix-study.md` Q1/Q2.

## D-015 - Replay: mock by default, live verify gated
- **Status**: ACCEPTED
- **Date**: 2026-12-14
- **Context**: Re-firing recorded `tools/call` at a live upstream re-executes side effects
  (sends, deletes, charges). Ecosystem pattern (mcp-cassette, mcporter, L2M): strict mock
  replay is the default; live re-fire is a separate opt-in command (`verify`).
- **Decision**: `mcpflight replay <session>` serves recorded `tools/list` + responses as a
  mock MCP server; unknown calls = JSON-RPC error; upstream never contacted.
  Live verification is a separate later command (`verify --live`), which by default skips
  tools without `readOnlyHint: true` and requires an explicit user flag — annotations are
  untrusted hints (MCP blog, 2026-03-16), never authorization.
- **Consequences**: CI gates (`--fail-on-error`, latency) run on mock replay in P3;
  live verify with manifest/annotation filtering lands in P3-4.

## D-016 - Token cost methodology (context tax)
- **Status**: ACCEPTED
- **Date**: 2026-12-14
- **Context**: Standalone token-cost tools (tare-mcp, mcp-checkup, mcp-context-cost; all
  0–4 stars) converge on: canonical compact JSON of `{name, description, input_schema}`
  per tool, `o200k_base` counting, always labeled as estimates.
- **Decision**: Capture `tools/list` (and discover) payloads during real sessions — zero
  extra spawning. Store per-server/per-tool estimates (tiktoken-rs `o200k_base`) plus the
  manifest hash. The headline metric is the session's context tax: total estimated tokens
  of all tool definitions seen, shown before any call counts.
- **Consequences**: Numbers are a documented index, not a billing-exact claim (see
  `docs/research/06-fix-study.md` Q5).

## D-017 - Implementation deviations recorded at first build (2026-12-14)
- **Status**: ACCEPTED
- **Context**: Building P1-P5 surfaced three places where the pragmatic implementation
  differs from the research sketch. Recorded here rather than silently diverging.
- **Decisions**:
  1. **Replay/verify use raw frames, not the `rmcp` client.** Mock replay serves recorded
     frames as a server (no SDK needed); live verify re-fires raw recorded lines upstream.
     This is *more* faithful to D-006 (byte-faithful) than a typed client. `rmcp` remains
     available for a future Streamable HTTP phase.
  2. **Relay uses std threads, not tokio.** Two pump threads + one writer thread satisfy
     every ARCHITECTURE §2 invariant (forward-first, bounded channel, batched writer)
     with less machinery. Tokio can return with the HTTP transport.
  3. **Windows GNU local builds need an external MinGW gcc** for bundled SQLite:
     rustup's `windows-gnu` sysroot gcc has no `cc1` backend, and a Cygwin `gcc.exe` on
     PATH produces a poisoned sqlite3.o (cygwin syscall references). Local fix:
     `CC_x86_64_pc_windows_gnu=<mingw gcc>` + `CFLAGS=-D_WIN32_WINNT=0x0601`
     (documented in CONTRIBUTING.md / getting-started). CI (MSVC + Linux/macOS) is unaffected.
     MSRV note: local toolchain here is 1.100.1; declared MSRV stays 1.89.
- **Consequences**: D-002's "rmcp for replay" mitigation is superseded by (1); the
  byte-faithful principle it was protecting is strengthened, not weakened.
