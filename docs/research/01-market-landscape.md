# MCP Observability Market Landscape

**Project:** mcp-lens (working name) - open-source Rust developer tool for MCP observability: a local proxy that captures, records, displays and replays MCP traffic (latency, token cost, errors, suspicious behaviour per server/tool).
**Research date:** 14 December 2026
**Method:** web search and web fetch. Star counts were read from the GitHub API on 14 Dec 2026 unless another date is shown. Registry/package availability was checked against npm, PyPI and crates.io APIs on 14 Dec 2026.
**Caveat:** the MCP ecosystem changes weekly. Treat every count as a dated snapshot.

---

## Executive summary

1. **MCP is now mainstream infrastructure, not a niche protocol.** The official MCP Registry held 47,267 active servers on 21 Oct 2026, [Glama](https://glama.ai/mcp/servers) listed 115,336 on 4 Nov 2026, and the MCP project reports close to half a billion monthly downloads across its Tier 1 SDKs ([MCP blog, 2026-07-28](https://blog.modelcontextprotocol.io/posts/2026-07-28/); [MCP registries compared, MCP Census](https://mcpcensus.com/compare/mcp-registries); [Digital Applied MCP stats](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)).
2. **The spec changed the shape of the problem in July 2026.** [MCP 2026-07-28](https://blog.modelcontextprotocol.io/posts/2026-07-28/) made the protocol core stateless, added Multi Round-Trip Requests (MRTR), header-based routing (`Mcp-Method`, `Mcp-Name`), cacheable list results, auth hardening and a formal deprecation policy. Any observability tool built around the old `initialize` handshake and session IDs needs real work to stay correct.
3. **The "MCP devtools" lane is crowded at the bottom and thin at the top.** The official [MCP Inspector](https://github.com/modelcontextprotocol/inspector) has 11.5k stars and [MCPJam](https://github.com/MCPJam/inspector) 2,381. Almost every dedicated third-party MCP proxy/tracer I found has 0-4 stars: [mcp-scope](https://github.com/srujanchidarla/mcp-scope) (0), [mcpobservatory](https://github.com/vnmoorthy/mcpobservatory) (4), [mcp-observer/mcpscope](https://github.com/td-02/mcp-observer) (4), [mcp-devtools](https://github.com/adityachilka1/mcp-devtools) (1), [mcp-lens by 1nc0gn30](https://github.com/1nc0gn30/mcp-lens) (0), [mcp-lens by GandalFran](https://github.com/GandalFran/mcp-lens) (0). Many near-identical implementations exist; none has won the category.
4. **The unmet needs cluster in six areas:** multi-server fleet visibility (not one server at a time), spec-2026-07-28 correctness, auth-aware inspection, token/cost attribution per server and tool, replay/diff/CI fixtures, and OpenTelemetry-native export. Individual tools each cover one or two; nobody covers the set.
5. **The name "mcp-lens" is not available in any practical sense.** Six or more GitHub projects use it, and an npm package literally called `mcp-lens` already exists as an "Observability and instrumentation layer for the Model Context Protocol" ([npm registry](https://registry.npmjs.org/mcp-lens)). That is a same-name, same-category collision. "mcpcap" is also taken on GitHub and PyPI; "mcp-scope" is taken on GitHub. crates.io is free for all three names today.
6. **Recommendation:** rename (crates.io namespace is the one clean asset), and differentiate on being the MCP-native, spec-current, multi-server observability + replay plane with OTel export and per-tool cost accounting - not another single-server proxy UI.

---

## Ecosystem state (December 2026)

### Specification

- **Current version: `2026-07-28`** ([specification](https://modelcontextprotocol.io/specification/latest); [release post](https://blog.modelcontextprotocol.io/posts/2026-07-28/)). Highlights from the release post:
  - Stateless protocol core: `initialize`/`initialized` handshake and `Mcp-Session-Id` retired (SEP-2575, SEP-2567). Every request is self-describing via `_meta`; optional `server/discover` RPC.
  - `Mcp-Method` and `Mcp-Name` HTTP headers, so gateways/WAFs can route and meter without parsing JSON bodies (SEP-2243).
  - MRTR replaces server-initiated `elicitation/create`, `sampling/createMessage` and `roots/list` (SEP-2322): server returns `resultType: "input_required"`, client retries with `inputResponses`.
  - List results carry `ttlMs` and `cacheScope` (SEP-2549).
  - Auth: RFC 9207 issuer validation, `application_type` in DCR, issuer-bound credentials; DCR formally deprecated in favour of Client ID Metadata Documents (CIMD).
  - Extensions framework: Tasks (`io.modelcontextprotocol/tasks`), MCP Apps, Enterprise Managed Authorization (EMA).
  - **Deprecations:** Roots, Sampling and Logging (SEP-2577), plus legacy HTTP+SSE transport, with a 12-month minimum window (eligible for removal on/after 28 July 2027).
- **Transports:** stdio (local) and Streamable HTTP (remote). HTTP+SSE is deprecated but still widely deployed - 1,077 active registry servers still offered an SSE endpoint on 21 Oct 2026 ([Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)).
- **SDK tiers:** six of ten official SDKs were Tier 1 on 21 Oct 2026 (TypeScript, Python, C#, Go, Rust, Ruby) ([MCP SDK tiers](https://modelcontextprotocol.io/community/sdk-tiers)). The Rust SDK supported 2026-07-28 in beta at release time ([MCP blog](https://blog.modelcontextprotocol.io/posts/2026-07-28/)).
- **OpenTelemetry semantic conventions for MCP exist** but are at **Development** status ([semconv-genai mcp.md](https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/mcp.md)). They define client and server spans (`{mcp.method.name} {gen_ai.tool.name}`), metrics (`mcp.client.operation.duration`, `mcp.server.operation.duration`, session duration), and context propagation via `params._meta` (`traceparent`, `tracestate`, `baggage`, per [SEP-414](https://modelcontextprotocol.io/community/seps/414-request-meta)). This is the interoperability standard any serious tool should emit.

### Adoption and size

| Signal | Value | Date | Source |
|---|---|---|---|
| Active servers, official MCP Registry | 47,267 (47,879 names, 166,511 version records) | 21 Oct 2026 | [Digital Applied, reading registry API](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol) |
| Active servers, official MCP Registry (second estimate) | 64,935 | 15 Nov 2026 | [guptadeepak.com](https://guptadeepak.com/the-complete-guide-to-model-context-protocol-mcp-enterprise-adoption-market-trends-and-implementation-strategies/) - UNVERIFIED: search snippet only, not independently recounted |
| Glama directory listings | 115,336 | 4 Nov 2026 | [MCP Census registry comparison](https://mcpcensus.com/compare/mcp-registries) |
| PulseMCP listings | 21,602 | 4 Nov 2026 | [MCP Census](https://mcpcensus.com/compare/mcp-registries) |
| Smithery | Public directory, now part of Arcade; API/Connect/CLI/proxy URLs shut down 31 Oct 2026 | 4 Nov 2026 | [MCP Census](https://mcpcensus.com/compare/mcp-registries) |
| Docker MCP Catalog | "300+" signed container images | 4 Nov 2026 | [Docker docs](https://docs.docker.com/ai/mcp-catalog-and-toolkit/catalog/) |
| GitHub MCP Registry | ~770 servers | 2026 | [Hedwig AI comparison](https://hedwigai.com/blog/mcp-registries) - UNVERIFIED third-party count |
| npm downloads, TypeScript SDK | 231.9M in Sept 2026 (31.3M a year earlier) | Sept 2026 | [Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol) |
| PyPI downloads, Python SDK | 260.8M in 30 days to 20 Oct 2026 | Oct 2026 | [Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol) |
| Tier 1 SDK downloads | "close to half-a-billion" per month | Jul 2026 | [MCP blog](https://blog.modelcontextprotocol.io/posts/2026-07-28/) |
| MCP-related CVE records (NVD) | 382 to 21 Oct 2026 (79 Critical, 161 High) | Oct 2026 | [Digital Applied reading NVD](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol) |
| Enterprise production use | 45% of large software companies (26% limited, 19% broad); 41% across 3 industries | Dec 2025 survey | [Stacklok survey via Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol) |

**Governance:** Anthropic donated MCP to the Agentic AI Foundation (AAIF), a Linux Foundation directed fund, on 9 Dec 2025; AAIF listed 286 member organisations on 21 Oct 2026 ([Linux Foundation press release](https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation); [Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)).

**Clients:** ChatGPT, Claude, Cursor, Gemini, Microsoft Copilot, VS Code and Codex all speak MCP ([Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)). On the registry side, 66% of active servers listed a remote endpoint on 21 Oct 2026, and 99% of packaged local servers use stdio - i.e. both stdio and Streamable HTTP matter for a proxy.

**Why this matters for mcp-lens:** the protocol is big enough to support a real tool, but the 2026-07-28 breaking changes reset the field. Tools pinned to 2025-06-18 (e.g. mcpobservatory, per its README) are already stale.

---

## Competitor matrix

Star counts are GitHub API reads on 14 Dec 2026. "Gaps" are based on each project's own README/roadmap and are noted where claimed.

### 1. Inspection, debugging and testing

| Tool | URL | Stars | What it does | What it lacks / limits |
|---|---|---|---|---|
| **MCP Inspector (official)** | https://github.com/modelcontextprotocol/inspector | **11,500** (1.6k forks) | Web, CLI, TUI and experimental `mcpdo` connection CLI; OAuth; secrets in OS keychain; test servers; deterministic testing tools. v2 is actively developed and follows the 2026-07-28 spec. | Interactive/manual by design; no passive capture of arbitrary host traffic; no long-term analytics, replay/diff or cost attribution. Official scope is testing, not observability. |
| **MCPJam Inspector** | https://github.com/MCPJam/inspector | **2,381** (332 forks) | Testing and evaluation platform: chat/inspect/debug MCP servers and apps, 18 client configurations, 170+ models, evals. | Eval/testing focus; not a traffic recorder or fleet monitor. |
| **mcp-devtools** | https://github.com/adityachilka1/mcp-devtools | **1** | "Chrome DevTools for MCP": proxy + browser UI, timeline, per-tool latency histograms, token attribution, replay with diff, time-travel, record/replay `.mcptrace`, profile/summary/cost/bench/call modes, CI cost gate. | Tiny adoption. OTel export only on roadmap. No fleet dashboard or alerting. |
| **MCP Observatory (`mcpobs`)** | https://github.com/vnmoorthy/mcpobservatory | **4** | Rust single binary; local-first proxy for stdio/HTTP/SSE; SQLite trace store; timeline, replay, diff, key-name redaction; no telemetry. | README says pinned to spec **2025-06-18**. No team/hosted features yet. 4 stars. |
| **mcp-observer / `mcpscope`** | https://github.com/td-02/mcp-observer | **4** | Go proxy + dashboard + SQLite; workspace/env scoping; budgets; alert rules to Slack/PagerDuty; Go/TS ingest SDKs; schema snapshot/diff; CI replay with latency gates; Prometheus metrics. | Small adoption. Binary is named `mcpscope`, which collides with mcp-scope. No public star traction. |
| **mcp-scope** | https://github.com/srujanchidarla/mcp-scope | **0** | TypeScript stdio proxy with live browser timeline, request/response pairing, MRTR linking, progress linking, per-tool stats, stderr capture, JSONL export, replay with diff, recording viewer. | **stdio only** (HTTP/SSE on roadmap); one UI per server; no combined dashboard. Zero stars. |
| **mcp-lens (1nc0gn30)** | https://github.com/1nc0gn30/mcp-lens | **0** | Python zero-dependency stdio/SSE sniffer, BPE token-weight schema auditor, schema minifier, web cockpit, replay, braille TUI, 6-tool stdio MCP server. | Python, 0 stars, no HTTP remote support mentioned beyond SSE, no fleet view. Same name as this project. |
| **mcp-lens (GandalFran)** | https://github.com/GandalFran/mcp-lens | **0** | npm-published TS instrumentation middleware for MCP SDK servers/clients; processor pipeline (redaction, truncation, error classification); adapters (console, NDJSON, custom Datadog/Loki examples). | Library, not a proxy/UI. 34 npm downloads in the last month. Same name as this project. |
| **mcp-lens (golovatskygroup)** | https://github.com/golovatskygroup/mcp-lens | **4** | Go MCP proxy that reduces tool overload with meta-tools (one `query` tool over many upstream tools). | Context reduction, not observability. Same name. |
| **mcp-lens (caridy)** | https://github.com/caridy/mcp-lens | **0** | Library giving MCP servers agent-composed views (`@mcp-lens/server`). | Not observability. Same name. |
| **mcpkit** | https://github.com/AbdlrahmanSaberAbdo/mcpkit | UNVERIFIED (not fetched) | MCP developer toolkit; `proxy` emits NDJSON traces or forwards to inspector over WebSocket. | Niche; docs thin in search results. |
| **mcp-doctor** | https://dev.to/member_1ae7790c/i-built-mcp-doctor-a-free-cli-web-tool-that-debugs-your-mcp-servers-in-seconds-2h6g | n/a (article) | CLI + web tool that validates MCP configs: `mcpServers` typos, missing command/args/url, env issues. | Config linting only; no traffic capture. |

### 2. Proxies, gateways and config managers (adjacent)

| Tool | URL | Stars | What it does | What it lacks / limits |
|---|---|---|---|---|
| **mcp-proxy (sparfenyuk)** | https://github.com/sparfenyuk/mcp-proxy | **2,861** (300 forks) | Transport bridge: stdio ↔ SSE/Streamable HTTP; OAuth client credentials support. | Plumbing only; no recording, UI, analytics or replay. Had a Host/Origin validation advisory (GHSA-8grc-q47q-7v3r). |
| **Docker MCP Gateway** | https://github.com/docker/mcp-gateway | **1,671** (312 forks) | Runs MCP servers in isolated containers; catalog integration; "built-in logging and call-tracing capabilities" per Docker docs. | Gateway/security focus; not a developer-facing trace explorer or replay tool. |
| **mcp-hub (ravitemer)** | https://github.com/ravitemer/mcp-hub | **531** (64 forks) | Central manager for MCP servers: REST API + web UI, dynamic server management and monitoring; Neovim companion has 1,795 stars. | Config/management focus; not deep traffic observability. Last push Oct 2025 per API. |
| **mcp-hub (endorfin)** | https://github.com/endorfin/mcp-hub | **1** | Local hub: one endpoint for all clients, keychain secrets, OAuth, tool approval with poisoning scanner, compact mode (~300 vs ~60,000 tokens), profiles, inspector, call log and stats. | 1 star. Feature-rich but unknown. |
| **mcpm.sh** | https://mcpm.sh | not measured | CLI package manager and registry for MCP servers: profiles, global config, client integration. | Management, not observability. |
| **JanuScope** | https://github.com/giancarloerra/JanuScope | **33** | Local-first MCP policy proxy: tool blocking, SQL mutation gate, PII redaction, audit, rate limit, OTel, vault secrets, first-use quarantine, schema pre-injection. | Security/policy focus; AGPL or commercial; not a trace/replay devtool. |
| **Context Mode** | https://github.com/mksglu/context-mode | **40,052** (2,832 forks) | Free local plugin for 11 coding agents that keeps tool output out of context via sandbox + SQLite FTS5; "99% fewer bytes in context"; zero telemetry. | Solves context bloat, not observability. It is the clearest proof of which pain point attracts stars. |
| **mcpcap** | https://github.com/mcpcap/mcpcap | **54** | MCP server for PCAP analysis (DNS, DHCP, ICMP, TCP, SIP, capinfos). | Network packet analysis, not MCP traffic. Occupies the name. |

### 3. Commercial / platform observability

| Vendor | URL | MCP-related capability | Relevance to mcp-lens |
|---|---|---|---|
| **Sentry** | https://sentry.io/resources/mcp-observability/ | Instruments MCP servers with the Sentry SDK; each tool call becomes a span with inputs, outputs, duration, errors, linked to agent/LLM traces. Available on all plans including free Developer. | Direct: production MCP observability inside an existing APM. But it requires SDK instrumentation, not a transparent local proxy, and has no MCP-native replay/fixture workflow. |
| **Datadog** | https://docs.datadoghq.com/llm_observability/guide/monitor_mcp_client | Agent/LLM Observability can auto-instrument official MCP Python and JS SDK clients (plus manual instrumentation); MCP client session, tool-list and tool spans. Billing counts LLM spans. Datadog also ships its own MCP server for querying Datadog data (https://github.com/datadog-labs/mcp-server). | Direct: the biggest APM vendor already traces MCP clients. Gap: no local pcap-style traffic recorder with replay. |
| **Langfuse** | https://langfuse.com/ | Open-source LLM engineering platform (tracing, evals, prompt management). Documents an "MCP server SDK & API" surface for working with Langfuse data. | Adjacent: agent-level tracing; MCP-specific traffic depth is thin. |
| **Braintrust** | https://www.braintrust.dev/articles/best-mcp-testing-tools-agent-evals-2026 | Eval-first observability; publishes an MCP testing-tools comparison (Braintrust, MCPJam, mcp-eval, DeepEval, MCP Inspector). | Adjacent/competitive for the testing use case. |
| **Arize / Phoenix** | https://arize.com/docs/phoenix/integrations/developer-tools/coding-agents | OTel/OpenInference-based LLM observability; Phoenix ships a remote MCP server so coding agents can read Phoenix data. | Adjacent: data access via MCP plus generic agent tracing, not MCP wire inspection. |
| **Helicone** | https://helicone.ai | LLM gateway/observability with an MCP server to query observability data. | Adjacent. UNVERIFIED: a third-party post claims Helicone has been in maintenance mode since March 2026 (https://agnost.ai/blog/datadog-llm-observability-alternatives). |
| **Lunary** | https://lunary.ai/integrations/mcp | LLM observability with a public **Docs MCP** server. Their comparison page states: "Does MCP support mean automatic tool tracing? No. Data access, documentation retrieval and runtime instrumentation are separate capabilities." (https://lunary.ai/helicone-vs-lunary) | Their own framing confirms the gap: most vendors' "MCP support" is data access, not traffic observability. |
| **OpenTelemetry (MCP semconv)** | https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/mcp.md | Standard span/metric/attribute definitions for MCP client and server instrumentation; Development status. | Not a competitor: the interoperability target. Emitting these makes mcp-lens pluggable into Sentry/Datadog/Grafana/Arize. |

**HarnessKit:** no distinct MCP observability product named "HarnessKit" surfaced in searches. The closest hits were Harness.io's official MCP server (https://github.com/harness/mcp-server) and DeepSeek Harness MCP packages. **UNVERIFIED** - the name may refer to something not indexed.

### Summary of the competitive picture

- **Strong incumbents** exist for interactive inspection (MCP Inspector, 11.5k) and eval/testing (MCPJam, 2.4k).
- **The dedicated MCP traffic-observability category has no winner.** The median project is a solo-maintainer proxy UI with 0-4 stars. Several (mcp-scope, mcpobservatory, mcp-observer, mcp-devtools, 1nc0gn30/mcp-lens) implement overlapping subsets of the same idea.
- **Commercial APM vendors are entering from the top** (Sentry, Datadog) with SDK-based tracing, not local traffic capture.
- **The standards layer is still unclaimed**: OTel MCP semconv is Development-status and few OSS tools emit it.

---

## Validated pain points

### 1. You cannot see what was actually sent over the wire

- mcp-scope's README opens with: "When an agent's tool call goes wrong, you usually can't see what was actually sent. Was the tool called at all? With what arguments? Did the server error, or return `isError`? Did it time out?" ([README](https://github.com/srujanchidarla/mcp-scope)).
- mcpobs: "Today you find out by adding `print` statements to the MCP server, restarting the client, hoping the bug repeats." ([README](https://github.com/vnmoorthy/mcpobservatory)).
- dev.to: "Connection debugging is the most common pain point for MCP developers, and it's unnecessarily painful because most of us do it inside a chat client where observability is [poor]" ([dev.to](https://dev.to/jaypee_2de6db397980219fcd/how-to-debug-mcp-server-connection-issues-in-60-seconds-18bd)); "Your MCP server won't connect — and the client won't tell you why" ([dev.to](https://dev.to/kamalmosadegh/your-mcp-server-wont-connect-and-the-client-wont-tell-you-why-5bb6)).
- Reddit r/mcp: "What's the most frustrating part of building MCP servers? Sharing what I found" ([link](https://reddit.com/r/mcp/comments/1su57sd/whats_the_most_frustrating_part_of_building_mcp)); "Do we have any alternatives for debugMCP to debug code without using vscode or any editor?" ([link](https://reddit.com/r/mcp/comments/1w5fsvf/do_we_have_any_alternatives_for_debugmcp_to_debug)). Reaction counts not captured (Reddit blocked automated fetch).

### 2. Config sprawl across clients

- endorfin/mcp-hub: "Every MCP client keeps its own list of servers. Add a server and you edit four config files; rotate a token and you hunt it down in all of them, usually in plain text." ([README](https://github.com/endorfin/mcp-hub)).
- Reddit: "13 MCP servers put 392 tool definitions in my context before I even ask a question ... the thing driving me nuts was config. Every server I added, I was pasting the same JSON into each client by hand, forgetting one, then debugging why a tool wasn't showing up" ([link](https://reddit.com/r/mcp/comments/1ulun87/13_mcp_servers_put_392_tool_definitions_in_my)).
- dev.to: "mcpServers key typos (yes, this is the #1 bug I see)" ([mcp-doctor post](https://dev.to/member_1ae7790c/i-built-mcp-doctor-a-free-cli-web-tool-that-debugs-your-mcp-servers-in-seconds-2h6g)); "every client keeps their server lists in different places, under different keys" ([dev.to](https://dev.to/kamalmosadegh/your-mcp-server-wont-connect-and-the-client-wont-tell-you-why-5bb6)).

### 3. Token bloat and context cost

- Reddit: "255 MCP tools, 39,964 tokens of JSON schemas, 31 percent of a 128K window gone" ([tare-mcp](https://reddit.com/r/mcp/comments/1tl326y/taremcp_see_how_much_context_your_mcp_tools_are)).
- Reddit: "Tool descriptions are the hidden context killer. Some servers have 500+ token descriptions per tool. With 20 tools, that's 10K tokens gone before your first [prompt]" ([mcp-checkup](https://reddit.com/r/mcp/comments/1s80ko2/mcpcheckup_an_mcp_server_that_analyzes_your_mcp)).
- Reddit: "58 MCP servers, 680+ tools: how I avoid tool sprawl" ([link](https://reddit.com/r/mcp/comments/1skpbwy/58_mcp_servers_680_tools_how_i_avoid_tool_sprawl)).
- Market evidence: Context Mode reached **40,052 stars** on exactly this pain ([GitHub](https://github.com/mksglu/context-mode)); mcp-hub's compact mode claims ~300 vs ~60,000 tokens with 200 tools ([README](https://github.com/endorfin/mcp-hub)).
- HN discussion "MCP is dead; long live MCP" (https://news.ycombinator.com/item?id=47380270) is largely about context cost vs CLI. Point count not captured: **UNVERIFIED**. A comment there argues "MCP loads all tools immediately. CLI does not" (https://news.ycombinator.com/item?id=47380270).

### 4. Auth / OAuth friction

- The MCP maintainers themselves: "From our discussions with implementers for the past year, authorization is where implementers spend most of their integration time." ([MCP blog](https://blog.modelcontextprotocol.io/posts/2026-07-28/)).
- MCP Inspector issues: automatic OAuth discovery hitting Inspector's own proxy (https://github.com/modelcontextprotocol/inspector/issues/1802 - **2 👍**, closed as not planned, v1-deprecated label); OAuth discovery failing for servers not at domain root (https://github.com/modelcontextprotocol/inspector/issues/2110 - **0 reactions**, closed completed); "Latest version of Inspector does not work with auth" (https://github.com/modelcontextprotocol/inspector/issues/254 - reaction count not fetched); per-server settings/OAuth credentials persistence (https://github.com/modelcontextprotocol/inspector/issues/1352 - **0 reactions**, closed).
- mcp-use Inspector: pre-registered OAuth client IDs not passed through (https://github.com/mcp-use/mcp-use/issues/1055 - **1 ❤️**, closed).
- Stacklok survey: security concerns cited by 64% of large software companies as an adoption obstacle ([Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)).

### 5. Schema drift, rug pulls and suspicious servers

- dev.to: "Hardening MCP Servers Against Hangs and Schema Rug-Pulls" ([link](https://dev.to/b2_brands_e749bb8ab3ddac6/hardening-mcp-servers-against-hangs-and-schema-rug-pulls-4o37)).
- Research: 40.6% of multi-version servers in the official registry changed what they advertise between versions without notice; 51.1% changed at all; 4.2% moved their remote endpoint to a different host (Kraishan, arXiv 2609.14119, summarised in [Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol); paper: https://arxiv.org/abs/2609.14119).
- Security tooling already reacts: mcp-hub's tool approval + poisoning scanner ([README](https://github.com/endorfin/mcp-hub)); JanuScope's first-use quarantine ([README](https://github.com/giancarloerra/JanuScope)).
- 382 MCP-related CVEs in NVD to Oct 2026, including RCE in MCP Inspector before 0.14.1 (CVE-2025-49596) ([Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol); [NVD](https://nvd.nist.gov/vuln/detail/CVE-2025-49596)).

### 6. Multi-server and cross-session blindness

- Reddit: "How are you watching tool-call health on MCP servers?" ([link](https://reddit.com/r/mcp/comments/1wgg2ah/how_are_you_watching_toolcall_health_on_mcp)) - the question itself is the gap.
- mcp-scope limits: "stdio servers only ... One UI per wrapped server; a combined dashboard is on the roadmap" ([README](https://github.com/srujanchidarla/mcp-scope)).
- mcpobservatory is pinned to an old spec revision and has no fleet view ([README](https://github.com/vnmoorthy/mcpobservatory)).

---

## Name availability

Checked 14 Dec 2026 against public registries.

| Name | GitHub | npm | PyPI | crates.io | Verdict |
|---|---|---|---|---|---|
| **mcp-lens** | **Taken many times**: 1nc0gn30/mcp-lens (0★, traffic inspector), GandalFran/mcp-lens (0★, npm), golovatskygroup/mcp-lens (4★, proxy), caridy/mcp-lens (0★, library), labmimors/dsh-mcp-lens, M8T-Jacob/mcp-lens | **Taken**: `mcp-lens@1.0.0`, published 6 Mar 2026, "Observability and instrumentation layer for the Model Context Protocol", 34 downloads in the last month | Free (404 for `mcp-lens`) | Free (no crate) | **Do not use.** Same name and same category on npm; six-plus GitHub repos; an article already brands one as "MCP Lens: Wireshark for Model Context Protocol Servers" (https://www.developersdigest.tech/blog/mcp-debugging-with-mcp-lens) |
| **mcpcap** | **Taken**: mcpcap/mcpcap (54★), org `mcpcap`, site mcpcap.ai | Free (404 for `mcpcap`) | **Taken**: `mcpcap` 0.10.0 (PCAP-analysis MCP server) | Free (no crate) | **Weak.** Established GitHub org + PyPI package with the same name; different category (PCAP analysis), but the brand is owned elsewhere |
| **mcp-scope** | **Taken**: srujanchidarla/mcp-scope (0★, stdio proxy/tracer); td-02's binary is literally named `mcpscope` | Free (404; the existing project publishes as `@srujanchidarla/mcp-scope` because npm reserves names close to `mcpscope`) | Free (404) | Free (no crate) | **Weak.** Small projects, but the closest one is a direct conceptual competitor |

**Notes:**
- `crates.io` is free for all three names today, which is the only clean namespace.
- The npm `mcp-lens` package is the strongest collision signal: it is an MCP observability middleware, exactly this project's category, with a README covering redaction, adapters, spans and trace IDs.
- Recommend a fresh name before any public repo, crate or npm package is created. The working name should be treated as internal only.

---

## Differentiation opportunities

### Where the gaps are

1. **Multi-server fleet view, not one server at a time.** Inspector is interactive; mcp-scope is one UI per server; mcpobservatory/mcp-observer are single-proxy dashboards. A single local dashboard that shows every MCP server an agent talks to - with per-server and per-tool latency, error rate, token cost and suspicious-behaviour flags - is not offered by any of the 0-4★ tools.
2. **Spec-2026-07-28 correct by construction.** mcp-scope handles MRTR and progress linking; mcpobservatory is pinned to 2025-06-18; many tools predate the stateless core. Being the reference implementation for the new spec (header routing, `input_required` retries, `ttlMs` caching, deprecation warnings for Roots/Sampling/Logging) is a credible technical moat.
3. **OTel MCP-semconv export as a first-class feature.** The semconv exists but is Development-status and most OSS tools don't emit it. OTel export makes the tool plug into Sentry/Datadog/Grafana/Arize rather than compete with them.
4. **Token/cost attribution that is honest.** Context bloat is the star-magnet pain (Context Mode: 40k★). Estimate tokens per server/tool/session with explicit confidence and model-specific pricing, and show where the context budget goes. Only mcp-devtools and 1nc0gn30/mcp-lens touch this today.
5. **Replay, diff and CI fixtures as a product, not a flag.** mcp-devtools and mcp-observer support this partially; mcp-scope has replay. A canonical `.mcptrace`/JSONL format plus a `replay --fail-on-error --max-latency-ms` CI gate would give teams regression testing for free.
6. **Auth-aware inspection.** OAuth 2.1 discovery, PKCE, pre-registered clients, CIMD and resource indicators are where implementers lose time (per the MCP maintainers). A proxy that records the auth dance and explains failures would be unique. Inspector's OAuth issues (1802, 2110, 254) show the demand.
7. **Rust single binary, local-first, no telemetry.** mcpobservatory already is Rust; the differentiator is doing it with a complete feature set, cross-platform binaries and a credible security posture (a proxy sees secrets - redaction and loopback-only binding are table stakes; MCP Inspector itself had an RCE, CVE-2025-49596).
8. **Behavioural baseline per server/tool.** Schema snapshots + call-pattern baselines + "this tool suddenly changed its description or arguments" alerts. This bridges the crowded security-scanner lane with observability without becoming a scanner.

### What made comparable devtools win attention (evidence)

- **Context Mode (40,052★):** solves one universal, measurable pain (context bytes), works across 11 agents, one-command install, free/local, zero telemetry, aggressive README with a number ("99% fewer bytes") ([GitHub](https://github.com/mksglu/context-mode)).
- **MCP Inspector (11.5k★):** official, zero-friction `npx`, web UI plus CLI/TUI, and it tracks the spec ([GitHub](https://github.com/modelcontextprotocol/inspector)).
- **MCPJam (2,381★):** testing/evals across many models and client configs - breadth of compatibility rather than depth of a single feature ([GitHub](https://github.com/MCPJam/inspector)).
- **mcp-proxy (2,861★):** solves a boring, universal plumbing problem (transport bridging) with a tiny install ([GitHub](https://github.com/sparfenyuk/mcp-proxy)).
- Pattern: **one sharp universal pain + trivial install + broad client compatibility + a number in the README** beats feature breadth. The many 0-4★ MCP tracers are feature-rich but none has a sharp, one-sentence reason to exist.

### Launch channels

- **Hacker News:** Show HN / Launch HN is the standard launch surface for devtools; MCP threads routinely hit the front page (e.g. "MCP is dead; long live MCP" https://news.ycombinator.com/item?id=47380270; "I still prefer MCP over skills" https://news.ycombinator.com/item?id=47712718; "New MCP Roadmap" https://news.ycombinator.com/item?id=49399591). Point counts for those threads: **UNVERIFIED** (not captured).
- **Reddit r/mcp:** the main practitioner venue; the pain-point threads above are all from there.
- **X/Twitter and LinkedIn:** used by MCP maintainers and vendor teams; the MCP blog itself links to LinkedIn.
- **Awesome lists:** punkpeye/awesome-mcp-servers has **99,173 stars** (22,643 forks) as of 14 Dec 2026 (https://github.com/punkpeye/awesome-mcp-servers) - a listing there is a major discovery channel. MCP Census counted 2,811 servers listed in awesome-mcp-servers on 4 Nov 2026 (https://mcpcensus.com/compare/mcp-registries).
- **Directories:** Glama, PulseMCP, mcp.so, the official registry (publish metadata there; it feeds aggregators). Docker MCP Catalog for signed images.
- **Dev.to / blogs:** the MCP debugging posts above show a healthy long-tail SEO channel.
- **MCP Discord / GitHub Discussions:** where server authors actually hang out (the MCP project Discord had 2,900+ contributors in Nov 2025 per [Digital Applied](https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol)).

---

## Risks

1. **Name and brand collision (high).** `mcp-lens` is already an npm package in the same category, plus six-plus GitHub projects and a published "MCP Lens" article. Launching under this name invites confusion, SEO loss and possible trademark friction. Mitigate by renaming now; keep `mcp-lens` only as an internal codename.
2. **Crowded low-traction lane (high).** Many solo projects implement the same proxy/trace/replay idea; differentiation must be legible in one sentence or the project becomes another 4★ repo. The category has no winner, but it also has no proven demand at scale.
3. **The official Inspector keeps absorbing features (medium-high).** With 11.5k stars, an official maintainer team and a v2 roadmap to Feb 2027, Inspector can add logging, multi-server and replay features. Compete on what an official testing tool will not do: passive capture, long-term analytics, fleet dashboards, OTel export, cost attribution.
4. **Commercial APM vendors move down-stack (medium-high).** Sentry and Datadog already trace MCP clients/servers inside their platforms. If they add a local proxy/recorder, the OSS tool's value shifts to local-first privacy, open formats and CI workflows.
5. **Spec churn (medium-high).** 2026-07-28 broke sessions and server-initiated requests; another breaking revision is likely. Tools pinned to old revisions (as several competitors are) age badly. Budget for continuous spec tracking, and use the deprecation policy (12 months) to plan.
  - Also note the ecosystem is split: 1,077 registry servers still offered deprecated SSE on 21 Oct 2026, so a proxy must handle legacy and modern traffic simultaneously.
6. **Trust and security (high).** A proxy sees prompts, file contents, API keys and OAuth tokens. Any leak would be fatal. Requirements: loopback-only binding with Host/Origin checks (as mcp-scope, mcp-lens, mcp-hub do), redaction by default, no telemetry, signed binaries, a security policy, and a public threat model. The Inspector's own RCE (CVE-2025-49596) is the cautionary tale.
7. **Token/cost estimates can be wrong (medium).** Model-specific tokenizers change; a wrong cost number destroys credibility. Label estimates as estimates, allow custom pricing files (as mcp-devtools does), and show the basis.
8. **Monetisation is unproven (medium).** Developers expect local debug tools to be free. Open-core with a hosted/team tier (mcpobservatory's roadmap is exactly "hosted version with team sharing, alerts, and production tracing") is the common path but competes with Langfuse/Sentry/Datadog's free tiers.
9. **Rust SDK maturity (low-medium).** The Rust MCP SDK was still beta for 2026-07-28 at release (https://blog.modelcontextprotocol.io/posts/2026-07-28/). Building a Rust MCP-native tool means tracking an evolving SDK, though a proxy can also stay transport-agnostic and parse JSON-RPC itself.
10. **Reddit/HN attention is volatile (low-medium).** Star spikes do not equal durable adoption; Context Mode and Inspector won on utility plus distribution. Plan for sustained docs, integrations and releases rather than a single launch.

---

## Appendix: sources index

**Spec and standards**
- https://modelcontextprotocol.io/specification/latest
- https://blog.modelcontextprotocol.io/posts/2026-07-28/
- https://modelcontextprotocol.io/community/sdk-tiers
- https://modelcontextprotocol.io/community/seps/414-request-meta
- https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/mcp.md
- https://opentelemetry.io/docs/specs/semconv/gen-ai/mcp/

**Ecosystem data**
- https://www.digitalapplied.com/blog/mcp-adoption-statistics-2026-model-context-protocol
- https://mcpcensus.com/compare/mcp-registries
- https://guptadeepak.com/the-complete-guide-to-model-context-protocol-mcp-enterprise-adoption-market-trends-and-implementation-strategies/ (UNVERIFIED count)
- https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation
- https://docs.docker.com/ai/mcp-catalog-and-toolkit/catalog/
- https://hedwigai.com/blog/mcp-registries (UNVERIFIED counts)

**Repos and packages (counts read 14 Dec 2026)**
- https://github.com/modelcontextprotocol/inspector (11.5k)
- https://github.com/MCPJam/inspector (2,381)
- https://github.com/mksglu/context-mode (40,052)
- https://github.com/sparfenyuk/mcp-proxy (2,861)
- https://github.com/docker/mcp-gateway (1,671)
- https://github.com/ravitemer/mcp-hub (531)
- https://github.com/endorfin/mcp-hub (1)
- https://github.com/mcpcap/mcpcap (54)
- https://github.com/giancarloerra/JanuScope (33)
- https://github.com/vnmoorthy/mcpobservatory (4)
- https://github.com/td-02/mcp-observer (4)
- https://github.com/golovatskygroup/mcp-lens (4)
- https://github.com/adityachilka1/mcp-devtools (1)
- https://github.com/srujanchidarla/mcp-scope (0)
- https://github.com/1nc0gn30/mcp-lens (0)
- https://github.com/GandalFran/mcp-lens (0)
- https://github.com/caridy/mcp-lens (0)
- https://github.com/punkpeye/awesome-mcp-servers (99,173)
- https://registry.npmjs.org/mcp-lens (taken; 34 downloads last month)
- https://pypi.org/project/mcpcap/ (taken)
- https://crates.io (all three names free)

**Commercial**
- https://sentry.io/resources/mcp-observability/
- https://docs.datadoghq.com/llm_observability/guide/monitor_mcp_client
- https://github.com/datadog-labs/mcp-server
- https://langfuse.com/
- https://www.braintrust.dev/articles/best-mcp-testing-tools-agent-evals-2026
- https://arize.com/docs/phoenix/integrations/developer-tools/coding-agents
- https://lunary.ai/integrations/mcp
- https://lunary.ai/helicone-vs-lunary
- https://helicone.ai
- https://agnost.ai/blog/datadog-llm-observability-alternatives (maintenance-mode claim; UNVERIFIED)

**Pain evidence**
- https://reddit.com/r/mcp/comments/1ulun87/13_mcp_servers_put_392_tool_definitions_in_my
- https://reddit.com/r/mcp/comments/1tl326y/taremcp_see_how_much_context_your_mcp_tools_are
- https://reddit.com/r/mcp/comments/1s80ko2/mcpcheckup_an_mcp_server_that_analyzes_your_mcp
- https://reddit.com/r/mcp/comments/1skpbwy/58_mcp_servers_680_tools_how_i_avoid_tool_sprawl
- https://reddit.com/r/mcp/comments/1su57sd/whats_the_most_frustrating_part_of_building_mcp
- https://reddit.com/r/mcp/comments/1w5fsvf/do_we_have_any_alternatives_for_debugmcp_to_debug
- https://reddit.com/r/mcp/comments/1wgg2ah/how_are_you_watching_toolcall_health_on_mcp
- https://news.ycombinator.com/item?id=47380270
- https://news.ycombinator.com/item?id=47712718
- https://news.ycombinator.com/item?id=49399591
- https://news.ycombinator.com/item?id=49779329
- https://dev.to/jaypee_2de6db397980219fcd/how-to-debug-mcp-server-connection-issues-in-60-seconds-18bd
- https://dev.to/kamalmosadegh/your-mcp-server-wont-connect-and-the-client-wont-tell-you-why-5bb6
- https://dev.to/b2_brands_e749bb8ab3ddac6/hardening-mcp-servers-against-hangs-and-schema-rug-pulls-4o37
- https://github.com/modelcontextprotocol/inspector/issues/1802 (2 👍)
- https://github.com/modelcontextprotocol/inspector/issues/2110 (0 reactions)
- https://github.com/modelcontextprotocol/inspector/issues/1352 (0 reactions)
- https://github.com/modelcontextprotocol/inspector/issues/254
- https://github.com/mcp-use/mcp-use/issues/1055 (1 ❤️)
