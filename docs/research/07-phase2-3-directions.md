# 07 - Phase 2/3 directions: stats, context tax, TUI, replay, verify, CI

**Date:** 2026-12-15
**Why:** Phase 2 (stats, context tax, TUI) and Phase 3 (mock replay, live verify, CI gates)
have their v0 slices (P2-1..P2-4, P2-6, P3-1..P3-4). This note researches the next round
with sources, building on what exists.
**Builds on:** `docs/research/06-fix-study.md` (Q3-Q5), `docs/design/ARCHITECTURE.md` §2.7
and §2.9, `docs/explanation/detector-eval.md`, and `DECISIONS.md` D-014..D-026 (D-015
replay safety, D-016 token methodology, D-018 gates, D-022 replay matching, D-026 TUI).

---

## Q1. Context tax: how tool-definition tokens are counted

**Finding: the tools disagree on purpose, and each publishes a different number.**
- **mcp-context-cost** counts the whole `tools/list` result as canonical compact JSON with `o200k_base`, no
  client capabilities. It calls the badge a "documented, reproducible index ... not any client's exact context
  bill"; its Claude divergence sends `{name, description, input_schema}` to `POST /v1/messages/count_tokens`
  and subtracts a no-tools request. https://athakur3.github.io/mcp-context-cost/METHODOLOGY.html
- **tare-mcp** estimates Claude tokens locally by default (API counting optional) and OpenAI `cl100k` on
  request. It counts the whole tool, then divides the estimate among fields - "estimates, not exact truth".
  https://github.com/nishantmodak/tare-mcp
- **mcp-checkup** serializes each schema into the provider's wire shape (Anthropic `tools`, OpenAI
  `functions`, Gemini `functionDeclarations`), counts `o200k_base`, adds Anthropic's tool-use overhead, and
  offers `--precise` via `count_tokens`. Error bar: exact for GPT-4o/GPT-5, "a close proxy (±~10%)" for
  Anthropic and Gemini. https://github.com/mohitgurnani1/mcp-checkup
- **Anthropic**: `count_tokens` takes the same inputs as message creation, including `tools`; the result is an
  *estimate*; Claude 4.7+ uses a newer tokenizer producing "approximately 30 percent more tokens". Its
  example: `"Hello, Claude"` = 14 tokens; with one trivial `get_weather` tool = 403 - ~389 including shared
  tool-use framing. https://platform.claude.com/docs/en/build-with-claude/token-counting
- **OpenAI** publishes the encoding map (`o200k_base` for GPT-4o/4o-mini, `cl100k_base` for
  GPT-4/3.5/embeddings); `tiktoken-rs` exposes both.
  https://cookbook.openai.com/examples/how_to_count_tokens_with_tiktoken

**Per-tool summation vs whole manifest?** Directionally biased, magnitude unpublished:
- Shared framing is paid once per request, so summing isolated per-tool counts over-counts it (mcp-checkup
  adds the 346-token overhead once). Tokenizers also merge across boundaries, so `sum(count(t_i))` can differ
  from `count(concat(t_i))` either way - why mcp-context-cost counts the whole manifest and tare-mcp allocates
  a whole-tool count instead of summing fields.
- Measured divergence is large: Claude vs o200k **0.19x-1.93x across 86 servers**; field selection (dropping
  `title`, `annotations`, `outputSchema`, `icons` Anthropic cannot carry) removed 0.0%-89.9%; one minimal tool
  cost 328 tokens over no tools. https://athakur3.github.io/mcp-context-cost/METHODOLOGY.html
- `UNVERIFIED:` no source publishes a direct "sum of per-tool vs whole-manifest" delta, so no bias percentage
  can be quoted; 0.19x-1.93x is cross-tokenizer/framing divergence, not a decomposition of summation error.

**Implications for mcpflight**
- Keep the whole-manifest count as the headline (D-016). Publish per-tool values only as anchored marginals
  (`count(anchor + tool) - count(anchor)`) or as an allocation, and say which; never present their sum as the
  manifest total.
- Add `--tokenizer o200k|cl100k` (both already in `tiktoken-rs`) plus a projection label (`raw` vs `anthropic
  {name,description,input_schema}`); store tokenizer, projection and method version with every estimate.
- Keep the Anthropic API out of the default path; if added, make it explicit (`--tokenizer anthropic-api` +
  key) - a network call, still an estimate. Never compare mcpflight numbers to another tool's badge without
  the method label.

---

## Q2. MCP stats that teams actually act on

**Finding: OTel MCP conventions define a small core; dashboards add per-tool latency and
error breakdowns.**
- OTel MCP semconv defines four histograms: `mcp.client.operation.duration`, `mcp.server.operation.duration`,
  `mcp.client.session.duration`, `mcp.server.session.duration` - seconds, "recommended", fixed buckets `[0.01,
  0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120, 300]`; attributes `mcp.method.name`,
  `gen_ai.tool.name`, `error.type`, `jsonrpc.request.id`, `mcp.protocol.version`, `network.protocol.name`.
  https://github.com/open-telemetry/semantic-conventions-genai/blob/main/model/mcp/metrics.yaml (the MCP
  attribute registry now points at the GenAI repo:
  https://opentelemetry.io/docs/specs/semconv/registry/attributes/mcp)
- **Grafana's MCP Server Observability dashboard** tracks method message rates, request-response p50/p95/p99,
  JSON-RPC error codes, protocol version distribution, message size, per-tool invocation rate and percentiles,
  success vs error, error-type classification, in-flight calls and result payload sizes.
  https://grafana.com/grafana/dashboards/25252-mcp-server-observability
- **Stacklok ToolHive** KPIs are request rate, error rate, p95 response time, active connections and
  tool-usage distribution (https://docs.stacklok.com/toolhive/concepts/observability); **Datadog** aggregates
  avg/p95 for `tools/list` and `call_tool`, error rates/retries per tool, and tool count
  (https://www.datadoghq.com/blog/mcp-client-monitoring).
- Context growth is the second axis: definitions are re-sent every turn and tool results stay in the
  conversation. https://o11.ai/blog/mcp-tool-definition-token-cost

**Implications for mcpflight**
- Extend `stats` to a per-tool table: calls, errors, `error.code` groups, p50/p95/p99, request/response
  payload bytes, first/last call. The store already keeps `latency_us`, `is_error`, `error_code`, `method` and
  tool name - SQL, not new capture.
- Emit JSON with semconv-aligned keys (`mcp.method.name`, `gen_ai.tool.name`, `error.type`,
  `jsonrpc.request.id`, `mcp.protocol.version`) so P4 OTLP export and CI share names (D-009).
- Add a session context-growth line (context tax at start, cumulative s2c result bytes/token estimate, calls,
  dropped records) and put a sample count beside every percentile; a percentile without `n` is not actionable.

---

## Q3. TUI patterns for trace/log viewers

**Finding: the ecosystem converges on keyboard-first list + filter + detail + follow-tail;
ratatui supplies widgets, `notify` (or a timer) only the change signal.**
- ratatui has `List`, `Table`, `Paragraph`, `Tabs`, `Scrollbar`, `Sparkline`, `Gauge`, `LineGauge` - now in
  the modular `ratatui-widgets` crate, re-exported under `ratatui::widgets`.
  https://ratatui.rs/concepts/widgets , https://crates.io/crates/ratatui-widgets Third-party components are
  catalogued in `awesome-ratatui`. https://github.com/ratatui/awesome-ratatui
- `tui-tracing` is direct prior art: it separates capture, storage, filtering, rendering; `TraceViewer` owns
  scrollback, **follow-tail**, selection and a `TraceFilter` that hides rows at display time without deleting
  them. https://docs.rs/tui-tracing
- **notify** wraps native backends (inotify, FSEvents, kqueue, ReadDirectoryChangesW) with a polling fallback.
  Caveats: `PollWatcher` for pseudo filesystems like `/proc`, inotify watch limits, atomic-save
  truncate/replace pairs (hence `notify-debouncer-*`). https://docs.rs/notify ,
  https://deepwiki.com/notify-rs/notify/3-notify-crate
- Keyboard idioms: **lazygit** - `/` filter, `?` keys, `Tab`/`1-5` panels, `j/k`, `Enter` drill, `Esc` back,
  `q` (https://lazygit.dev/docs/guide). **k9s** - `/` regex filter (`!` inverse, `-l` label, `-f` fuzzy), `?`
  help, `:` command, `Esc` (https://k9scli.io/topics/commands/). **lnav** - `/` search, `;` SQL, `:` command,
  `|` script, `Tab` filter panel, `=` pause, `g/G`, `n/N`, `e/E` errors, `?` help
  (https://docs.lnav.org/en/latest/hotkeys.html).

**Implications for mcpflight**
- v0.2 TUI, in order: (1) detail pane on `Enter`/`Esc` with full frame JSON, latency, error, paired request;
  (2) follow-tail toggle (`f`) polling open stores for `id > last_seen` on a ~250 ms timer; (3) `?` help
  overlay and session/server picker.
- Use `notify` only on the registry directory (coarse new/removed session events); poll per-store tail.
  `UNVERIFIED:` whether `notify` sees every SQLite WAL append on all platforms - not tested here.
- Keep the ecosystem keymap: `/` filter, `j/k`, `g/G`, `Tab` panes, `Enter` drill, `Esc` back, `?` help, `q`
  quit. Cheap wins: `y` copy frame, `e` next error (lnav precedent).

---

## Q4. Record/replay determinism

**Finding: mature recorders make volatile data explicit, keep matching strict by default,
and make redaction deterministic so it does not break replay.**
- **mcp-cassette** (JSONL: header + frames): requests are fingerprinted - lifecycle by method, `tools/call` by
  tool name + stable-stringified arguments, everything else by method + params with `_meta` and cursors
  removed. Exact, order-independent matching; repeated identical calls consume recordings in order; a miss
  reports the closest fingerprint and the diverging component. Volatile fields are *declared*: `--volatile
  /arguments/requestedAt` (repeatable, method-scoped) or a header `volatile` list drops the pointer on both
  sides. `--on-miss warn` is the only tolerance and says so on stderr. Redaction uses deterministic
  placeholders `[REDACTED:<rule>:<hash8>]`, and replay re-redacts the incoming request before matching - a
  live token collapses to the recorded placeholder and matches exactly. https://mcpcassette.dev/replay/
- **mcporter**: strict order + deeply equal `params` per server; ids `1` and `"1"` differ; `_meta` stripped on
  delivery; lifecycle ignored; `server/discover` matched by method because negotiation metadata varies.
  Recording is not automatically redacted. https://mcporter.sh/record-replay.html
- **VCR family**: Ruby VCR matches configurable components (method, URI, host, path, body, headers) or a
  custom matcher, with record modes (`none`, `new_episodes`, `all`, `once`) and `filter_sensitive_data`
  (https://github.com/vcr/vcr). VCR.py has the same modes plus `match_on`/`filter_headers`; CI should run
  `none` (https://pypi.org/project/vcrpy/).
- **Polly.js** persists HAR 1.2 with configurable `matchRequestsBy` and records missing requests by default
  (`recordIfMissing`) - a CI footgun; HAR 1.2 reserves underscore-prefixed custom fields and tells parsers to
  ignore unknown ones (https://github.com/Netflix/pollyjs , http://www.softwareishard.com/blog/har-12-spec/).
  **go-vcr** exposes `MatcherFunc` and rewrite hooks (https://pkg.go.dev/gopkg.in/dnaeon/go-vcr.v3).

**Implications for mcpflight**
- mcpflight already normalizes `_meta`/`clientInfo` and keeps strict recorded order (D-022). Next: accept
  declared volatile pointers (CLI and session header), dropping them on both sides instead of loosening the
  matcher.
- Replace the `"[REDACTED]"` wildcard with deterministic placeholders (rule + short hash) and re-redact
  incoming requests before matching. The wildcard matches any value, so two calls differing only in a redacted
  field are indistinguishable; a placeholder keeps them distinct (mcp-cassette's approach).
- Add a miss diagnostic naming the diverging component (method, tool name, JSON pointer) and the closest
  fingerprint, plus explicit `--on-miss warn` if tolerance is wanted.
- Keep JSONL + a versioned header (era, protocol version, redact-config hash, volatile list); it is open,
  append-only and already the mcp-cassette convention. A `--match unordered` mode can come later; strict order
  better catches workflow drift.

---

## Q5. Live verification safety

**Finding: annotations are explicitly untrusted hints; the spec and maintainers put real
safety in sandboxing and deterministic controls, not in `readOnlyHint`.**
- MCP spec: "clients **MUST** consider tool annotations to be untrusted unless they come from trusted servers"
  (https://modelcontextprotocol.io/specification/2026-07-28/server/tools). Defaults are pessimistic:
  `readOnlyHint` false, `destructiveHint` true, `idempotentHint` false, `openWorldHint` true. The maintainers'
  post says annotations can drive confirmation, graduated trust, UX and policy engines, but "an untrusted
  server can lie", they "aren't enforcement", and safety guarantees belong in deterministic controls.
  https://blog.modelcontextprotocol.io/posts/2026-03-16-tool-annotations/
- The security best-practices page tells clients to run local MCP servers "in a sandboxed environment with
  minimal default privileges", restrict filesystem/network access, and show the exact command before running
  it. https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices
- Practitioner asymmetry: `destructiveHint: true` can only make a client more careful, so it is safe to
  believe; `readOnlyHint: true` makes it less careful, so believe it only from a trusted source.
  https://allmcps.com/blog/mcp-tool-annotations-readonly-destructive-hints
- Current mcpflight policy (D-015): `verify --live` skips tools without `readOnlyHint: true`;
  `--allow-mutating` overrides; `--live` is mandatory - a filter, not an authorization decision.

**Implications for mcpflight**
- Default policy should be an intersection: explicit allowlist (`--only server:tool`, repeatable) AND recorded
  `readOnlyHint: true` AND `destructiveHint != true`. No annotations means skip (spec default).
- `destructiveHint: true` should block even under `--allow-mutating`; require `--only` with `--allow-mutating`
  (no blanket override), print the command/tool list, and require `--yes` on non-TTY.
- Offer a no-call staleness mode first: diff live `tools/list` against the recorded manifest, exit non-zero on
  drift - catches cassette rot without executing anything.
- Document that hints describe the server, not downstream effects: a "read-only" tool with `openWorldHint:
  true` can still exfiltrate. mcpflight can warn, not sandbox the upstream; recommend a container/restricted
  FS+network for `verify --live`.

---

## Q6. CI gate design

**Finding: the ecosystem standard is metric-threshold expressions with a non-zero exit,
plus a machine-readable report (JSON/JUnit/SARIF); baselines gate regressions better than
absolutes.**
- **k6** thresholds are pass/fail expressions on metrics (`p(95)<200`, `rate<0.01`, `count<100`); a failed
  threshold fails the run with a non-zero exit, and `abortOnFail` can stop early.
  https://grafana.com/docs/k6/latest/using-k6/thresholds/
- **JUnit XML** is the de facto CI test-result format (no official spec): a case passes unless it carries
  `failure`, `error` or `skipped`; suites aggregate counts and times. https://github.com/sembi-oss/junitxml
- **SARIF 2.1.0** is the OASIS standard for analysis results (`ruleId`, `level`, `location`, `fingerprints`,
  `baselineState`); GitHub code scanning consumes it and mcp-cassette already emits `--format sarif`.
  https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html
- **GitHub Actions** accepts `::error`/`::warning`/`::notice` annotations (`file=`, `line=`) and a Markdown
  summary via `$GITHUB_STEP_SUMMARY`.
  https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-commands
- **Exit-code precedents:** tare-mcp 0 success / 1 threshold / 2 invalid report or args; mcp-checkup treats
  codes as a stable contract: 0 ok, 1 token budget, 2 hygiene findings, 3 no server reachable.
  https://github.com/nishantmodak/tare-mcp , https://github.com/mohitgurnani1/mcp-checkup
- **Criterion** keeps named baselines (`--save-baseline`, `--baseline`) and compares against them - the same
  idea for replay latency. https://bheisler.github.io/criterion.rs/book/user_guide/command_line_options.html
- Current mcpflight semantics (D-018): error = stored `is_error` response or mock-generated JSON-RPC error;
  `--max-latency-ms` = max over responses served in this run; gates OR together and exit 1; usage errors 2.

**Implications for mcpflight**
- Grow `--max-latency-ms` into percentile gates: `--max-p95-ms`, `--max-p99-ms`, `--max-error-rate`,
  `--max-errors`, per-tool overrides (`--max-tool-p95 name=ms`). Require `--min-samples N` (default e.g. 20)
  for percentile gates or refuse with exit 2 - a p95 over five exchanges is noise.
- Add baseline diffing (`--baseline <report.json|session>`, `--max-regression-pct`, absolute caps). Replay
  latency is recorded latency, so absolute budgets mostly measure the recording; the regression delta is the
  useful gate (criterion/tare-mcp precedent).
- Add `--format text|json|junit|sarif`: JSON is the source of truth (per gate: id, observed, threshold,
  samples, pass); JUnit gets one testcase per gate for CI test UIs; SARIF gets one result per gate violation
  with stable rule ids (`mcpflight/latency-p95`, `mcpflight/error-rate`).
- Reserve exit 3 for "could not evaluate" (no sessions, upstream unreachable, malformed baseline), following
  mcp-checkup; keep 0 pass / 1 gate fail / 2 usage. The same framework can later carry `--max-context-tax N`.

---

## What remains unverified
- `UNVERIFIED:` "mcp-dashboards" as a specific project; an exact per-tool-summation vs whole-manifest bias
  percentage; whether `notify` sees every SQLite WAL append on all platforms; the "tiktoken undercounts Claude
  ~15-20%" figure (directional only, against the measured 0.19x-1.93x); and the exact k6 failure exit code
  (docs say "non-zero").

## Next 5 tasks (prioritized)

Proposed ids are not in `docs/FIX_STATUS.yaml` yet; each names the shipped task it extends.

1. **P2-7 (proposed) - Context tax v2** (extends P2-6/P2-2): whole-manifest headline, anchored per-tool
   marginals, `--tokenizer o200k|cl100k`, projection label, method version.
2. **P3-5 (proposed) - Replay determinism v2** (extends P3-1): deterministic redaction placeholders +
   re-redact-before-match, declared volatile pointers, miss diagnostics.
3. **P3-6 (proposed) - CI gates v2** (extends P3-2): p95/p99/error-rate gates, `--min-samples`, baseline
   diffing, `--format json|junit|sarif`, exit 3.
4. **P2-8 (proposed) - Per-tool stats** (extends P2-1): per-tool calls/errors/percentiles/ payload bytes,
   semconv JSON, context-growth summary.
5. **P3-7 (proposed) - Verify policy v2** (extends P3-4): allowlist ∩ annotations, `destructiveHint` hard
   block, `--only` with `--allow-mutating`, tools/list drift mode.
