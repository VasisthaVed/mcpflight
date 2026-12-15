# CODING_TRAIL.md - commit, evidence and verification protocol

> Grounded in `docs/research/05-paper-trail-practices.md`. Applies to every contributor.

## 1. Definition of Done

A task is done only when ALL are true:

- [ ] Code implements the acceptance criteria in `PLAN.md`
- [ ] Tests added/updated and passing (`cargo test`)
- [ ] `cargo fmt --check` and `cargo clippy -- -D warnings` clean
- [ ] Docs updated (same commit): `DECISIONS.md` if a decision was made,
      `docs/FIX_STATUS.yaml` status + evidence
- [ ] Evidence block pasted in the commit body (see §3)
- [ ] Independent verification: per-task from Phase 3; phase-gate for P0-P2 (see §4)

## 2. Commit protocol

- **One logical change per commit.** A commit must be independently revertable and leave the
  tree green.
- **Format:** Conventional Commits - `type(scope): summary`
  - types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`
  - scope = module or area: `relay`, `store`, `tui`, `otel`, `docs`
- **Body:** what changed, why, evidence block, risk/rollback for risky changes.
- Never commit secrets, `.env`, DB files, or generated research dumps.

## 3. Evidence block (required in every commit/PR)

```
Verification:
$ cargo test relay
   running 14 tests ... 14 passed; 0 failed
   exit code: 0

$ cargo clippy -- -D warnings
   exit code: 0

Ledger: docs/FIX_STATUS.yaml P1-1 -> VERIFIED
```

A paraphrase is not evidence. Paste the command and its real output summary.

## 4. Independent verification

- The reviewer is a **fresh pair of eyes with read-only intent** - no memory of writing the code.
- Reviewer checks: diff matches the task (nothing extra), acceptance criteria met,
  evidence reproducible (re-runs the command), docs updated.
- Verdict is binary: PASS or FAIL with reasons. FAIL blocks the status advance.
- Self-review never replaces the reviewer.
- **Cadence (right-sized, 2026-12-14):** P0-P2 verify at **phase gates** (one reviewer pass
  over the phase's tasks before the phase closes); P3+ verifies **per task**. Rationale:
  the paper-trail research (05) and Fowler's SDD review warn that heavyweight per-step
  ceremony slows an MVP more than it protects it. The ledger and evidence rules stay strict
  at every phase.

## 5. Status ledger semantics

`docs/FIX_STATUS.yaml` is the only status source of truth.

| Status | Meaning | Who sets it |
|---|---|---|
| `PROPOSED` | Task defined, not started | Maintainer |
| `IMPLEMENTED` | Code + tests written, evidence captured | Author |
| `TESTED` | Reviewer re-ran verify command, passed | Reviewer |
| `VERIFIED` | Committed, ledger updated, docs updated | Maintainer |

Transitions are one-way. A regression reopens the item as a NEW id with `regresses: <old id>`.

## 6. PR checklist

- [ ] One task (link the id)
- [ ] Evidence block present
- [ ] No unrelated rewrites
- [ ] Docs updated (DECISIONS / FIX_STATUS / research note if learned something)
- [ ] Security: no secrets, no unbounded payload logging, no new network listener
- [ ] Rollback stated

## 7. Red flags in a diff (stop and review)

- Deleting/weakening a test to make it pass
- Switching status to VERIFIED without evidence
- Editing `DECISIONS.md` to rewrite history instead of superseding
- Silent scope growth (files unrelated to the task)
- `unwrap()`/`expect()` in protocol paths
- `println!` in the relay path (corrupts MCP stdout)
- Logging raw tool arguments or results when redaction is on
