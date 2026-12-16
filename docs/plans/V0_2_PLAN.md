# V0_2_PLAN.md - execution plan for the next updates (reviewed)

> Status: REVISED after the 2026-12-16 six-agent review (3 repo audits, 2 web
> research passes, 1 council cross-examination). Every defect below was
> fact-checked against the code before inclusion. Task state lives in
> `docs/FIX_STATUS.yaml`; new items are registered there as PROPOSED.

## 0. What the review changed

- **Corrections first.** Verified doc defects (broken `fake-server` commands,
  mangled D-030, stale ledger header, `doctor`/`verify` wording) are fixed in
  `303a147`. Fixing honesty before features is the v0.1 lesson.
- **Two real reliability defects** were found and confirmed in the recorder:
  batch rollback corrupts in-memory pairing state, and `wrap` can hang after
  the child exits. These outrank every feature below.
- **Council cuts applied**: full OTel collector proof (P4-3) is replaced by a
  stub-server payload test; CI gates v2 (P3-6) is cut to "non-zero exit on
  error count" until a real-session corpus exists; verify policy v2 (P3-7) is
  cut - annotations are untrusted hints, so the no-call drift mode (P3-8) is
  the whole verify story for v0.2.
- **HTTP capture (P1-9) is promoted to the flagship**, first feature priority.
- **Schema versioning (P2-12) is a prerequisite**: the on-disk format is now
  public ABI; nothing that changes SQLite lands before versioning + migration
  tests with golden v0.1 stores.

## 1. Verified defects to fix (before new features)

| ID | Defect | Evidence | Fix direction |
|---|---|---|---|
| F-16 | Recorder rollback desync: `process_batch` rolls back SQL but `seq`, pending-pairing maps and `last_manifest_hash` were already mutated; the failed batch's frames are logged but never counted as dropped | `src/relay.rs:150-156`, `388-397` | Snapshot/restore recorder state on rollback (or validate before mutating); add batch length to the dropped counter on failure; regression test with a forced mid-batch failure |
| F-17 | `wrap` hangs after child exit when a grandchild holds the server's stdout pipe: tree termination is skipped once the child reported exit, then `s2c.join()` waits for EOF forever | `src/relay.rs:554-562` | Terminate the tree unconditionally before joining pumps (or detach the s2c pump like c2s); e2e test with a pipe-holding grandchild |
| F-18 | Live verify: plain `Command::spawn` (no process-tree kill), reader breaks on first invalid-UTF-8 line and the run can return `Ok` with nothing checked | `src/verify.rs:143-155`, `196-214`, `256-314` | Reuse `ProcessTree`; byte-based reader like the relay; a failed write must produce a non-zero verdict |
| F-19 | "Loopback-only" OTLP is documented but unenforced: any `http://host:port` is accepted | `src/export.rs:175-187` vs README/threat model | Enforce loopback (host resolves to loopback) or document plaintext-remote as supported - pick one, say it everywhere |
| P0-9 | Release can ship a mislabelled, untested binary: no test run in the release job, tag name is never checked against `Cargo.toml` version (breaks the binstall URL template), no checksums | `.github/workflows/release.yml:9-50` | Gate: regex-check tag == package version, run tests on the tag, emit SHA-256 checksums, add GitHub attestations (2026 norm: zoxide/uv) |
| P0-8 | Declared MSRV 1.89 is never built in CI (all jobs float on `@stable`) | `Cargo.toml:5`, `.github/workflows/ci.yml` | MSRV job reading `rust-version` from the manifest (uv pattern); clippy on the cfg branches too (currently Linux-only linting) |

## 2. Milestone v0.2.0-alpha - reliability + proof

In dependency order. Sizes: S (<1 day), M (1-2 days), L (3+ days).

| # | ID | Item | Size |
|---|---|---|---|
| 0 | P2-5 | Demo GIF (real session; I script it, you record, or text-cast fallback) | S, human |
| 1 | P2-12 | **Schema versioning**: `PRAGMA user_version` (or meta table), migration on writer open, golden v0.1 store fixture that must still open/read/replay | M |
| 2 | F-16 | Recorder rollback + drop accounting fix (+ regression test) | S |
| 3 | F-17 | `wrap` hang fix (+ grandchild-pipe e2e test) | S |
| 4 | F-18 | Verify hardening (process tree, byte reader, honest failure verdict) | M |
| 5 | F-19 | Loopback OTLP enforcement or honest docs | S |
| 6 | P0-8 | MSRV CI job + clippy cfg coverage | S |
| 7 | P0-9 | Release gates: tag==version, tests on tag, checksums, attestations | S |
| 8 | P4-3* | OTel stub-server test: assert payload shape/parentage against a local stub listener (replaces the full collector round-trip) | S |
| 9 | P3-8 | No-call drift mode: `verify` diffs live `tools/list` vs recorded manifest, never re-fires a call | S |
| 10 | P0-10 | Shell completions + man page in release artifacts (clap_complete; ripgrep/fd norm) | S |

## 3. Milestone v0.2.0 - coverage (HTTP first)

| # | ID | Item | Size |
|---|---|---|---|
| 11 | P1-9 | **HTTP/Streamable transport capture (flagship)**: proxy mode for Streamable HTTP (+ SSE compat), `Mcp-Session-Id` session identity, `Mcp-Method`/`Mcp-Name` header routing per the 2026-07-28 spec, header-value redaction, same recorder/store path. Design ADR first (new `DECISIONS.md` entry); stdio path untouched | L |
| 12 | P2-8 | Per-tool stats: calls/errors/p50/p95/p99/payload bytes, `--format json` on every report | M |
| 13 | P2-11 | `mcpflight query`: read-only SQL escape hatch over one session store | S |
| 14 | P1-10 | `init` for non-`mcpServers` shapes (VS Code `servers`, Codex TOML): design decision needed - config sprawl is the #1 setup complaint (397 user-weeks) | M |

## 4. Cut or deferred (with reasons)

- **P3-6 CI gates v2 - cut to minimal**: non-zero exit on error count only.
  Percentile thresholds and baseline diffing need a real-session corpus we do
  not have; `--min-samples` is a confession the numbers are noise. Revisit when
  users have baselines.
- **P3-7 verify policy v2 - cut**: `readOnlyHint` is an untrusted hint from the
  server being verified; allowlisting is the only honest term. P3-8's no-call
  drift mode covers the use case with zero side effects.
- **P4-3 full collector round-trip - deferred**: a stub listener asserting the
  payload (item 8) is 95% of the value; the Jaeger screenshot is launch content,
  not engineering. Revisit when a user asks for collector integration.
- **12 anomaly rules - still parked** until real sessions exist and the
  evaluation protocol has run on them.
- **P3-5 replay determinism v2 - kept, after P1-9**: determinism matters most
  once HTTP replays exist.

## 5. Test-strengthening (folded into the items above)

From the CI audit, applied where the owning item lands:

- Release job runs the test suite on the tag (P0-9).
- cargo-deny: `sources` check added; yanked/multiple-versions reviewed (warn
  -> deny where safe).
- Self-referential e2e assertions replaced with independent oracles where
  cheap (replay latency expectation, numeric stats assertions).
- Readline tests get timeouts so a hung relay fails fast with diagnostics.

## 6. Definition of done (every item)

1. Code + tests in one commit (`type(scope): summary`), docs in the same change.
2. `cargo fmt --check` 0, clippy `-D warnings` 0, `cargo test --features dev-fixture` green.
3. One real-binary check (built `mcpflight.exe` against fixture/config), output in evidence.
4. Ledger status advances only with recorded evidence + second-pass review.
5. CI green on Linux/macOS/Windows before "done".

## 7. Risks

| Risk | Mitigation |
|---|---|
| HTTP capture is bigger than it looks (SSE, sessions, auth) | ADR first; stdio untouched; ship behind `wrap --url` |
| Schema change orphans v0.1 recordings | P2-12 golden-store test gates every later schema touch |
| `wrap` hang fix regresses shutdown paths | F-17 e2e test with pipe-holding grandchild on Windows + Unix |
| OTel semconv churn (Development status) | Adapter-only; stub test asserts our current mapping, not permanence |
| Scope creep | This file is the cut line; unlisted work is post-v0.2 |
