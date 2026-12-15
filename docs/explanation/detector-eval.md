# Detector evaluation protocol

> How mcpflight's anomaly rules (`src/rules.rs`) must be evaluated before any
> precision/recall number is published. Grounded in
> `docs/research/04-research-papers.md` (MCPShield, Praetor, "What Standard
> Evaluations Hide", AgentDojo, MCPTox).

## Why this document exists

Detectors in this space routinely report inflated numbers: random train/test
splits leak near-duplicate sessions across the split (MCPShield measured up
to **26 AUROC points** of inflation), and precision quoted at a 50% attack
rate collapses at realistic prevalence (a 0.879-AUROC detector had **0.076
precision at 2% attack share**). mcpflight publishes no detection-quality
numbers until this protocol is run. The rules ship as tripwires, not claims.

## Protocol (non-negotiable for published numbers)

1. **Task-disjoint splits.** Split by task/session family, never randomly by
   frame. Identical tool-call templates must not appear in both train and
   test (MCPShield).
2. **Report precision at realistic base rates.** Sweep attack prevalence
   (e.g. 0.5%, 2%, 10%) and report precision/recall at each — never AUROC
   alone (What Standard Evaluations Hide).
3. **Stratify by tool coverage.** Detectors break disproportionately on
   calls to tools absent from the manifest/baseline. Report results split
   by "tool seen in baseline" vs "tool never seen".
4. **Simple-baseline comparison first.** Compare against a dumb baseline
   (e.g. threshold on payload size + error rate) before claiming any rule
   sophistication helps (MCPShield).
5. **Cross-benchmark transfer.** Evaluate on at least two independent
   corpora (e.g. recorded sessions + AgentDojo/InjecAgent-style synthetic
   attacks) and report both.
6. **Replay as the harness.** Run the corpus through `mcpflight replay`
   (mock mode, deterministic) and `mcpflight audit`; assert on environment
   state where possible, not LLM judges (AgentDojo).

## Honest limits (from the literature)

- Sequence allowlisting alone is evadable (synonym substitution beat
  Praetor in 18% of cases) — rules must combine content + sequence signals.
- Tool-call monitoring does not cover most failures: one large study found
  63.3% of diagnosed agent failures were cognitive, not tool-call related
  (MCP-Atlas). mcpflight must never claim "agent safety" from tool rules.
- Tool annotations (`readOnlyHint` …) are untrusted hints from the server;
  a rule that trusts them is a hint-consumer, not a verifier.

## Status

Rules R1–R12 (`manifest-drift`, `suspicious-description`,
`description-behavior-mismatch`, `read-then-send`, `call-loop`,
`parameter-out-of-bounds`, `unknown-tool`, `sequence-violation`,
`semantic-inconsistency`, `post-success-failure`, `oversized-payload`,
`error-storm`) each have a positive unit fixture, plus a shared
clean-session negative. No corpus evaluation has been run yet; no numbers
are claimed anywhere in the README.
