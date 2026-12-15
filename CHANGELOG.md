# Changelog

All notable changes to this project are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Phase 0 foundation**: Cargo scaffold (edition 2024, MSRV 1.89, MIT OR Apache-2.0),
  CI (fmt, clippy `-D warnings`, tests on Linux/macOS/Windows, cargo-deny).
- Newline-delimited JSON-RPC frame parser (`src/frame/`) with pairing-ready metadata:
  kind, method, rpc id, resultType (MRTR), error code, tool `isError`, tool name.
- `fake-server` MCP test fixture binary (initialize/discover, tools/list, tools/call echo, ping).
- CLI skeleton with the full v0 command surface (`wrap`, `stats`, `tui`, `replay`, `verify`,
  `export`, `sessions`, `doctor`); commands report their phase until implemented.
- **P1 capture**: per-server `wrap` shim (byte-faithful relay, bounded recorder channel with
  drop counting, per-session SQLite stores, request/response pairing + latency, handshake
  metadata, `tools/list` manifest snapshots, secret redaction by default, JSONL export).
- **P2 stats/TUI**: per-session and fleet statistics, context-tax report
  (`o200k_base` estimates from captured tool definitions), terminal timeline.
- **P3 replay/verify**: strict mock replay (recording serves as the server; upstream never
  contacted) and gated live verify (annotation-filtered, `--live` required).
- **P4 OTel**: MCP semantic-convention span mapping, JSON export, OTLP/HTTP push.
- **P5 audit**: manifest-drift, suspicious-description, mismatch, read-then-send, loop,
  bounds, unknown-tool, sequence-violation, semantic-inconsistency, post-success-failure,
  oversized-payload and error-storm tripwires (`mcpflight audit`),
  plus the detector evaluation protocol (`docs/explanation/detector-eval.md`).
- **P6 prep**: tag-driven release workflow (Linux/Windows/macOS binaries), getting-started
  guide, threat model, launch checklist. Publishing pending GitHub/crates.io accounts.
- Research-backed design set: market/industry/engineering/papers/paper-trail studies,
  architecture (HLD+LLD), design language, human + agent plans, decision log (D-001..D-016).

### Notes

- Design fixes from `docs/research/06-fix-study.md`: per-server shim topology, per-session
  store files, mock-by-default replay (live verify gated), context-tax token methodology.
