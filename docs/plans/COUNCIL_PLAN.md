# COUNCIL_PLAN.md - the council's verdict, agreements and final plan

> Date: 2026-12-16. Produced by a simulated council of six voices written in the
> public style of real engineers (Linus Torvalds, Mitchell Hashimoto, Simon Willison,
> Bryan Cantrill, Charity Majors, Kelsey Hightower) plus two web-research passes.
> **All quoted opinions are simulations for this exercise - they are not those
> people's real opinions and must never be cited as such.** The people were not
> contacted; the voices imitate their documented public positions.
>
> Inputs reviewed read-only: this repo at `main` (post-`31b895b`). Web research:
> MCP ecosystem state and competitive/launch landscape, Dec 2026 (sources inline
> below; reviewer reports kept in the session log, not committed to avoid
> unverified claims entering the repo).

---

## 0. Verdict

**Real problem, real engineering, no front door.** Every one of the six members
independently reached the same core conclusion: the capture path is
production-grade and unusually honest, but the project is pre-release paperwork
around an uninstallable tool. The council's unanimous first instruction is
**ship v0.1.0 as artifacts**, with the live TUI as the one headline feature that
must land before the demo GIF, and with the heuristic rules and live verify
shelved until real users exist.

One-line verdicts from round 1:

| Member | Verdict |
|---|---|
| Linus Torvalds | "Real problem, real engineering, but it's a pre-release tool wearing a released product's paperwork - ship something before the paper trail outgrows the code." |
| Mitchell Hashimoto | "A real problem, genuinely good engineering, and unusually honest docs - but today it's a tool that works on one machine, and the next milestone should be a stranger's first five minutes, not a sixth feature." |
| Simon Willison | "Real problem, correct architecture, unusually honest engineering - but it's a product nobody can try yet, and that's the only thing that matters until it changes." |
| Bryan Cantrill | "A real instrument with an honest spine, but it observes far more than it lets you explain, and an observability tool you cannot interrogate is just a dashboard that lives in a terminal." |
| Charity Majors | "Real tool, right instincts: it records rich events instead of pre-chewed metrics. But it's a camera without a viewfinder yet." |
| Kelsey Hightower | "A real instrument with honest numbers and no front door - it is one release away from being a product, and it has been one release away for a while." |

---

## 1. What is good (consensus strengths)

1. **The capture path is built like a fast path should be.** Forward raw bytes
   first, parse on the writer, bounded side channel with a counted drop path,
   stdout sacred, readers open the store read-only (D-020, D-023, F-02/F-07).
   All six members named this first or second. "Capture may lose data, the agent
   may not" is the invariant, and it is tested (byte-identical e2e, invalid
   UTF-8, process-tree kill).
2. **Boring, defensible storage.** Per-session SQLite under `~/.mcpflight`,
   WAL, batched writer, read-only readers, redaction before disk, zero
   telemetry, JSONL export (D-014, D-023). Inspectable with any SQLite client.
3. **Measurement honesty.** Context tax carries tokenizer, projection, method
   version, a whole-manifest headline and explicitly non-additive marginals,
   pinned by golden tests (D-016, D-027). Even its critics called it honest.
4. **The paper trail as trust surface.** Superseding decision log, threat model
   T1-T9, a ledger that refuses to claim numbers it hasn't measured (P5-3), and
   deviations recorded instead of hidden (D-017, D-026).
5. **The big conceptual moves are right**: raw frames over a typed proxy (D-006),
   OTel MCP-semconv alignment (D-009), mock replay by default with upstream
   never contacted (D-015).

## 2. What is missing (consensus gaps, fact-checked)

| Gap | Claimed by | Checked against the repo |
|---|---|---|
| **Nothing to install** - no crate, no release, no installer, no GIF, name unregistered | all six | True: P0-1, P2-5, P6-2 still PROPOSED in the ledger |
| **The TUI is static** - no live tail, no detail pane, no copy, no help | Mitchell, Simon, Bryan, Charity, Linus | True: D-026 admits it; `main.rs:66` still says "Live multi-session timeline" (overclaim) |
| **No store lifecycle** - sessions accumulate forever, no prune/retention/size | Bryan, Charity, Kelsey | True: no prune/retention code exists |
| **Redaction is conflated with analysis** - manifest hash and context tax are computed on the redacted stored form | Bryan | True by construction: redaction happens before disk, so every analysis of the store is post-redaction. A rug pull confined to a redacted field is invisible; context tax is a lower bound mislabeled as a neutral estimate |
| **No HTTP/Streamable transport** - stdio only while most registry servers are remote | Linus | True: D-010; the repo's own PLAN §9 notes 66% of registry servers have remote endpoints |
| **`fake-server` ships as a second binary** into every user's PATH | Kelsey | True: `Cargo.toml` declares both `[[bin]]`s |
| **No MSRV job in CI** - MSRV 1.89 declared, CI runs stable only | Linus | True: `.github/workflows/ci.yml` has fmt/clippy/test/deny, no 1.89 job |
| **"OTel-native" is a claim, not evidence** - no collector round-trip | Charity | True: P4-2 evidence says "no live collector smoke yet" |
| **`verify --live` is the only command that can re-execute side effects**, gated by annotations the spec calls untrusted | Mitchell, Bryan, Kelsey | True: D-015 already flags this; the gate is a filter, not authorization |
| **Twelve anomaly rules without base rates** = unmeasured detectors | Simon, Linus, Charity | True: P5-3 claims no numbers |

## 3. The debates, and how they resolved

| Question | Position A | Position B | Resolution |
|---|---|---|---|
| Is context tax the headline product? | **Simon (hold):** wire-measured beats config audits; labeled, recomputable, the one number a user can act on today. | **Linus:** it's an o200k estimate of canonical JSON, not the bytes the model receives (he cites a ~30% Anthropic tokenizer gap - `UNVERIFIED`, not confirmed by research); tare-mcp/mcp-checkup publish the same index without wrapping anything. **Research:** three tools already do context cost - it no longer differentiates. | **Keep it, demote it.** It stays a first-class metric with the "not billing-exact, post-redaction lower bound" caveat, but v0.1 does not lead with it. Simon conceded it's "an index, not the bill". |
| Local TUI vs OTel/backend export | **Charity:** observability is asking unanticipated questions of events; the export is how evidence survives. | **Bryan:** a backend is a schema negotiation you pay for twice; the byte-faithful event preserves the unasked question; OTel is sharing, not knowing. **Mitchell/Kelsey:** local-first is the funnel top - nobody phones home before seeing one useful number. | **Local-first capture is the product; OTel export is the integration path.** Charity herself picked the live TUI for the two-week question. Both sides demand the same thing: make the loop live and queryable. |
| Ship now vs finish features | **Linus/Kelsey/Simon:** ship or it helps nobody. | **Bryan/Charity:** the introspection surface is shallow; don't ship a screenshot. | **Ship v0.1.0 with the live TUI timeboxed to ~3 days**; HTTP capture, query surface and collector proof go to v0.2. |
| Live TUI vs HTTP capture vs OTel round-trip (2-week question) | **Simon, Charity:** live TUI (also #1 for Bryan, top-2 for Mitchell, recommended for demotion if not done by Linus). | **Linus:** HTTP capture - "a capture tool blind to two-thirds of servers is a niche tool"; TUI over half-blind data is a dashboard for a hole. | **Live TUI in v0.1** (2:1, and the majority of round-1 papers agree); **HTTP capture is the v0.2 flagship**; README says "stdio only" in its first paragraph until then. |
| Keep or defer the 12 anomaly rules | Nobody defended them; **Simon, Linus, Charity** explicitly asked to defer; keep manifest drift ("a hash is a fact"). | - | **Deferred.** Re-enabled only after real sessions exist and the evaluation protocol has run on them. |
| Keep or defer `verify --live` | **Mitchell, Bryan, Kelsey** asked to defer; replace with a no-call drift mode (diff live `tools/list` vs recorded manifest). | - | **Deferred out of v0.1.** No-call drift mode is the v0.1 replacement. |

---

## 4. The agreements (binding for v0.1 unless the owner overrides)

- **A1 - Ship artifacts first.** Register name/org/crates/domain (P0-1), public repo,
  cargo-dist release with Linux/macOS/Windows binaries, `cargo install mcpflight`
  and the installer one-liner both work. Nothing else is "done" before this.
- **A2 - The TUI becomes live or it stops being called a differentiator.**
  Follow-tail on new rows (~250 ms poll), Enter detail pane (paired request/response,
  full JSON), `y` copy frame, `?` help, error/tool filters. The demo GIF is the
  acceptance test.
- **A3 - Defer the 12 anomaly rules**; keep manifest drift. Revisit with real data.
- **A4 - Defer `verify --live`**; add a no-call drift mode (tools/list diff, non-zero
  exit on change).
- **A5 - Give the store a lifecycle:** `sessions prune --older-than/--max-size`,
  a size line in `sessions`, retention documented.
- **A6 - `mcpflight init`:** detect Claude Code / Cursor / Codex configs, wrap servers
  in place with a backup and `--dry-run`. First contact must be one command.
- **A7 - Untangle redaction from analysis:** keyed (per-install HMAC) manifest hash
  over the unredacted canonical form for drift; label context tax as a
  post-redaction lower bound (or compute it pre-redaction); deterministic redaction
  placeholders + re-redact-before-match in replay (this is P3-5).
- **A8 - Publish only the `mcpflight` binary.** `fake-server` becomes dev-only.
- **A9 - Stop leading with context tax.** Positioning leads with capture + TUI +
  replay; context tax is a labeled metric with the tokenizer caveat in the README.
- **A10 - HTTP/Streamable transport capture is the v0.2 flagship**; until then the
  README says "stdio only" up front.
- **A11 - Fix the overclaims now:** `main.rs:66` "Live multi-session timeline" and
  `getting-started.md` "interactive timeline" become "timeline viewer" until A2 lands.
- **A12 - Prove OTel export against a real collector** (wrap -> SQLite -> OTLP ->
  collector -> Jaeger/Tempo) and publish the trace screenshot. v0.2.

## 5. Final plan

### v0.1.0 - "a stranger's first five minutes" (target: this week)

| # | Item | Acceptance |
|---|---|---|
| 1 | P0-1 name/org/crate/domain registration | `cargo search mcpflight` shows the crate, org exists |
| 2 | A11 overclaim fixes | no "live timeline" text remains |
| 3 | A8 packaging (fake-server dev-only) | release artifacts contain one binary |
| 4 | P2-9 live TUI (A2) - timebox 3 days | tailing a running session updates in place; detail pane snapshot test; GIF shows it |
| 5 | P1-8 `init` (A6) | fixture configs round-trip; backup created; `--dry-run` byte-identical |
| 6 | P2-10 store lifecycle (A5) | seeded dir pruned to target; read-only safety preserved |
| 7 | F-14 redaction/analysis split (A7, minimum viable: HMAC manifest hash + lower-bound label) | drift detected when only a redacted field changed; labels updated |
| 8 | P2-5 demo GIF | < 5 MB, capture -> stats -> error highlight, real session |
| 9 | README rewrite: 60-second demo first, stdio-only caveat, tokenizer caveat, security section | reader installs and runs in one minute |
| 10 | P6-2 cargo-dist release + crates.io publish v0.1.0 | install from three channels works |

### v0.2 - "coverage and proof"

- HTTP/Streamable transport capture (the flagship).
- OTel collector round-trip proof, published trace (A12).
- P3-8 no-call drift mode; P3-7 verify policy v2 (allowlist AND readOnlyHint AND !destructiveHint).
- P2-8 per-tool stats (calls/errors/p50/p95/p99/n/bytes) + `--format json` everywhere.
- P3-5 replay determinism v2; P3-6 CI gates v2 (p95/error-rate, baseline diff, junit/sarif).
- Query escape hatch (`mcpflight query --sql` or documented `sqlite3` recipes).

### v0.3+ - "fleet and trust"

- Cross-session roll-up index so fleet views don't open N files.
- Rules re-enabled only after the detector-eval protocol runs on real sessions.
- MSRV job in CI; HTTP auth capture; team/shared mode (revisit only with demand).

### Launch (from the competitive research)

- **Lead with:** "MCP packet capture in your terminal - one Rust binary, local-first,
  redacted by default, replayable in CI." Rust single binary + TUI + all-in-one
  local capture are the differentiators that still hold. Context tax, replay gates
  and local-first are table stakes now (mcp-cassette, mcpscope, tare-mcp,
  mcp-checkup, mcp-context-cost all exist at 0-4 stars; the vendors are in).
- **Security narrative:** OWASP MCP Top 10 includes MCP08 "lack of audit and
  telemetry"; a July 2026 scan of 414 live servers found 91.8% without OAuth;
  2026 produced CVSS 9-10 MCP CVEs (Terraform MCP session hijack, Context7 output
  injection, Windsurf prompt-injection RCE). mcpflight is the audit/telemetry layer
  the user owns.
- **Channels, in order:** Show HN with the real demo + one-line installer;
  r/mcp post; `awesome-mcp-devtools` PR, then punkpeye's awesome-mcp-servers;
  Glama auto-indexes GitHub; official registry indexes servers, not CLIs.
- **Distribution stack 2026:** crates.io + GitHub Release binaries via cargo-dist
  (shell/PowerShell installer, Homebrew tap) + `cargo binstall` metadata.

## 6. Risks

| Risk | Mitigation |
|---|---|
| TUI time-box slips and blocks the release | Ship v0.1.0 without the live TUI if day 3 fails; keep the "viewer" wording until it tails |
| HTTP capture is much bigger than it looks (auth, streaming, SSE) | v0.2 flagship with its own design pass; stdio caveat in README until then |
| Anthropic-tokenizer gap (~30%, cited by Linus, `UNVERIFIED`) erodes context-tax credibility | Label projection + estimator on every number; never call it billing-exact |
| Another concurrent session writing to this repo | Pathspec commits only; coordinate before touching shared files (see `31b895b`, committed mid-session) |
| OTel MCP semconv is still Development-status and may change | Relay raw frames (transport-agnostic); semconv mapping is an adapter, not the data model |
| Rules shipped without base rates erode trust | They stay deferred until the eval protocol has real data |

## 7. Research base (summarized, cited)

- MCP spec 2026-07-28 is current; next release targeted 2027-03-30
  (modelcontextprotocol.io/specification/versioning). Logging deprecated; OTel
  `_meta` propagation in SEP-414.
- OTel MCP semconv: Development status, moved to `semantic-conventions-genai`,
  v0.1.0 released 2026-11-21 (github.com/open-telemetry/semantic-conventions-genai).
- Context bloat is the loudest pain (modelcontextprotocol issue #2808; r/mcp
  threads); silent failures (isError inside a success response, dropped auth 401s)
  are underserved.
- Direct competitors remain tiny: mcpscope ~4 stars, mcp-cassette ~1 star / 324
  npm downloads/month, mcp-context-cost / tare-mcp / mcp-checkup single-digit to
  low-hundreds weekly downloads. Vendors (Sentry, Vercel public beta, Grafana,
  Datadog) hold distribution.
- Rust CLI launches that worked (2024-2026): single install command, measured
  comparison against an incumbent, real terminal demo, author in the comments
  (Weavon 351 pts, OpenWorkers 500 pts, LocalGPT 331 pts).

## 8. Appendix - one-line votes on the 2-week question

- **Simon Willison:** Live TUI - "the only one of the three that makes the 20-second GIF."
- **Charity Majors:** Live TUI - "a proven collector round-trip is a promise where a live loop is a product."
- **Linus Torvalds:** HTTP/Streamable capture - "coverage first; a live TUI over half-blind data is a dashboard for a hole."
- (Round-1 preferences from the others: Mitchell - TUI live + init; Bryan - TUI as instrument;
  Kelsey - ship artifacts + demo before any feature.)
