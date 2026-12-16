<!-- One task per PR. Link the task id from docs/plans/PLAN.md. -->

## Summary

<!-- What changed and why, in 2-3 sentences. -->

## Task

- Task id:
- Phase:

## Verification evidence (required)

<!-- Paste real output, not a paraphrase. See docs/engineering/CODING_TRAIL.md. -->

```
$ cargo test --features dev-fixture
<output summary + counts>

$ cargo clippy --all-targets --features dev-fixture -- -D warnings
exit code: <0>

$ cargo fmt --check
exit code: <0>
```

## Checklist

- [ ] One logical change; tree is green
- [ ] Tests added/updated for new behavior
- [ ] Docs updated (`DECISIONS.md` if a decision was made, `docs/FIX_STATUS.yaml` status + evidence)
- [ ] No secrets, credentials, or captured traffic in the diff
- [ ] Nothing writes to stdout outside the protocol path (`wrap` mode)
- [ ] Rollback: <how to revert safely>

## Risk

<!-- Anything that could break existing users, and how it is contained. -->
