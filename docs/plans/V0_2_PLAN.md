# V0_2_PLAN.md - the execution plan for the next updates

> Status: PROPOSED (2026-12-16). Derived from `docs/plans/COUNCIL_PLAN.md`
> (v0.2 scope), `docs/research/07-phase2-3-directions.md` and the v0.1.0
> post-release review. Task state lives in `docs/FIX_STATUS.yaml`.

## 0. Where we are

v0.1.0 shipped 2026-12-16: crates.io + GitHub Release binaries, live TUI,
`init`, `prune`, keyed manifest hashes, CI green on Linux/macOS/Windows.
Open from v0.1: the demo GIF (P2-5) - it needs a real terminal recording.

## 1. Theme: coverage and proof

v0.1 proved the capture path. v0.2 must prove it on the **majority of real
traffic** (HTTP transport) and **into real observability stacks** (OTel
collector round-trip), while tightening the replay/verify story that makes CI
adoption possible. No new surface beyond that; rules stay parked.

## 2. Definition of done (every item)

1. Code + tests in one commit (`type(scope): summary`), docs updated in the same
   change (README section, `DECISIONS.md` when direction is chosen).
2. Gates: `cargo fmt --check` 0, `cargo clippy --all-targets --features dev-fixture -- -D warnings` 0,
   `cargo test --features dev-fixture` all green.
3. At least one **real-binary check** (not only unit tests): run the built
   `mcpflight.exe` against the fixture or a real config and paste the output
   summary into the ledger evidence.
4. `docs/FIX_STATUS.yaml`: status only advances with recorded evidence;
   independent second-pass review before VERIFIED.
5. CI green on all three OSes before the item is called done.

## 3. Ordered work items

Order = dependency order. Sizes: S (< half day), M (1-2 days), L (3+ days).

### Milestone v0.2.0-alpha - "proof and polish"

| # | ID | Item | Size | Depends |
|---|---|---|---|---|
| 1 | P2-5 | Demo GIF: real session, capture -> stats -> error highlight, < 5 MB, top of README | S (human records) | live TUI |
| 2 | P0-8 | MSRV job in CI: `cargo build/test` on 1.89 (declared MSRV is currently unverified) | S | - |
| 3 | P4-3 | OTel collector round-trip proof: wrap -> SQLite -> OTLP -> collector -> Jaeger/Tempo, screenshot + doc in guides | M | - |
| 4 | P3-8 | No-call drift mode for verify: diff live `tools/list` against the recorded manifest, exit non-zero on change, never re-fires a call | S | - |
| 5 | P2-8 | Per-tool stats: calls/errors/p50/p95/p99/payload bytes per tool, semconv JSON, context-growth summary; `--format json` on every report | M | - |
| 6 | P2-11 | `mcpflight query`: read-only SQL escape hatch over one session store (`--sql`, table/JSON output) | S | - |

### Milestone v0.2.0 - "HTTP and CI"

| # | ID | Item | Size | Depends |
|---|---|---|---|---|
| 7 | P3-6 | CI gates v2: p95/p99/error-rate thresholds, `--min-samples`, baseline diffing, `--format json|junit|sarif`, exit 3 for "regressed" | M | P2-8 |
| 8 | P3-5 | Replay determinism v2: deterministic redaction placeholders, re-redact-before-match, declared volatile pointers, miss diagnostics | M | - |
| 9 | P3-7 | Verify policy v2: allowlist AND `readOnlyHint` AND `!destructiveHint`, `--only`, tools-list drift mode shared with P3-8 | S | P3-8 |
| 10 | P1-9 | **HTTP/Streamable transport capture** (flagship): `wrap --url` / proxy mode for Streamable HTTP + SSE, header redaction, session id from `Mcp-Session-Id`, same recorder/store path | L | - |

### Post-v0.2 (parked until real users ask)

- Re-enable the 12 anomaly rules only after the detector-eval protocol runs on
  real sessions (P5-3).
- Cross-session roll-up index (fleet view without opening N files).
- Team/shared mode, hosted fleet - revisit on demand.
- HTTP auth capture (OAuth flows) - after P1-9 basics.

## 4. Release train

- `v0.2.0-alpha.1` after items 1-6 (usable today, HTTP missing).
- `v0.2.0` after items 7-10 with the HTTP capture notes + OTel guide.
- Each release: CHANGELOG, README refresh, tag -> release workflow, crates.io.

## 5. Risks

| Risk | Mitigation |
|---|---|
| HTTP capture is much bigger than it looks (SSE streaming, session ids, auth) | Own design pass first (new ADR), landed behind `wrap --url` only; stdio path untouched |
| OTel semconv still Development status and may change | Adapter layer only; raw frames stay the source of truth |
| Verify policy work encourages live re-fire | Drift mode (P3-8) is the default path; `--live` stays gated and is removed from any docs' happy path |
| Demo GIF blocks again | Record a text-based demo (`record` + `agg` -> asciicast/GIF) if terminal capture is unavailable |
| Scope creep from the council's long list | This plan is the cut line: items not listed are post-v0.2 |
