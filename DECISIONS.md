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
  diagrams).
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
- **Status**: SUPERSEDED (2026-12-16: the ledger was retired with the process docs; this log is the rationale record)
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

## D-018 - Replay CI gate semantics (P3-2)
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: `--fail-on-error` and `--max-latency-ms` need precise meanings before
  they can gate CI. Ambiguous points: what counts as an "error" response, and whether
  the latency budget covers the whole recording or only what this replay run served.
- **Decision**:
  1. An error is a served recorded response whose stored `is_error` flag is set
     (JSON-RPC error **or** tool result with `isError: true`), plus any mock-generated
     JSON-RPC error (unmatched request, or matched request with no recorded response).
  2. `--max-latency-ms N` trips when the maximum `latency_us` over recorded responses
     **served in this run** is strictly greater than `N * 1000` µs.
  3. Gates are evaluated after stdin EOF, combine with OR, and yield exit 1; usage
     errors stay exit 2; no flags keeps exit 0.
  4. Gate tests use `std::process::Command` with `CARGO_BIN_EXE_*` instead of
     `assert_cmd` (no new dependency, no network fetch).
- **Consequences**: The gate reflects the exchanges actually replayed; for a full
  replay it equals the session-wide max. Latency of unserved recorded frames is
  deliberately ignored. `docs/FIX_STATUS.yaml` P3-2 tracks the implementation.

## D-019 - Redaction matching: token boundaries, segment windows, structure-preserving keys
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: `src/redact.rs` had three defects: `sk-` matched inside ordinary words
  (`risk-assessment` -> `ri[REDACTED]`); values under credential-looking keys were
  replaced wholesale, so a tool parameter named `token` lost its entire JSON schema;
  and substring key matching flagged `max_tokens`/`tokenizer` while missing compound
  names whose sensitive word was not last (`password_hash`, `authorization_header`).
- **Options**:
  - Keep substring matching and wholesale replacement: maximal redaction, but it
    destroys the recorded payload's debuggability and still misses nothing? (it
    over-redacts rather than under-redacts).
  - Regex-based detection: more expressive, but adds heuristics/dependencies and
    still needs a key policy.
  - Boundary + charset gating for value shapes, any-window segment matching with
    camelCase normalization for keys, structure-preserving container redaction
    (chosen).
- **Decision**:
  1. Prefixed token shapes match only at a token boundary (preceding byte not ASCII
     alphanumeric, `_` or `-`); the ambiguous `sk-` family additionally requires a
     digit or uppercase letter in the body and the existing minimum length.
     PEM/Bearer/JWT keep their own rules.
  2. `normalize_key` splits camelCase (including acronym runs), lowercases and maps
     `-`/`.` to `_`. A key is sensitive when **any** 1- or 2-segment window is on the
     denylist (`token`, `secret`, `password`, `passwd`, `api_key`, `apikey`,
     `authorization`, `cookie`, `private_key`, `credential`, `credentials`,
     `access_token`, `refresh_token`, `client_secret`).
  3. Under a sensitive key, scalars become `[REDACTED]`; containers are traversed:
     nested sensitive keys keep applying, schema-structural strings (`type`,
     `description`, `title`, `format`, `pattern`, `required`, `$ref`, `$schema`)
     survive but are still run through `scrub_text`, and every other string leaf is
     masked.
- **Consequences**: Schemas stay inspectable, fixtures keep redacting, and
  compound/camelCase keys are covered. Accepted **over-redaction**:
  `cookie_consent` matches `cookie` - the safe direction. Remaining
  **under-redaction**: short `sk-` bodies without a digit/uppercase, and keys that
  spell a sensitive word without a segment boundary (`secrecy`). Preserved
  `description`/`title` text can still carry non-token-shaped secrets, and
  numbers/bools inside containers are preserved. Redaction remains a strong
  default, not a guarantee (README / threat model T1).

## D-020 - Invalid UTF-8 is recorded lossily, never dropped
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: The relay pump used `BufRead::read_line(&mut String)`. On a line
  containing invalid UTF-8 it returned `Err(InvalidData)` and ended the loop,
  silently truncating the rest of the stream and closing child stdin early - a
  capture shim must forward arbitrary bytes. Parsing also ran on the pump thread,
  delaying the next read (ARCHITECTURE §2.5: nothing slow on the forwarding path).
- **Options**:
  - Drop/stop on invalid UTF-8: never acceptable for a transparent relay.
  - Forward raw bytes only, skip recording invalid lines: loses evidence.
  - Forward raw bytes and record them lossily: chosen.
- **Decision**:
  1. `pump` reads and forwards raw bytes (`read_until(b'\n', &mut Vec<u8>)`,
     `write_all` + `flush`) and only then hands a copy to the bounded recorder
     channel; no parsing or UTF-8 validation happens on the pump thread.
  2. `RecItem` carries the raw line bytes plus `ts_us`/`direction`; parsing happens
     in the writer thread (`Recorder::process_one`).
  3. `Frame::parse_bytes` delegates valid UTF-8 to `Frame::parse`; invalid UTF-8
     yields `kind=invalid`, `raw` = the lossy UTF-8 rendering, and `payload_bytes`
     = the original byte length. Empty/whitespace-only lines are still skipped.
- **Consequences**: The relay is byte-faithful for arbitrary input and cannot
  stall the agent on parsing. Recorded `raw` for invalid lines is a lossy
  rendering (U+FFFD), so byte-exact reproduction of those lines is only possible
  from the forwarded stream, not the database; `payload_bytes` remains truthful.
  Redaction and manifest/metadata capture operate on the lossy text, which is
  acceptable because such lines are not valid JSON-RPC anyway.

## D-021 - Verify matching is redaction-aware
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: `verify --live` diffed the live response against the recorded one,
  but recordings are redacted at capture time (`[REDACTED]` placeholders) while
  the live server returns raw values. Every response that ever contained a
  secret was therefore reported as `differed` forever, making live verification
  useless on realistic servers.
- **Options**:
  - Compare raw bytes only: simple, but permanent false diffs for any redacted field.
  - Ignore secret-looking fields entirely: hides real behavior changes in those fields.
  - Re-redact the live response and compare (chosen): the same deterministic policy
    that produced the recording is applied to the live side.
- **Decision**: A response matches when
  `canonical_stripped(actual) == canonical_stripped(expected)`, or when
  `canonical_stripped(redact_line(actual, RedactPolicy::Redacted)) ==
  canonical_stripped(expected)`. `matched` counts both;
  `matched_after_redaction` tracks the fallback subset. Ids are matched
  numerically or as strings (`1` vs `"1"`). Shutdown after stdin EOF is bounded
  (5 s, then kill) instead of an unbounded `wait()`.
- **Consequences**: Responses carrying secrets now verify as matched instead of
  differed. The fallback can only bridge spans replaced by `[REDACTED]`, so any
  other field difference still fails. Residual false-positive: a server that
  legitimately returns the literal text `[REDACTED]` where the live value is a
  different secret would match. Under-redaction (a secret the redactor misses)
  still shows as a diff, which is the safe direction. Process-tree termination
  remains a separate item (F-08).

## D-022 - Replay matching is semantic, not textual
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: Mock replay matched requests by an exact string key of method + raw
  params. Real sessions failed to replay because `_meta` carries per-run progress
  tokens/trace ids, handshake `clientInfo` names the client process, and redacted
  recordings contain `"[REDACTED]"` where the live client sends a real secret.
- **Options**:
  - Keep exact string keys and document the misses.
  - Parse both sides and compare structurally with explicit normalizations (chosen).
  - Fuzzy/heuristic matching.
- **Decision**: Compare method + params structurally; strip `_meta` on both sides;
  ignore `clientInfo` for `initialize`/`server/discover`; treat a recorded
  `"[REDACTED]"` string as a wildcard for any incoming value (objects by key set,
  arrays by length). Keep strict recorded-order consumption, first unused match
  wins. Server notifications are anchored to the in-flight exchange (`pre` vs
  `mid`) and emitted before its response.
- **Consequences**: Replays survive volatile metadata and redaction; a redacted
  argument matches any live secret, so replay cannot distinguish two calls that
  differ only in a redacted field (strict order resolves repeats). Concurrent
  overlapping requests attribute notifications to the newest unanswered exchange
  - a documented limitation. Non-UTF-8 client input is skipped via
  `Frame::parse_bytes` instead of terminating the mock.

## D-023 - Session readers open SQLite read-only
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: ARCHITECTURE §2.4 says readers (stats/TUI/sessions) open the store
  read-only, but `Store::open_existing` opened read-write, so listing sessions
  could create WAL files and take write locks on a live capture.
- **Decision**: `open_existing` uses `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`.
  Read-only connections were verified to work for WAL sessions both after close
  and while a writer holds the `-shm`. The one code path that must write after
  reopening a store (recording `ended_at_us` at session end in `relay::wrap`)
  explicitly opens read-write via `Store::open`.
- **Consequences**: Aggregation commands cannot mutate recordings. Any future
  reader that needs to checkpoint or write must reopen read-write and say so.
  `tests/e2e_wrap.rs` asserts the session is marked `ended`, guarding the writer
  exception. OTLP pushes are also time-bounded (3 s connect, 10 s read/write) so a
  silent collector cannot hang the CLI.

## D-024 - Wrap shutdown is flag-driven; dropped records are persisted
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: `wrap` joined the client->server pump before waiting for the child,
  so a server that died while the client kept stdin open hung forever. Ctrl-C
  killed the process before the recorder's last batch was committed or the
  session marked ended, and the drop counter existed only on stderr.
- **Options**:
  - Keep joining pumps and rely on process exit (loses the last batch/session end).
  - Poll the child plus an `AtomicBool` shutdown flag set by `ctrlc`, with a
    `recv_timeout` writer that drains and finishes (chosen).
  - Move the relay to an async runtime (larger change, not needed).
- **Decision**: Install one `ctrlc` handler per process that stores an
  `Arc<AtomicBool>`. The main loop polls `child.try_wait()` every 50 ms, preserves
  the 5 s grace after client EOF, and kills the direct child on flag or timeout.
  Only the server->client pump is always joined; a stdin pump that has not
  reached EOF is detached and reaped at process exit. The writer observes the
  flag with `recv_timeout`, drains queued frames with `try_recv`, commits them,
  marks the session ended, and persists `sessions.dropped_records`. `wrap`
  returns 130 on interrupt, otherwise the child's code.
- **Consequences**: Ctrl-C flushes the last batch and closes the session; a
  crashed server no longer hangs `wrap`. Old session files migrate in place on
  writer open; read-only readers report 0 for the missing column (D-023
  preserved). Whole-process-tree termination remains F-08, and delivering a real
  console Ctrl-C is manual-only coverage - the flag-driven path it triggers is
  unit-tested directly.

## D-025 - Process-tree termination: Job Object on Windows, process group on Unix
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: `wrap` used `Child::kill`, which signals only the direct child.
  A wrapped MCP server that spawns helpers (node workers, shell wrappers, tool
  subprocesses) left them running after wrap exited. P1-1's Windows acceptance
  criterion explicitly required the whole tree to die.
- **Options**:
  - `taskkill /T /F` on Windows: external tool, races on pid reuse, no lifetime
    guarantee.
  - Adopt `tokio-process-tools`: pulls an async runtime and a large dependency
    for one call.
  - Hand-rolled `ProcessTree`: anonymous Job Object with
    `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on Windows, own process group +
    `SIGKILL(-pid)` on Unix (chosen).
- **Decision**: New `src/tree.rs` owns the tree for the wrap lifetime. Windows:
  set `KILL_ON_JOB_CLOSE` before spawn, `AssignProcessToJobObject` immediately
  after, `TerminateJobObject` on interrupt/timeout, and keep the job handle alive
  so closing it reaps leftovers. Unix: `CommandExt::process_group(0)` before
  spawn, then kill the group. Other platforms fall back to `Child::kill`.
  `verify.rs`'s `wait_or_kill` is intentionally unchanged.
- **Consequences**: Whole-tree kill on both supported OS families; two
  target-specific direct deps (`windows-sys`, `libc`) already in the graph.
  Assignment happens after `CreateProcess`, so a grandchild forked in that tiny
  window escapes the job (the same caveat `tokio-process-tools` documents). If
  job creation/assignment fails (e.g. an outer job with UI limits), termination
  degrades to the old direct-child kill. The Unix path differs: the group is
  killed only on `terminate` (drop does nothing), and descendants that
  `setsid` escape; on Windows, job membership is inherited automatically and
  `KILL_ON_JOB_CLOSE` reaps leftovers when the handle drops. Tests cover a real
  grandchild kill on Windows and Unix plus a simple-child terminate.

## D-026 - v0 TUI is a static timeline viewer
- **Status**: SUPERSEDED by D-030 (live tail implemented 2026-12-16)
- **Date**: 2026-12-15
- **Context**: P2-4 planned a merged timeline with a live tail and a detail pane.
  Live tail means re-reading stores while a capture process writes them; the
  detail pane needs a selection model. Neither is needed to answer the v0
  questions, and interactive behavior is manual-only coverage.
- **Decision**: v0's `tui` renders a merged static timeline from the sessions
  loaded at launch, with `/` filter and j/k/g/G scrolling. Live tail and the
  detail pane are deferred. Docs call it a timeline viewer, not "live".
- **Consequences**: Users see session data as of launch (a running session
  appears as of its last committed batch). Revisit when the store exposes a tail
  API. Recorded because the deferral previously lived only in the ledger and a
  code comment.

## D-027 - Context tax method v2: whole-manifest headline + anchored marginals
- **Status**: ACCEPTED
- **Date**: 2026-12-15
- **Context**: Per-tool summation double-counts shared tool-use framing, and
  tokenizer merges across boundaries make it directionally wrong; the v1 number
  also had no label tying it to a tokenizer or projection.
- **Options**:
  1. Sum isolated per-tool counts (simple, biased).
  2. Whole-manifest count as headline; per-tool values as anchored marginals
     `count([tool]) - count([])`.
  3. Whole-manifest count plus a proportional allocation of the total.
- **Decision**: (2). The headline is the token count of the entire canonical
  tools array as sent. Marginals are a diagnostic breakdown only: signed, may be
  negative, and never sum to the headline. Add `Tokenizer {O200k, Cl100k}`
  (default O200k) and `Projection {Anthropic, Raw}` (default Anthropic), label
  every number `encoding/projection/vN (estimate)`, and bump
  `CONTEXT_TAX_METHOD_VERSION` whenever the method changes. The recorder keeps
  the o200k default; selection is a stats/CLI concern.
- **Consequences**: Two context-tax numbers are only comparable when their
  labels match. Golden tests pin both headline and marginals (alpha 114, beta 97,
  fleet 211; marginal sums 117/98 differ by design). Existing readers that look
  for "o200k_base" keep working. `benches/context_tax.rs` records the tokenizer
  cost (50 tools: o200k ~3.0 ms, cl100k ~4.7 ms).

## D-031 - `init` edits JSON MCP configs in place, with backups
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: The council (A6) put first contact at the top of the funnel: today a
  user must hand-edit one JSON entry per server per client before seeing anything.
- **Options**:
  - Print ready-made snippets and let the user paste them (zero risk, little help).
  - Edit the configs in place after a backup, with a dry run (chosen).
  - A full interactive wizard (more code, same outcome for three known files).
- **Decision**: `mcpflight init` scans the known JSON configs (`~/.claude.json`,
  `%APPDATA%/Claude/claude_desktop_config.json`, `~/.cursor/mcp.json`) or explicit
  `--config` paths, wraps every stdio entry as
  `<abs shim> wrap --server-name <name> -- <original command + args>`, skips
  already-wrapped and remote (`url`) entries, writes `<file>.mcpflight-bak-<micros>`
  before any write, asks for confirmation unless `--yes`, and writes nothing under
  `--dry-run`. The shim is the absolute path of the running binary, because GUI
  hosts do not share the user's shell PATH.
- **Consequences**: Codex TOML and VS Code settings-style configs are out of v0
  scope (reported, not edited); remote servers are reported, not wrapped (D-010).  The rewrite re-serializes with sorted keys, so the backup is the only verbatim
  copy of the original - documented in the module. Canonical analysis JSON sorts
  keys explicitly (`canonical_json`), independent of serde_json's map order.

## D-032 - Retention deletes whole stores, never an active capture
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: Session stores accumulate forever (council A5: a capture tool that
  leaks disk gets uninstalled). Deleting rows inside a live SQLite file would fight
  the writer; deleting a file a writer holds open is unsafe on Unix.
- **Options**:
  - Row-level retention inside each store (vacuum, tombstones): fights the single
    writer and the per-session-file design (D-014).
  - Whole-file retention by age/size, skipping any store with an unfinished
    session (chosen).
  - No retention, document `rm` (leaves no accounting and no safety).
- **Decision**: `prune --older-than <dur>` and/or `--max-size <size>` delete whole
  session files, oldest first, plus their `-wal`/`-shm` siblings. A store is only
  a candidate when every session in it has ended; unreadable stores are treated
  as active (never deleted). Sizes are 1024-based; durations accept `s|m|h|d`.
  `--dry-run` prints the plan. `sessions` prints the total size.
- **Consequences**: Reclamation is coarse (per session file) but safe under WAL
  concurrent access and platform-independent. A crashed capture that never wrote
  `ended_at` stays forever until the user deletes it manually - deliberate: the
  tool never guesses that a store is abandoned.

## D-033 - Manifest hashes are keyed over the unredacted form; context tax is a lower bound
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: Redaction happens before disk, so every stored analysis artifact
  is post-redaction (council finding, confirmed by construction). A `tools/list`
  change confined to a redacted field was invisible to manifest drift, and the
  context tax silently measured redacted text - usually fewer tokens than the
  server actually sent.
- **Options**:
  - Store a plain sha256 of the unredacted manifest: exact, but a
    dictionary-attackable hash of secrets on disk.
  - HMAC-SHA256 with a per-install key (chosen).
  - Keep hashing the redacted form (status quo: blind to redacted-field drift).
- **Decision**: `~/.mcpflight/key` holds 32 random bytes as hex, created on
  first `wrap` (getrandom). The manifest hash is HMAC-SHA256 over the canonical
  *unredacted* tools array; the stored canonical form and token estimate remain
  redacted. `stats` labels context tax a lower bound. A malformed key file is an
  error, never a silent rotation.
- **Consequences**: Drift detection is per-install - the same server captured on
  two machines yields different hashes (they can't be compared anyway without
  sharing raw secrets). Key-file protection rests on the OS user account
  (Windows has no chmod). Losing the key resets drift history but loses no
  recordings. Replay's deterministic placeholders remain P3-5.

## D-034 - On-disk schema is versioned (`PRAGMA user_version`)
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: v0.1.0 shipped a persistent SQLite format to crates.io users.
  Persistent formats are ABIs: without a version marker, a future schema
  change cannot tell "old file, migrate it" from "new file, this binary
  cannot read it" - and silent misreads are worse than refusals (council
  cross-examination, 2026-12-16).
- **Options**:
  - Keep evolving the schema implicitly (CREATE IF NOT EXISTS + additive
    ALTERs only): works until a change is not additive.
  - `PRAGMA user_version` marker with stepwise migration (chosen).
  - A version table: equivalent power, more moving parts for one integer.
- **Decision**: `SCHEMA_VERSION = 1` now. 1 is the v0.1.0 layout; files
  written before markers existed carry `user_version = 0` and read as v1.
  The writer stamps the current version on open after additive migrations;
  both open paths refuse a newer marker with a clear "upgrade mcpflight"
  message. SQLite itself stays (D-007): the engine was never the problem -
  the missing version discipline was.
- **Consequences**: Every future schema bump ships a migration step plus a
  golden fixture of the previous version's DDL (the V01 fixture is the
  template). Downgrading mcpflight across a schema bump loses access to
  newer stores until upgraded again - deliberate, and said out loud.

## D-035 - HTTP capture is a loopback reverse proxy (`wrap --url`); rustls for upstream TLS
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: v0 captured stdio only (D-010), while the majority of registry
  servers are remote Streamable HTTP endpoints (PLAN section 9). The flagship
  v0.2 item (P1-9) must capture HTTP traffic into the same Recorder/store
  path without disturbing the stdio relay.
- **Options**:
  - Hand-rolled HTTP/1.1 + rustls client (chosen).
  - `reqwest`/`hyper` stack: capable, but a large async surface for a
    synchronous tool whose other half is threads (D-017).
  - No TLS (http upstreams only): useless against real registry servers.
- **Decision**: `mcpflight wrap --server-name N --url <upstream> [--listen
  127.0.0.1:8765]` listens on loopback and forwards each client request to
  the upstream URL (exact path), recording request/response frames into the
  session store through the existing Recorder. Framing: Content-Length and
  chunked bodies are decoded; responses are buffered whole (32 MiB cap) and
  re-framed with Content-Length; SSE bodies are parsed for `data:` frames
  but delivered buffered - true streaming tee is future work. Headers are
  forwarded (Authorization included) but never persisted. Upstream TLS uses
  rustls with webpki roots, ALPN http/1.1. The session's command field stores
  the upstream URL with userinfo and query stripped.
- **Consequences**: One listener thread per connection plus the existing
  writer; shutdown mirrors stdio (Ctrl-C flag, drain, finish). Buffered SSE
  adds latency for long streams - acceptable for the stateless core where
  responses are short. `ring` joins the build (needs a C compiler, as does
  bundled SQLite already).





## D-028 - cargo-deny CI is current-config and allow-lists transitive licenses
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: The first public CI run failed the cargo-deny job in under a
  second. Two independent causes: (1) the workflow put the checks in the
  action's `command` input instead of `command-arguments`, and (2) `deny.toml`
  used `[advisories] vulnerability/unmaintained/unsound = "warn"` fields and
  values that current cargo-deny (0.18.4+) removed or changed. The license
  allow-list also only covered MIT/Apache-2.0, while five transitive crates are
  under other OSI-approved permissive licenses.
- **Options**:
  1. Drop the license/advisory gate to make CI green.
  2. Keep the gate on current config and allow the specific permissive
     licenses globally.
  3. Keep the gate and use per-crate `[[licenses.exceptions]]` for each of the
     four crates.
- **Decision**: (2) for the shared permissive licenses, because all five are
  OSI-approved and none impose copyleft obligations: `Unicode-3.0`
  (unicode-ident), `Apache-2.0 WITH LLVM-exception` (ar_archive_writer),
  `Unicode-DFS-2016` (wezterm-bidi), `WTFPL` (terminfo), `Zlib` (foldhash).
  Use current advisory config (`yanked`, `unmaintained = "workspace"`,
  `unsound = "workspace"`); all vulnerability advisories remain hard errors.
  Fix the action inputs to `command: check` + `command-arguments: licenses
  advisories bans`. Set `licenses.unused-allowed-license = "allow"` because the
  graph is platform-dependent: the Windows-only and Unix-only allowances are
  never all present in one run (CI runs cargo-deny on Linux).
- **Consequences**: CI now actually runs the license/advisory/bans checks. A new
  dependency with any other license fails until it is reviewed and added here.
  Keep this list minimal; do not widen it to blanket categories. Local
  verification: `cargo deny check licenses advisories bans` ->
  "advisories ok, bans ok, licenses ok" (exit 0, cargo-deny 0.22.3).

## D-029 - CI must be diagnosable without job-log access
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: The first public run failed two jobs and the failure detail was
  unreadable: job logs need repository admin rights, so only the one-line
  annotation ("Process completed with exit code 1") was available. A red check
  nobody can explain is worse than no check. The Windows job ran under the
  default PowerShell wrapper, and the reported status was **1**, which is not a
  cargo test-failure code (cargo returns 101), so the step did not simply report
  a failing test. `actions/checkout@v4` also produced Node-20 deprecation
  annotations on every job.
- **Options**:
  1. Ask for a repository-scoped token to download logs each time.
  2. Have CI publish its own failure evidence: annotations (public check-run
     API) plus a job summary, and take cargo's exit code out of the shell's
     hands by using `bash` with `pipefail` on all three runners.
  3. Leave the workflow as is and debug by inspection only.
- **Decision**: (2). The test step is `bash` on every OS (Git Bash on Windows)
  with `set -o pipefail` and `tee` into `$RUNNER_TEMP/test-log.txt`; a
  `if: failure()` step greps panics, failing test names, and compiler errors
  into `::error::` annotations (deduped, truncated) and appends the tail to
  `$GITHUB_STEP_SUMMARY`. Enable `RUST_BACKTRACE=1`, add `--locked` to clippy and
  test, add `Swatinem/rust-cache@v2` to the compiling jobs, and move to
  `actions/checkout@v5` (Node 24).
- **Consequences**: A failing test now names itself in the public annotation
  feed; no token is needed to triage. Annotations are capped (10 errors per
  step), so the report step deliberately shows only the decisive lines.
  `--locked` means a stale `Cargo.lock` fails CI instead of silently updating.
  Result: run 49733251329 on 31b895b is green on all six jobs (Format 9 s,
  Clippy 47 s, Test ubuntu 72 s / macos 117 s / windows 126 s, cargo-deny 25 s).
  The Windows command now exits with cargo's own code, and the 99 s test step
  shows the suite really ran. The original exit-1 cause was not reproducible
  once the step stopped going through the PowerShell wrapper; it is recorded as
  an instrumented unknown rather than a diagnosed bug - if it recurs, the
  annotation will name the test instead of just the number.

## D-030 - TUI gains a live tail, detail pane and filters (supersedes D-026)
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: D-026 deferred the live tail and detail pane because live tail meant
  re-reading stores while a capture writes them, and interactive behavior was
  manual-only coverage. The council review (`docs/plans/COUNCIL_PLAN.md` A2) made
  the live loop the one headline feature for v0.1: a terminal-native viewer that
  does not follow a running session is not the claimed differentiator.
- **Options**:
  - Keep the static viewer and demote it in the README (council's fallback).
  - Poll each open store for rows past a per-session rowid cursor (chosen).
  - File watching via a `notify` crate: extra dependency, and WAL commits are not
    reliably visible as file events across platforms.
- **Decision**: `tui` keeps one read-only store handle per session (D-023) and
  polls every 250 ms with `Store::load_frames_after(session_id, last_rowid)`
  (row ids are monotonic within a per-session file, D-014). A session that has
  ended is drained once more and then stops polling. The view gains a selection
  independent of scrolling (follow mode until the user moves, `G` re-follows),
  an Enter detail pane showing the pretty-printed frame plus its paired
  request/response (paired by `request_id` within one store), `e`/`t` toggle
  filters, a `?` help overlay, and `y` to copy the selected frame via OSC 52.
- **Consequences**: New frames appear within a quarter second while an agent
  works. Polling is bounded by open session count and only reads committed rows;
  a half-written store can only delay frames, never break the view (errors are
  skipped). Clipboard copy needs a terminal that understands OSC 52 (most do,
  including over SSH); there is no fallback. The interactive loop itself remains
  manual-only coverage - the pure formatting/filter/pairing logic is unit-tested.
## D-036 - `init` grows VS Code and Codex shapes (extends D-031)
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: D-031 scoped `init` to `mcpServers` JSON. Setup pain data
  (2026-12-16 research) ranks host config sprawl first: hosts use
  `mcpServers`, `servers` (VS Code), and TOML `[mcp_servers]` (Codex).
- **Decision**: `init` also edits VS Code `servers` JSON (same machinery,
  key detected) and Codex TOML via `toml_edit`, which round-trips formatting
  and comments. Detection gains the VS Code user `mcp.json` and
  `~/.codex/config.toml`. The backup/confirm/dry-run contract is unchanged.
- **Consequences**: JSON rewrites still re-serialize (backup is the verbatim
  original); TOML does not. Non-string Codex args are left alone rather than
  guessed at.

## D-037 - Replay determinism v2: keyed placeholders, re-redact-before-match, declared volatiles, miss diagnostics
- **Status**: ACCEPTED
- **Date**: 2026-12-16
- **Context**: Replay matched a recorded `"[REDACTED]"` as a wildcard for ANY
  incoming value (D-022), so two calls that differed only in a secret were
  indistinguishable and strict order was the only disambiguator. Volatile
  fields beyond `_meta` forced manual editing, and a miss said only "no
  recorded response".
- **Options**:
  - Keep the wildcard (simple, blind).
  - Store raw secrets to compare exactly (never - that is the thing redaction
    exists to prevent).
  - Keyed, value-derived placeholders plus re-redaction before matching
    (chosen).
- **Decision**: When a per-install key exists (D-033), redaction emits
  `[REDACTED:<8 hex HMAC-SHA256>]`; replay re-redacts the incoming request
  under the same key before matching, so a same-secret call matches and a
  different-secret call does not (no key installed -> legacy wildcard, so old
  recordings keep replaying). `replay --ignore-pointer /a/b` strips declared
  volatile pointers on both sides after the built-in `_meta`/`clientInfo`
  normalization. A miss reports the nearest unused same-method exchange and
  the first differing JSON pointer.
- **Consequences**: Placeholders are stable per secret and key but only
  comparable within one install (the key). Manifest dedup now keys on the
  placeholder too: a server returning a fresh secret on every `tools/list`
  records a new manifest row each time - visible drift, which is the point.
  Low-entropy secrets stay protected because the digest is keyed (no offline
  dictionary without the key). Pointer stripping happens after normalization.

