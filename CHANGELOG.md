# Changelog

All notable changes to this project are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Protocol-currency analysis for both MCP eras: `MethodClass` (data-driven
  method semantics, extensions stay `Other`), per-capture era detection
  (`legacy` / `modern` / `mixed`, shown in `stats`), MRTR retries counted as
  one logical call, `subscriptions/listen` streams excluded from latency
  percentiles, task-extension chains aggregated by `taskId`, and unknown
  `resultType` values flagged (missing means `complete`, per spec).
- Identity metadata is harvested by field presence from `_meta` on any
  request/result - the stateless 2026-07-28 era has no handshake.
- `stats --window`, `--advise`, `--diff`: context-tax share of a window,
  component breakdown plus virtual, re-tokenized savings estimates
  (metadata strip, nullable-union flattening, shared-fragment dedup,
  description trim, progressive discovery), and a manifest diff against
  another session.
- OTLP export follows the OTel MCP semconv more closely: transport attributes
  from the real transport, initiator-kind `mcp.client` spans, status omitted
  on success, `rpc.status_code` + error message on JSON-RPC errors,
  `traceparent` from `_meta` as the span parent, `gen_ai.prompt.name`, and the
  `mcp.client.operation.duration` / `mcp.client.session.duration` histograms
  (posted to `/v1/metrics` by `export --format otlp`).
- `audit` findings carry OWASP MCP Top 10 tags where the mapping is clear;
  manifest drift now names what changed per tool; new rules for empty
  successful results, homoglyph mixed-script text, duplicate tool names,
  cross-server shadowing, and Unicode tag characters.
- GitHub Action (`action.yml`), `Dockerfile`, Homebrew formula
  (`packaging/homebrew`), and a launch-post draft.
- The Action now downloads the prebuilt release binary (checksum-verified)
  instead of `cargo install`; `scripts/install.sh` is a checksum-verified
  release installer; `packaging/npm` is a thin npm wrapper around the same
  release artifacts.
- SSE responses in the HTTP capture proxy are streamed to the client
  verbatim while complete `data:` events are recorded as they arrive - a
  long-lived `subscriptions/listen` stream no longer buffers until close.
- Property tests (proptest) for the frame parser (never panics on hostile
  bytes; request classification) and for redaction (idempotent, JSON stays
  valid, known secret shapes never survive); `cargo-fuzz` targets for the
  same parsers live under `fuzz/` (nightly-only - the proptest suite runs on
  every CI build).

### Security

- HTTP capture proxy: Host allowlist and Origin validation (DNS-rebinding
  defense, T9), single-resolution loopback bind (no TOCTOU), and a cap of 32
  concurrent connections.
- stdio relay: recorded frames are capped at 16 MiB (`[TRUNCATED]` marker);
  forwarding stays unbounded and byte-faithful.
- `query` is read-only by construction: read-only open + `query_only` +
  deny-by-default authorizer, so `ATTACH`, `VACUUM INTO` and
  `PRAGMA query_only = 0` are refused (T10).
- The manifest key and sessions directory are owner-only (0600/0700 on
  Unix); older wider key files are tightened on load.

## [0.2.0] - 2026-12-16

### Added

- `init` grows up: VS Code `servers` JSON and Codex TOML
  (`[mcp_servers.*]`, formatting-preserving via toml_edit) join the
  `mcpServers` shapes (P1-10, D-036).
- Per-tool stats (P2-8): `stats` text and JSON now break down calls, paired
  errors, p50/p95/p99 latency and payload bytes per tool, plus a context-tax
  growth line across manifest snapshots.
- HTTP capture (`wrap --url`): loopback reverse proxy for Streamable HTTP MCP
  servers (http + https via rustls), recording into the same per-session store
  as stdio capture - stats, TUI, replay, and context tax all work over HTTP
  traffic (P1-9, D-035).
- `mcpflight completions <shell>` and `mcpflight man`: shell completion scripts
  and a man page from the clap definition; release archives now stage both
  (P0-10).
- No-call drift mode for `verify`: `mcpflight verify <session> -- <server>` spawns
  the server, asks only for `tools/list`, and exits non-zero when the live
  manifest differs from the recording - stale-recording detection with zero
  side effects, safe for CI (P3-8). `--live` keeps the gated re-fire behavior.
- `mcpflight query <session> --sql "..."`: read-only SQL escape hatch over a
  session store (store opened read-only, writes refused by SQLite itself;
  `--limit`, `--table`) (P2-11).

### Fixed

- Replay determinism v2 (P3-5): redacted secrets now use keyed,
  value-derived placeholders and replay re-redacts the incoming request
  before matching, so same-secret calls match and different-secret calls do
  not; `--ignore-pointer` declares volatile fields; misses name the first
  differing JSON pointer (D-037).

## [0.1.1] - 2026-12-16

### Added

- Store schema versioning (`PRAGMA user_version`): every session file now
  records its schema version, older files are stamped on writer open, and a
  file from a newer schema is refused with a clear message instead of being
  misread (D-034).

### Fixed

- Recorder: a failed batch now rolls back its in-memory state (seq, pairing
  maps, manifest hash) together with the SQL transaction, and its frames are
  counted in the persisted dropped counter instead of vanishing after a log
  line (F-16).
- `wrap` no longer hangs when the server exits but a grandchild keeps its
  stdout pipe open: the process tree is always reaped before the stdout pump
  is joined (F-17).
- Live verify: spawns under a process tree, tolerates non-UTF-8 server output
  without disconnecting, and a dead server is an error verdict - never a
  clean "checked=0" pass (F-18).
- OTLP export enforces the documented loopback-only policy; remote or
  hostname endpoints are refused with guidance to the JSON export (F-19).

## [0.1.0] - 2026-12-16

### Added

- Manifest hashes are now HMACs under a per-install key over the *unredacted*
  canonical form: a `tools/list` change confined to a redacted field still trips
  drift detection, while the stored hash stays unattackable. Context tax is
  labeled a post-redaction lower bound (D-033).
- `mcpflight prune --older-than <dur> --max-size <size> [--dry-run]` and a
  total-size line in `sessions`: store retention that never deletes a session
  whose capture is still running (D-032).
- `mcpflight init`: wraps this host's stdio MCP servers in place (Claude Code,
  Claude Desktop, Cursor JSON configs), with a timestamped backup before every
  write and a `--dry-run` mode (D-031).
- `tui` is now live: follow-tail while a capture runs, an Enter detail pane with
  the paired request/response, `e`/`t` filters, `?` help, `y` OSC 52 copy (D-030).
- `dev-fixture` feature: the `fake-server` test fixture binary and its e2e tests
  are only built when the feature is enabled, so installed releases ship exactly
  one binary.
- **Phase 0 foundation**: Cargo scaffold (edition 2024, MSRV 1.89, MIT OR Apache-2.0),
  CI (fmt, clippy `-D warnings`, tests on Linux/macOS/Windows, cargo-deny).
- Newline-delimited JSON-RPC frame parser (`src/frame/`) with pairing-ready metadata:
  kind, method, rpc id, resultType (MRTR), error code, tool `isError`, tool name.
- `fake-server` MCP test fixture binary (initialize/discover, tools/list, tools/call echo, ping).
- CLI with the full v0 command surface (`wrap`, `stats`, `tui`, `replay`, `verify`,
  `export`, `sessions`, `audit`, `doctor`).
- **P1 capture**: per-server `wrap` shim (byte-faithful relay, bounded recorder channel with
  drop counting, per-session SQLite stores, request/response pairing + latency, handshake
  metadata, `tools/list` manifest snapshots, secret redaction by default, JSONL export).
- **P2 stats/TUI**: per-session and fleet statistics, context-tax report
  (`o200k_base` estimates from captured tool definitions), terminal timeline.
- **P3 replay/verify**: strict mock replay (recording serves as the server; upstream never
  contacted), replay CI gates (`--fail-on-error`, `--max-latency-ms <N>`), and gated live
  verify (annotation-filtered, `--live` required).
- **P4 OTel**: MCP semantic-convention span mapping, JSON export, OTLP/HTTP push.
- **P5 audit**: manifest-drift, suspicious-description, mismatch, read-then-send, loop,
  bounds, unknown-tool, sequence-violation, semantic-inconsistency, post-success-failure,
  oversized-payload and error-storm tripwires (`mcpflight audit`),
  plus the detector evaluation protocol (`docs/explanation/detector-eval.md`).
- **P6 prep**: tag-driven release workflow (Linux/Windows/macOS binaries), getting-started
  guide, threat model, launch checklist. Published on crates.io and GitHub Releases.
- Research-backed design set: market/industry/engineering/papers/paper-trail studies,
  architecture (HLD+LLD), design language, human + agent plans, decision log (D-001..D-026).

### Fixed

- 2026-12-15 hardening (ledger F-01..F-11): redaction no longer destroys ordinary words or
  schema structure; the relay forwards non-UTF-8 bytes verbatim and parses off the forward
  path; manifest snapshots dedupe on one canonical form; replay matches semantically
  (`_meta`, handshake `clientInfo`, redacted-argument wildcards) and anchors notifications
  correctly; verify compares redaction-aware and bounds upstream shutdown; Ctrl-C drains and
  commits the recorder; process trees are terminated as a tree (Job Object / process group);
  readers open stores read-only; OTLP pushes are time-bounded.

### Notes

- Design fixes from `docs/research/06-fix-study.md`: per-server shim topology, per-session
  store files, mock-by-default replay (live verify gated), context-tax token methodology.
