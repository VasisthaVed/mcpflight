# Industry messaging research: MCP, agent tooling, agent security, agent observability

**Project:** mcp-lens (MCP traffic observability for AI agents)
**Date:** 2026-12-14
**Scope:** Anthropic, OpenAI, Microsoft/GitHub, Google, Docker, Snyk, Cisco, NVIDIA, Cursor, Zed, JetBrains, Windsurf (Devin Desktop), LiveKit, Deepgram, Cloudflare, Vercel.

**Method.** Web search plus direct fetches of primary pages (official docs, spec sites, engineering blogs, GitHub repos). Approximately a dozen pages were fetched directly; the rest were read through the search index's rendering of the official page. Quotes are reproduced as rendered and may differ from the source in whitespace or link formatting. Items I could not confirm against a primary source are prefixed `UNVERIFIED:`.

**Bottom line up front.** MCP has won as the tool-connection standard, and the ecosystem has moved from "does it support MCP?" to "how do we govern, secure, and observe it?". Security is being addressed at three layers (protocol hardening, pre-install scanning, runtime gateways). Observability is converging on OpenTelemetry MCP semantic conventions, but MCP itself still lacks a standard way to return server-side execution telemetry, and MCP's own Logging utility was deprecated in the 2026-07-28 spec. That is the gap mcp-lens is positioned for.

---

## 1. Executive summary

1. **MCP is now neutral infrastructure, not an Anthropic product.** Anthropic donated MCP to the Agentic AI Foundation (AAIF), a Linux Foundation directed fund, on 2025-12-09, co-founded by Anthropic, Block and OpenAI, with Google, Microsoft, AWS, Cloudflare and Bloomberg supporting. The project is now governed by MCP maintainers under an open governance model, with 2,500+ contributors by its second birthday (2026-11-24).

2. **The protocol matured into production infrastructure in 2026.** The `2026-07-28` spec made MCP stateless at the core, moved method/tool names into HTTP headers (`Mcp-Method`, `Mcp-Name`) for gateway routing, formalized an extensions framework (MCP Apps, Tasks, Enterprise Managed Authorization), and hardened OAuth (RFC 9207 issuer validation, CIMD replacing Dynamic Client Registration). Skills over MCP followed in November 2026. MCP's SDKs are at "close to half-a-billion downloads a month" (MCP blog, 2026-07-28).

3. **Every major client now treats MCP as a first-class capability.** Claude Code, Codex, ChatGPT, VS Code/Copilot, Gemini CLI, Cursor, Zed, JetBrains AI Assistant/Junie, Windsurf/Cascade, LiveKit Agents and Deepgram's CLI all ship MCP clients. The differences are in approval UX, tool limits, auth support, and how much telemetry they expose.

4. **Security has split into three markets.** (a) Protocol-level hardening (MCP security best practices: token passthrough, confused deputy, SSRF, session hijacking, scope minimization). (b) Pre-install/supply-chain scanning (Snyk Agent Scan, Cisco MCP Scanner, Docker supply-chain checks, registry allowlists). (c) Runtime enforcement (Cisco AI Defense, NVIDIA/Red Hat NeMo Guardrails at the MCP gateway, Google Model Armor, Vercel Firewall, Cloudflare One MCP portals). The market is loudest about (b), but enterprises need (c).

5. **Observability is standardizing on OpenTelemetry MCP semantic conventions.** OTel defines MCP client/server spans (`tools/call <tool>` naming), four duration histograms, and trace-context propagation through MCP `params._meta` (`traceparent`, `tracestate`, `baggage`, per SEP-414). Vercel, Google Cloud Trace, LangSmith, Datadog, Sentry, Langfuse, Arize and others consume or emit these spans.

6. **But the MCP protocol itself has an observability hole.** MCP's Logging utility is deprecated in `2026-07-28` ("New implementations shouldn't adopt them"). There is no standardized in-band server execution telemetry; SEP-2448 (Server Execution Telemetry via `_meta.otel`) is still a proposal (opened March 2026, discussed July 2026). OTel MCP conventions are marked **Development** stability. SDK coverage is uneven.

7. **Agent harnesses expose only part of the picture.** Claude Code exports rich OTel spans (interaction → llm_request → tool → tool.execution) and propagates `traceparent` on HTTP MCP requests, but explicitly does *not* pass `OTEL_*` env vars to MCP server subprocesses. Codex is an MCP client but removed its own MCP server in favor of a non-MCP app server. Each editor has its own approval model and config format.

8. **Tool overload is a named product problem.** Anthropic (Tool Search Tool), Cloudflare (Code Mode), Cursor (tool toggles), Windsurf (100-tool cap) and Zed (profiles) all independently arrived at "too many tools degrades the agent." The industry answer is progressive disclosure / code execution, which changes what observability must capture (code-mediated calls, not one span per tool).

9. **Auth is where implementers spend the most time.** MCP maintainers say so explicitly. Enterprise-Managed Authorization (EMA), CIMD, OAuth 2.0/OIDC alignment with Entra/Okta, and per-user MCP clients (NVIDIA) are the direction. Observability tools will need to represent auth decisions and scope elevation events, not just tool calls.

10. **Implication for mcp-lens:** be the client-agnostic, local-first capture layer for MCP JSON-RPC traffic that normalizes to OTel MCP conventions, redacts content by default, correlates security verdicts with runtime behavior, and works across stdio/SSE/Streamable HTTP and across hosts (Claude Code, Codex, Cursor, VS Code, Gemini CLI, JetBrains, Windsurf, voice agents). Do not compete with gateways; feed them and the OTel backends.

---

## 2. Per-company table

| Company | What they say | What they shipped | Implication for us |
|---|---|---|---|
| **Anthropic** | MCP is a "universal, open standard" replacing fragmented integrations; the future is agents working "across hundreds or thousands of tools"; context efficiency is the bottleneck. | MCP (Nov 2024), donation to AAIF (Dec 2025), Claude Code MCP client, Tool Search Tool / Programmatic Tool Calling / Tool Use Examples, code execution with MCP, Claude Code OTel monitoring with MCP `traceparent` propagation. | Capture the client side of MCP traces; respect content gates (`OTEL_LOG_TOOL_DETAILS`, `OTEL_LOG_TOOL_CONTENT`); fill the gap that Claude Code doesn't pass OTel env to MCP subprocesses. |
| **OpenAI** | MCP is "the standard way to connect Codex to external tools"; approvals are default for remote MCP; agents SDK traces MCP activity. | Responses API `mcp` tool + Secure MCP Tunnel, Codex MCP client (stdio/HTTP, bearer/OAuth/CIMD/DCR, approval policies, admin allowlists), Agents SDK MCP servers + tracing, removed Codex-as-MCP-server (Sept 2026). | Model approval requests and hosted MCP calls as first-class events; support Codex config discovery; note the app-server-is-not-MCP shift. |
| **Microsoft / GitHub** | Registry is the "home base" for discovery; Foundry centralizes "governance, identity, and observability" over MCP. | VS Code MCP client + `@mcp` gallery, GitHub MCP Registry, registry/allowlist policies for Copilot across IDEs, Agent Framework MCP clients + observability, Foundry toolbox MCP endpoint, Microsoft Learn MCP server, Playwright MCP. | Provenance and policy decisions should be span attributes; support registry metadata; align with Agent Framework OTel. |
| **Google** | MCP is agent-to-tool, A2A is agent-to-agent; "MCP gives each agent depth, and A2A gives your system reach." | Gemini CLI MCP client (stdio/SSE/HTTP, OAuth, trust/allowlists), A2A remote subagents, Google Cloud remote MCP servers with IAM, Model Armor scanning, Cloud Monitoring/Trace/Audit Logs, Apigee/Cloud Run MCP publishing. | Map to Google Cloud attribute names (`mcp.method.name`, `gen_ai.tool.name`); record Model Armor verdicts and IAM/auth decisions; support A2A correlation. |
| **Docker** | Gateway is a "secure enforcement point between agents and external tools"; infrastructure should be "transparent, secure, and community-driven." | MCP Catalog (300+ verified containerized servers), MCP Toolkit, open-source MCP Gateway, custom catalogs/profiles, supply-chain signing/SBOM/provenance, secret isolation, OAuth. | Treat gateway logs/metrics as an ingest source; mirror its catalog/profile identities; don't duplicate container isolation. |
| **Snyk** | Agent supply chain needs discovery + scanning + continuous monitoring; mcp-scan can proxy MCP traffic. | Snyk MCP server (CLI scans), Agent Scan (formerly mcp-scan) for MCP servers/skills, 15+ risk classes, background MDM scans to Snyk Evo, Vercel skills.sh submission scanning. | Correlate scanner findings (tool poisoning, toxic flows) with runtime tool calls; reuse their issue taxonomy; offer proxy mode parity with redaction. |
| **Cisco** | Traditional tooling "falls short" for agentic AI; MCP needs contextual/semantic inspection, not just static code scanning. | Open-source MCP Scanner (YARA + LLM judge + AI Defense API), behavioral code scanning, DefenseClaw governance, AI Agent Security Scanner for IDEs, Skill/A2A scanners, runtime MCP enforcement in AI Defense. | Ingest YARA/LLM verdicts as events; differentiate on continuous runtime visibility vs point-in-time scans. |
| **NVIDIA** | MCP is a first-class client/server surface in NeMo Agent Toolkit; guardrails must check tool calls and results; observability logs are themselves a data-exposure risk. | NeMo Agent Toolkit MCP client/server + `mcp_oauth2` provider, NeMo Guardrails tool-call/tool-result rails, agentic security docs, integration with Red Hat Connectivity Link MCP gateway. | Model guardrail allow/block/redact decisions as span events; support per-user MCP client isolation; treat log redaction as a product requirement, not a setting. |
| **Cursor** | MCP connects Agent to external tools; approvals default on; Auto-review routes non-allowlisted tools through a safety classifier. | MCP in editor/CLI/cloud agents, marketplace one-click + OAuth, stdio/SSE/Streamable HTTP, MCP Apps support, `permissions.json` `mcpAllowlist`, per-tool toggles. | Normalize its allowlist/classifier semantics; capture approval latency and denials; support `.cursor/mcp.json` discovery. |
| **Zed** | MCP is the LSP moment for LLM context; supports Tools + Prompts today; ACP lets agents share MCP servers. | MCP client in Agent Panel, per-tool permissions (`mcp:<server>:<tool>`), ACP forwarding, MCP server extensions (deprecating for the official registry). | Track capability gaps (no Sampling/Elicitation) as compatibility flags; support ACP as a capture point. |
| **JetBrains** | IDE is both MCP client and MCP server; admins can preconfigure and restrict servers; local servers run with user permissions. | AI Assistant MCP client, IDE MCP Server since 2025.2, Junie MCP config + OAuth + Installation Assistant (official registry), Air shared MCP, IDE Services/Central admin policy. | Capture both directions (IDE-as-server); support `.junie/mcp/mcp.json`; flag missing token support in Junie configs as a risk. |
| **Windsurf (Devin Desktop)** | MCP "exploded in popularity"; they cap tools because too many degrade agent behavior; enterprise controls matter. | Cascade MCP since Wave 3 (Feb 2025), Cascade Plugins and per-tool toggles (Wave 8), 100-tool cap, registry-based install, admin allowlists/whitelists, OAuth per transport. | Tool-cap and per-tool enablement are observability dimensions; support `.devin/mcp_config.json`; normalize enterprise policy. |
| **LiveKit** | "First-class support" for MCP servers in Agents; voice agents should be built/tested/deployed from coding agents. | `MCPToolset` + `MCPServerHTTP`, `allowed_tools`, headers, per-tool options; LiveKit MCP server + CLI 3.0; docs MCP server; MCP agent recipe. | Voice-specific timing: tool-call latency, timeouts, barge-in during calls; correlate room/session IDs to MCP spans. |
| **Deepgram** | MCP is a developer-tool surface: CLI bridge to docs, runtime tool discovery for its API. | `dg mcp` stdio bridge to hosted docs MCP, `deepgram-mcp` package with runtime tool list, docs MCP endpoint, voice-agent function calling. | Capture voice-agent function calls and tool latency alongside STT/TTS spans; note stdio-only bridge limitation. |
| **Cloudflare** | "We've all been using MCP wrong"; LLMs are better at writing code to call MCP; Code Mode sandbox with bindings and no key leakage. | MCP hosting on Workers/Agents SDK (`createMcpHandler`), OAuth provider, `mcp-remote`, Code Mode, Cloudflare's own MCP server catalog, Cloudflare One MCP portals/secure MCP, Workers stateless support. | Support Workers/Vercel-style OTel export; instrument code-mediated calls; treat MCP portal policy as an event source. |
| **Vercel** | MCP is a "tailored toolkit," not a REST API; Streamable HTTP is the efficient path; observability should read standard OTel spans. | MCP server deployment support + `mcp-handler`, Vercel MCP server (`mcp.vercel.com`, OAuth, Streamable HTTP), MCP Observability dashboard (public beta), Fluid compute for MCP workloads. | Mirror their span attribute requirements (`mcp.method.name`, `gen_ai.tool.name`, `error.type`, client name); support OTLP to Vercel and other backends. |

---

## 3. Company-by-company notes

### 3.1 Protocol owners and frontier labs

#### Anthropic
Anthropic created MCP (David Soria Parra and Justin Spahr-Summers) and open-sourced it on 2024-11-25. Its messaging has consistently framed MCP as an integration standard, not a product feature: it "replac[es] fragmented integrations with a single protocol." In December 2025 it donated the protocol to the AAIF under the Linux Foundation, stating that governance would remain with MCP maintainers and that the project stays "open-source, community-driven and vendor-neutral."

Anthropic's product direction is about **scale and context efficiency**: Tool Search Tool (defer loading tool definitions), Programmatic Tool Calling (tools invoked from code), Tool Use Examples, and code execution with MCP. Internally it reports tool definitions consuming 134K tokens before optimization and a 98.7% token reduction (150K → 2K) from code execution in one example.

For observability, Claude Code exports OTel metrics, log events, and beta traces. Its span hierarchy is `claude_code.interaction` → `claude_code.llm_request` / `claude_code.tool` → `claude_code.tool.blocked_on_user` + `claude_code.tool.execution`. HTTP MCP requests carry `traceparent`. Crucially, **`OTEL_*` env vars are not forwarded to MCP server subprocesses**, so a stdio MCP server cannot inherit the host's telemetry configuration. Tool content is gated behind `OTEL_LOG_TOOL_DETAILS` and `OTEL_LOG_TOOL_CONTENT`, default off.

#### OpenAI
OpenAI co-founded AAIF and treats MCP as a first-class tool surface. In the Responses API, remote MCP servers are declared with `type: "mcp"`, `server_url`, and approval settings; Secure MCP Tunnel connects private servers without public exposure. It explicitly warns that a malicious MCP server can exfiltrate anything in the model context, and approvals are on by default.

Codex supports stdio and Streamable HTTP MCP servers, bearer tokens, OAuth (including CIMD and DCR), server `instructions`, per-server tool allow/deny lists, and approval modes (`auto | prompt | writes | approve`). Admins can allowlist servers in `requirements.toml`. The Agents SDK supports hosted MCP tools, Streamable HTTP, SSE and stdio, with tool filters, approval policies, input/output guardrails, and automatic MCP tracing (list-tools calls and MCP metadata on tool calls).

A notable reversal: OpenAI removed the `codex mcp-server` command and binary in September 2026 (`UNVERIFIED:` exact date from a secondary review; the removal itself is documented by OpenAI). Integrations must use the Codex app server, which OpenAI says "isn't an MCP server" and uses its own JSON-RPC protocol (experimental, not production-supported). OpenAI still supports connecting Codex to external MCP servers.

#### Microsoft / GitHub
Microsoft's strategy is **registry + policy + framework**:
- VS Code is an MCP client with a gallery (`@mcp` in Extensions) backed by the GitHub MCP Registry; servers can be project-scoped (`.vscode/mcp.json`) or user-scoped, with a trust prompt before start.
- GitHub launched its MCP Registry on 2025-09-16 as a discovery layer over the official OSS MCP Registry, with servers backed by GitHub repos and sorted by stars/activity. It later added registry and allowlist controls for Copilot in JetBrains, Eclipse and Xcode (public preview).
- Microsoft Agent Framework includes MCP clients for tool integration, a "Harness Agent" with built-in observability, middleware, and A2A support.
- Microsoft Foundry's messaging, quoted in the MCP 2026-07-28 release, is that MCP lets it "scale from dozens of integrations to thousands" via a unified MCP endpoint that centralizes "governance, identity, and observability."

#### Google
Google's position is **both protocols**: MCP for agent-to-tool, A2A for agent-to-agent. Gemini CLI is a full MCP client (stdio/SSE/Streamable HTTP, OAuth, trust flags, include/exclude tool lists, allowlist/excluded servers), and also connects to remote subagents over A2A. Gemini Enterprise can register a custom MCP server as a data store (Streamable HTTP only, all actions off by default, per a secondary summary).

Google Cloud's MCP overview is one of the most explicit enterprise security/observability statements in the ecosystem: IAM allow/deny policies, `roles/mcp.toolUser`, Model Armor scanning of MCP requests/responses, Cloud Monitoring metrics, Cloud Trace tool-call spans, and Cloud Audit Logs. Google publishes MCP servers via Apigee and Cloud Run. The count of "50+ managed MCP servers" comes from a secondary source and is `UNVERIFIED:`.

### 3.2 Infrastructure and hosting

#### Docker
Docker's pitch is **secure distribution and a single enforcement point**. The MCP Catalog packages servers as containers with signing, SBOMs, provenance attestations and continuous scanning; the Toolkit is the GUI; the Gateway aggregates many servers behind one endpoint and handles auth and lifecycle. Custom Catalogs and Profiles (GA May 2026) let orgs define approved server sets and portable groupings. The Gateway is open source, though the docs note that Gateway as part of Docker AI Governance is invite-only. Docker does not position itself as an observability product; its value to mcp-lens is as an upstream source of identity (catalog server, profile, container image) and policy events.

#### Cloudflare
Cloudflare ships both **hosting** (remote MCP servers on Workers via the Agents SDK, `createMcpHandler`, OAuth provider, `mcp-remote` for legacy clients) and **a philosophy**: Code Mode. Its argument is that tool-calling special tokens are a thinner training signal than code, so converting MCP tools into a TypeScript API and running generated code in a sandbox is more capable and more efficient. The sandbox has no general internet access; only MCP bindings are exposed, and API keys stay in the supervisor, not the sandbox. Cloudflare One adds enterprise MCP access control ("MCP portals", secure MCP servers with Access policies). Cloudflare's stateless-core support is quoted in the 2026-07-28 release.

#### Vercel
Vercel supports MCP on both sides: deploying your own server (`mcp-handler`, Streamable HTTP and SSE, Fluid compute), and its own remote MCP server at `mcp.vercel.com` with OAuth and Streamable HTTP. Its most relevant move for mcp-lens is **MCP Observability** (public beta): Vercel reads standard OTel MCP `SERVER` spans and shows tool-call volume, failure reasons, latency percentiles and client breakdowns, with drill-down to traces. It adds one optional attribute, `vercel.rpc.client.name`, and derives a `vercel.rpc.duration_ms` metric at ingest. This is a strong signal that "MCP observability" is becoming a platform feature, and that standard OTel attributes are the integration contract.

### 3.3 Security vendors

#### Snyk
Snyk has three relevant surfaces: the **Snyk MCP server** (agent can run SCA/SAST/IaC/container/SBOM/secret scans), **Agent Scan** (open source; discovers MCP configs, tools and skills, scores risks such as prompt injection, tool poisoning, tool shadowing, toxic flows, malicious skills), and **continuous/background scanning** (MDM mode reporting to Snyk Evo). Its research found 76 confirmed malicious skills out of 3,984 analyzed, 13.4% with at least one critical issue. It also partners with Vercel to scan skills at install time on skills.sh. Snyk's own blog notes mcp-scan can run as a proxy to "monitor and guardrail MCP traffic in real-time" — the closest existing overlap with mcp-lens, though focused on security verdicts rather than observability.

#### Cisco
Cisco AI Defense shipped an open-source **MCP Scanner** that combines YARA rules, an LLM-as-judge, and the Cisco AI Defense inspect API. It scans tools, prompts, resources, server instructions, source code (behavioral analysis), and supports static/offline JSON scanning for CI. It is the engine behind Cisco's IDE AI Security Scanner and DefenseClaw governance platform. Cisco's commercial AI Defense adds runtime enforcement: MCP request/response inspection, tool allow/blocklists by risk profile, and agent-behavior protection (privilege escalation, intent hijacking, memory poisoning). Cisco's argument is that static scanning is insufficient because threats hide in tool metadata and dynamic interactions.

#### NVIDIA
NVIDIA's contribution is **framework-level MCP plumbing plus guardrails**. NeMo Agent Toolkit is both MCP client and MCP server, with an `mcp_oauth2` provider implementing MCP OAuth2 discovery/registration and per-user MCP client isolation for protected services. NeMo Guardrails adds tool-call checks (declared tool names, argument schemas, per-tool rules before execution) and tool-result checks (validate returned results before the model reads them), plus injection detection. NVIDIA and Red Hat have integrated NeMo Guardrails with the Red Hat Connectivity Link MCP gateway to inspect `tools/call` arguments and responses. NVIDIA's security guidance is unusually explicit that observability logs are a risk surface: they may contain prompts, API responses, credentials, and data pulled through MCP tools under delegated user authorization.

### 3.4 Editors and IDEs

#### Cursor
Cursor treats MCP as a marketplace product: one-click install with OAuth, per-tool toggles, stdio/SSE/Streamable HTTP, MCP Apps support, and config files at project/global scope. Its approval model is the most developed of the editors: default ask, then "Auto-review" (allowlisted tools run immediately, the rest go through a safety classifier) or "Allowlist"/"Run Everything". `permissions.json` supports `server:tool` globs. Cloud agents use dashboard-configured MCP servers rather than the local `~/.cursor/mcp.json`.

#### Zed
Zed helped bring MCP to editors at launch (2024-11-25) and frames it as the LSP analogue for LLM context. Its current MCP client supports only Tools and Prompts; the docs invite contributions for Discovery, Sampling and Elicitation, and mention handling `notifications/tools/list_changed`. It has a three-way agent model (native Zed Agent, ACP external agents, terminal threads) and forwards MCP servers to ACP agents. Tool permissions are per-tool (`mcp:<server>:<tool>`). It plans to deprecate its MCP server extensions in favor of the official registry.

#### JetBrains
JetBrains is unusual in supporting **both directions**: AI Assistant/Junie as MCP clients, and the IDE itself as an MCP server since 2025.2 (exposing IDE tools to Claude Code, Codex, VS Code, Copilot CLI, etc., with auto-configuration of clients). Junie keeps its own `mcp.json` (project and global), has a registry-backed Installation Assistant and OAuth authorization, and Air can share MCP servers across agents. Enterprise admins can preconfigure and restrict servers through IDE Services/Central. Documented limitations: Junie does not support security tokens in MCP configs (workaround: Docker env-file), and tool count is capped (a secondary source says 100).

#### Windsurf (now Devin Desktop)
Windsurf added MCP in Wave 3 (Feb 2025), then built a Cascade Plugins panel in Wave 8 (May 2025) to discover servers, toggle individual tools, and raise the cap from 50 to 100 tools. Its stated reason for caps is behavioral degradation. Current docs (under `.devin/` paths, reflecting the Devin Desktop branding) support stdio/Streamable HTTP/SSE with OAuth per transport, registry-based install, admin registry + MCP allowlist, and enterprise gating. The `windsurf.com` blog still carries the historical MCP posts.

### 3.5 Voice agents

#### LiveKit
LiveKit Agents has "first-class support" for MCP via `MCPToolset`/`MCPServerHTTP` (the older `mcp_servers` parameter is deprecated because auto-generated toolset IDs weren't stable). Per-tool options cover cancellation, duplicate-call confirmation, and progress reporting; session timeout defaults to 5s, which matters in a realtime voice loop. LiveKit also ships an MCP server for its own platform (projects, phone numbers, simulations, deploys, call review) alongside CLI 3.0, plus a docs MCP server. Its pitch is that coding agents can build/test/deploy/improve voice agents without leaving the coding agent.

#### Deepgram
Deepgram's MCP presence is developer-tooling, not observability: `dg mcp` is a stdio bridge to Deepgram's hosted docs MCP server, and the `deepgram-mcp` package exposes Deepgram's speech/transcription/audio-intelligence APIs with a tool list fetched at runtime (so new tools appear without a package upgrade). Its Voice Agent API handles function calling inside the WebSocket conversation loop. For mcp-lens, the relevant point is that voice agents mix MCP tool calls with STT/LLM/TTS events on a latency-sensitive path; correlation across those is not standardized.

---

## 4. Cross-cutting themes

### 4.1 Security
- **Protocol-level**: The MCP security best practices document names confused deputy attacks in OAuth proxy servers, token passthrough ("MCP servers MUST NOT accept any tokens that were not explicitly issued for the MCP server"), SSRF during OAuth discovery, session hijacking ("MCP Servers MUST NOT use sessions for authentication"), local MCP server compromise (malicious startup commands, sandboxing), OAuth URL validation (javascript: URLs, XSS→RCE via stdio proxies), and scope minimization ("Poor scope design increases token compromise impact, elevates user friction, and obscures audit trails.").
- **Supply chain**: Registries and scanners are the control plane. GitHub, Docker and the official MCP Registry provide provenance/metadata; Snyk, Cisco, Docker and IDE extensions provide scanning; enterprises add allowlists (GitHub Copilot policy, JetBrains Central, Windsurf registries, Codex `requirements.toml`).
- **Runtime**: Gateways and guardrails are where enforcement is moving (Docker MCP Gateway, Cisco AI Defense, Google Model Armor, NVIDIA/Red Hat NeMo Guardrails, Cloudflare One MCP portals, Vercel Firewall).
- **Human approval**: Every serious client has an approval model, but semantics differ (Claude Code permission modes, Codex approval modes, Cursor auto-review, Zed per-tool rules, VS Code trust prompt, Gemini CLI `--trust`). This is a normalization problem.

### 4.2 Observability
- **Convergence**: OTel MCP semantic conventions are the reference. Span name `{mcp.method.name} {target}`; server and client spans; attributes such as `mcp.method.name`, `gen_ai.tool.name`, `gen_ai.prompt.name`, `error.type`, `mcp.protocol.version`, `mcp.session.id`, `jsonrpc.request.id`, `network.transport`; metrics `mcp.client.operation.duration`, `mcp.server.operation.duration`, `mcp.client.session.duration`, `mcp.server.session.duration`.
- **Trace propagation**: Through `params._meta` (`traceparent`, `tracestate`, `baggage`), standardized by SEP-414. Baggage can leak to every MCP server; the TypeScript SDK docs recommend registering only `W3CTraceContextPropagator`.
- **Vendor adoption**: Vercel's MCP Observability reads standard spans; Google Cloud Trace renders `tools/call NAME` spans; Claude Code emits MCP `traceparent`; OpenAI Agents SDK traces MCP activity; LangSmith, Datadog, Sentry, Langfuse, Arize, Pydantic Logfire and others instrument MCP clients or servers.
- **The hole**: MCP Logging is deprecated; SEP-2448 (server returns OTel spans via `_meta.otel`) is still open; OTel MCP conventions are Development status; SDK support is uneven; content capture is opt-in and sensitive.

### 4.3 Standards and governance
- MCP is under AAIF/Linux Foundation (donated 2025-12-09). Governance is open with working groups and interest groups (Security IG, Auth IG, Agents WG, Registry WG, Hosting IG, Client Implementors IG, etc.).
- A2A is a separate protocol, now positioned alongside MCP (same foundation is `UNVERIFIED:` against an official AAIF page; a2a-protocol.org is the official site and describes the complement).
- The 2026-07-28 spec is the "fifth release," with a formal deprecation policy (12-month minimum window), extensions framework, stateless core, header routing, cacheable list results, and auth hardening.
- Registries: the official MCP Registry (`registry.modelcontextprotocol.io`), GitHub MCP Registry, Docker MCP Catalog, and client marketplaces (Cursor, VS Code, Zed, JetBrains Junie, Windsurf). Zed explicitly plans to deprecate its own MCP extensions for the official registry.

### 4.4 Auth and identity
- OAuth 2.0/OIDC alignment is the direction: RFC 9207 issuer validation, issuer-bound client credentials, CIMD replacing DCR, `application_type` for localhost redirects, and the Enterprise-Managed Authorization extension.
- Enterprise identity integration: Google IAM, Microsoft Entra, Okta (named by Anthropic's MCP article), per-user MCP clients (NVIDIA's `per_user_mcp_client`), ChatGPT session auth for first-party servers, and Secure MCP Tunnel (OpenAI).
- Client-side gaps remain: JetBrains Junie doesn't support tokens in MCP configs; AI Assistant OAuth support has been reported missing by a secondary source (`UNVERIFIED:` current status); Zed's docs list only Tools/Prompts; Deepgram's `dg mcp` is stdio-only.

### 4.5 Agent UX: tool overload and code mode
- Too many tools degrade behavior: Anthropic measures 58 tools ≈ 55K tokens and uses Tool Search; Windsurf caps at 100; Cursor and Zed offer per-tool toggles/profiles; OpenAI's `allowed_tools` and Codex `enabled_tools` do the same.
- Code execution is the emerging answer: Anthropic (code execution with MCP), Cloudflare (Code Mode), OpenAI (hosted tool search), Claude Code "Code Mode" spans. This shifts observability from "one span per tool" to "one code execution span with nested tool calls," which the OTel MCP conventions only partially cover.

---

## 5. Gaps nobody is addressing

These are the openings I found across the sources. They are stated as observations, with the closest existing partial solutions.

1. **No standardized server-side execution telemetry returned in-band.** SEP-2448 proposes `_meta.otel` with OTLP JSON spans on `tools/call` and `resources/read`, but it is still a proposal. Today the client sees the result, not the server's downstream calls, retries, or latency breakdown. Closest partial: OTel SDK instrumentation on the server + trace propagation.

2. **MCP Logging is deprecated with no drop-in replacement.** The spec says new implementations shouldn't adopt Roots, Sampling, or Logging. Observability therefore depends on OTel or vendor-specific instrumentation. Closest partial: OTel MCP conventions (Development status).

3. **Trace context propagation is advisory and leaky.** SEP-414 defines `_meta` keys, but not every client propagates them, and default baggage can reach third-party servers. There is no standard policy for what may be propagated.

4. **Content capture has no standard redaction model.** Tool arguments/results are opt-in attributes (`gen_ai.tool.call.arguments`, `gen_ai.tool.call.result`) and can contain credentials, PII, source code, or regulated data. Claude Code gates them behind env vars; NVIDIA warns logs can violate source-data access control; Datadog has an intent-capture flag. Each vendor invents its own policy.

5. **Tool-definition drift ("rug pulls") is not continuously observed.** Scanners check at install time; registries pin metadata but clients may reload changed tool lists (`notifications/tools/list_changed`). There is no standard tool-schema hash or pinning across clients, and no runtime alert when a tool's description changes after approval. Closest partial: Cisco/Snyk scanning + client trust prompts.

6. **Intent attribution is missing from MCP spans.** Why the model chose a tool is not part of the MCP conventions. Some vendors add a model-filled `context` parameter (AgentCat), a `DD_MCP_CAPTURE_INTENT` flag (Datadog), or model-side LLM spans (Claude Code). The MCP span alone cannot answer "why this tool?".

7. **Cross-client normalization is absent.** Every host has its own config format, approval semantics, tool cap, auth support and telemetry gates. There is no portable policy or event schema across Claude Code, Codex, Cursor, VS Code, Gemini CLI, JetBrains, Windsurf and voice frameworks.

8. **No cost attribution per MCP tool/server.** Token usage is recorded on LLM spans, not attributed to the MCP tool or server that caused it. Anthropic's context-efficiency work makes this more important, not less.

9. **Voice/realtime MCP semantics are undefined.** There is no convention for barge-in during a tool call, tool-call timeouts in a conversational latency budget, or correlating MCP spans with STT/TTS/room events. LiveKit's 5s default session timeout shows the stakes.

10. **Code-mediated tool calls are hard to observe.** In Code Mode (Cloudflare, Anthropic, Claude Code REPL), many MCP calls happen inside one code execution. OTel MCP spans exist per request, but attributing them to the code block, the model's intent, and the final output requires custom linking.

11. **MCP Apps UI calls are opaque.** Interactive UI returned by tools can call tools itself; Google notes Model Armor doesn't scan `resource/read` for app rendering. Observability of app-initiated calls is not standardized.

12. **Enterprise fleet visibility is registry-shaped, not runtime-shaped.** Registries and allowlists govern what can be installed; they do not show what was actually called, by whom, with what data, across an org. Snyk Evo and Google Cloud Audit Logs are partial answers.

---

## 6. What this means for mcp-lens (positioning)

**Where mcp-lens fits:** a local-first, client-agnostic MCP traffic lens that sits on the JSON-RPC boundary (stdio and Streamable HTTP/SSE), emits OTel MCP-conformant spans/metrics, and adds what the conventions don't: redaction policy, tool-definition drift detection, security-verdict correlation, and cross-host normalization.

**Recommended alignment:**
1. **Speak OTel MCP natively.** Emit `mcp.client.operation.duration`, `mcp.server.operation.duration`, and spans named `{mcp.method.name} {target}` with `mcp.method.name`, `gen_ai.tool.name`, `gen_ai.operation.name=execute_tool`, `error.type`, `mcp.protocol.version`, `jsonrpc.request.id`, `network.transport`. That makes mcp-lens instantly compatible with Vercel's MCP Observability, Google Cloud Trace, Datadog, Sentry, Langfuse, Arize, LangSmith and any OTLP backend.
2. **Honor `_meta` trace context.** Extract/inject `traceparent`/`tracestate` per SEP-414; do not propagate baggage by default.
3. **Redact by default, capture by policy.** Mirror Claude Code's content gates and NVIDIA's guidance; make "arguments/results off unless explicitly enabled" the default, with per-server policy and truncation.
4. **Treat tool definitions as artifacts.** Hash and diff `tools/list` payloads; alert on description/schema changes after approval; map to Snyk issue codes (E001 tool poisoning, E002 tool shadowing, toxic flows) and Cisco YARA-style findings.
5. **Normalize host semantics.** Client name/version from `_meta`, host type (CLI/IDE/voice), approval model, tool allowlist, and policy source as span attributes. This is the "no one else does it" layer.
6. **Correlate security and runtime.** Ingest scanner verdicts (Snyk Agent Scan, Cisco MCP Scanner, Docker catalog provenance) and join them to runtime calls by server identity (URL/command/image), so a finding becomes "this tool was actually called N times with these principals."
7. **Support the 2026-07-28 stateless model.** With no `Mcp-Session-Id`, correlation must come from `_meta` client info, `Mcp-Method`/`Mcp-Name` headers, and trace context. Design for round-robin/edge deployments.
8. **Add voice-aware timing.** For LiveKit/Deepgram users: correlate MCP tool spans with room/session IDs and measure tool latency against conversational budgets (timeout, barge-in, turn gaps).
9. **Complement, don't replace, gateways.** Ingest Docker MCP Gateway / Cloudflare / Vercel events; mcp-lens is the lens, not the enforcement point. Offer hooks for guardrail decisions (allow/deny/redact) as span events.

**Positioning sentence:** "MCP-native observability that shows what agents actually did over MCP, with security context, across every client, without sending your prompts and tool results to a vendor by default."

---

## 7. Quotes with source URLs

### Anthropic / MCP
> "MCP addresses this challenge. It provides a universal, open standard for connecting AI systems with data sources, replacing fragmented integrations with a single protocol."
— https://www.anthropic.com/news/model-context-protocol

> "Since its inception, we've been committed to ensuring MCP remains open-source, community-driven and vendor-neutral. Today, we further that commitment by donating MCP to the Linux Foundation."
— https://www.anthropic.com/news/donating-the-model-context-protocol-and-establishing-of-the-agentic-ai-foundation

> "The future of AI agents is one where models work seamlessly across hundreds or thousands of tools."
— https://www.anthropic.com/engineering/advanced-tool-use

> "This reduces the token usage from 150,000 tokens to 2,000 tokens—a time and cost saving of 98.7%."
— https://www.anthropic.com/engineering/code-execution-with-mcp

> "Claude Code doesn't pass `OTEL_*` environment variables to the subprocesses it spawns, including the Bash tool, hooks, MCP servers, and language servers."
— https://code.claude.com/docs/en/monitoring-usage

> "Outbound HTTP MCP requests carry `traceparent` the same way."
— https://code.claude.com/docs/en/monitoring-usage

> "The highlight of this release is a stateless protocol core - MCP is transforming from a bidirectional stateful protocol into a request/response stateless protocol."
— https://blog.modelcontextprotocol.io/posts/2026-07-28/

> "Method and tool names travel in the `Mcp-Method` and `Mcp-Name` HTTP headers, so gateways can route and authorize on headers directly."
— https://blog.modelcontextprotocol.io/posts/2026-07-28/

> "Roots, Sampling, and Logging are deprecated ... They still work, and they'll keep working for at least twelve months. New implementations shouldn't adopt them."
— https://blog.modelcontextprotocol.io/posts/2026-07-28/

> "MCP servers MUST NOT accept any tokens that were not explicitly issued for the MCP server."
— https://modelcontextprotocol.io/specification/2025-11-25/basic/security_best_practices

> "MCP servers that implement authorization MUST verify all inbound requests. MCP Servers MUST NOT use sessions for authentication."
— https://modelcontextprotocol.io/specification/2025-11-25/basic/security_best_practices

> "Poor scope design increases token compromise impact, elevates user friction, and obscures audit trails."
— https://modelcontextprotocol.io/specification/2025-11-25/basic/security_best_practices

> "The MCP Registry is the official centralized metadata repository for publicly accessible MCP servers, backed by major trusted contributors to the MCP ecosystem such as Anthropic, GitHub, PulseMCP, and Microsoft."
— https://modelcontextprotocol.io/registry

### OpenTelemetry / observability
> "Instrumentations SHOULD propagate trace context inside MCP request `params._meta` property bag."
— https://github.com/open-telemetry/semantic-conventions/blob/v1.41.0/docs/gen-ai/mcp.md

> "When instrumenting MCP calls, it's RECOMMENDED to follow MCP conventions instead of RPC semantic conventions since MCP spans and metrics provide domain-specific context and record details that are not covered by the RPC conventions such as message exchanges within streaming calls."
— https://github.com/open-telemetry/semantic-conventions/blob/v1.41.0/docs/gen-ai/mcp.md

> "Vercel recognizes standard OpenTelemetry MCP SERVER spans by `mcp.method.name` and reads `gen_ai.tool.name`, `gen_ai.prompt.name`, and `error.type` when present. No Vercel-specific span attributes are required."
— https://vercel.com/docs/observability/mcp

> "Today, SEP-414 enables clients to propagate `traceparent` into MCP servers, but there is no standard way for servers to return execution telemetry to clients. This creates an observability gap in cross-organization MCP deployments, where tool execution and resource reads are otherwise opaque to the caller."
— https://github.com/modelcontextprotocol/modelcontextprotocol/pull/2448 (SEP-2448 proposal, not yet standard)

### OpenAI
> "Only use remote MCP servers you trust with the Responses API. A malicious server can exfiltrate sensitive data from anything that enters the model's context."
— https://developers.openai.com/api/docs/guides/tools-connectors-mcp

> "By default, OpenAI will request your approval before any data is shared with a connector or remote MCP server."
— https://developers.openai.com/api/docs/guides/tools-connectors-mcp

> "Tracing automatically captures MCP activity, including: 1. Calls to the MCP server to list tools. 2. MCP-related information on tool calls."
— https://openai.github.io/openai-agents-python/mcp/

> "MCP (Model Context Protocol) is the standard way to connect Codex to external tools and context providers."
— https://developers.openai.com/codex/concepts/customization

### Microsoft / GitHub
> "The GitHub MCP Registry launches as your new home base for discovering MCP servers."
— https://github.blog/ai-and-ml/github-copilot/meet-the-github-mcp-registry-the-fastest-way-to-discover-mcp-servers

> "MCP is foundational to Microsoft Foundry, enabling us to scale from dozens of integrations to thousands. We leverage it with Foundry toolbox unified MCP endpoint that brings together tools while centralizing governance, identity, and observability."
— Tina Schuchman, CVP for Engineering, Microsoft Foundry, https://blog.modelcontextprotocol.io/posts/2026-07-28/

> "An opinionated agent with batteries-included capabilities for long, multi-step tasks — planning and todo tracking, context compaction, file access and memory, don't-ask-again tool approval, and observability."
— https://learn.microsoft.com/en-us/agent-framework/overview/agent-framework-overview

### Google
> "Model Armor: Scan MCP calls and responses to help protect against security risks and enforce your AI security policies."
— https://docs.cloud.google.com/mcp/overview

> "Monitoring and observability: Monitor request count, latency, and error rates in Cloud Monitoring, view tool call and latency traces for supported servers in Cloud Trace, and review interactions in Cloud Audit Logs."
— https://docs.cloud.google.com/mcp/overview

> "MCP is for agent-to-tool communication ... A2A is for agent-to-agent communication."
— https://a2a-protocol.org/latest/topics/a2a-and-mcp

> "Used together, MCP gives each agent depth, and A2A gives your system reach."
— https://a2a-protocol.org/latest/topics/a2a-and-mcp

### Docker
> "The MCP Gateway acts as a secure enforcement point between agents and external tools."
— https://www.docker.com/blog/docker-mcp-gateway-secure-infrastructure-for-agentic-ai

> "We believe that infrastructure of this kind should be transparent, secure, and community-driven."
— https://www.docker.com/blog/docker-mcp-gateway-secure-infrastructure-for-agentic-ai

### Snyk
> "Agent Scan helps you discover all your installed agent components (harnesses, MCP servers, and skills) and scans them for common threats like prompt injections, sensitive data handling, or malware payloads hidden in natural language."
— https://github.com/snyk/agent-scan

> "You can also use it as a proxy to monitor and guardrail MCP traffic in real-time."
— https://snyk.io/blog/snyk-vercel-securing-agent-skill-ecosystem/

> "13.4% of all skills contain at least one critical-level issue."
— https://labs.snyk.io/resources/agent-scan-skill-inspector

### Cisco
> "The MCP Scanner combines Cisco AI Defense inspect API, YARA rules and LLM-as-a-judge to detect malicious MCP tools."
— https://cisco-ai-defense.github.io/docs/mcp-scanner

> "Traditional security tooling falls short when evaluating MCP servers because they were never designed to address the unique challenges posed by AI models and agentic systems"
— https://blogs.cisco.com/ai/securing-the-ai-agent-supply-chain-with-ciscos-open-source-mcp-scanner

> "MCP runtime enforcement: Monitor and enforce safe behavior across MCP requests and responses connecting LLMs, agents, and tools."
— https://www.cisco.com/c/en/us/products/collateral/security/ai-defense/ai-defense-ds.html

### NVIDIA
> "Log access control policies: Making logs available may inadvertently violate access control on source data, including data manually entered into prompts, or data collected and inserted into prompts by tools, such as an MCP tool, that use delegated authorization from the user."
— https://docs.nvidia.com/nemo/agent-toolkit/latest/resources/security-considerations.html

> "Tool-call checks: Validate declared tool names, argument schemas, and configured per-tool rules before execution."
— https://developer.nvidia.com/nemo-guardrails

> "Tool-result checks: Validate returned results before the model reads them."
— https://developer.nvidia.com/nemo-guardrails

### Cursor
> "By default, Agent asks for your approval before using an MCP tool. In Cursor 3.6 and above, the default Auto-review mode in Cursor Settings > Agents > Approvals & Execution lets allowlisted MCP tools run immediately and routes the rest through a safety classifier"
— https://cursor.com/help/customization/mcp

> "Cursor supports the MCP Apps extension, so MCP tools can return interactive UI in chat."
— https://cursor.com/help/customization/mcp

### Zed
> "MCP follows in the footsteps of the wildly successful Language Server Protocol, which has unlocked a vibrant ecosystem of language-specific tools by letting authors implement their tooling once, rather than once for every different editor."
— https://zed.dev/blog/mcp

> "Zed currently supports MCP's Tools and Prompts features. We welcome contributions that help advance Zed's MCP feature coverage (Discovery, Sampling, Elicitation, etc)."
— https://zed.dev/docs/ai/mcp

> "We plan to deprecate MCP server extensions in favor of the official MCP registry."
— https://zed.dev/docs/extensions/mcp-extensions

### JetBrains
> "Only connect MCP servers from sources you trust. Local (stdio) MCP servers execute commands on your machine with your user account permissions, and remote MCP servers receive tool inputs and session context."
— https://junie.jetbrains.com/docs/junie-cli-mcp-configuration.html

> "Starting with version 2025.2, JetBrains IDEs come with an integrated MCP Server, allowing external clients such as Claude Code, Codex, VS Code, and others to access tools provided by the IDE."
— https://www.jetbrains.com/help/idea/mcp-server.html

### Windsurf
> "In the last couple of months, MCP has exploded in popularity"
— https://windsurf.com/blog/windsurf-wave-3

> "we have to enforce a max number of MCP-based tools to prevent degradation in the agentic behavior"
— https://windsurf.com/blog/windsurf-wave-8-cascade-customization-features

### LiveKit
> "LiveKit Agents has first-class support for Model Context Protocol (MCP) servers."
— https://docs.livekit.io/agents/logic/tools/mcp

> "Together they cover almost everything you used to have to go to the dashboard for, so you can have your coding agent build, test, deploy, and improve your voice agent without switching back and forth."
— https://livekit.com/blog/introducing-livekit-mcp-and-cli-3-0

### Deepgram
> "deepgram-mcp fetches its tool list from Deepgram's API at runtime. New tools appear in your editor the next time you connect – no package upgrade required."
— https://github.com/deepgram/mcp

### Cloudflare
> "It turns out we've all been using MCP wrong."
— https://blog.cloudflare.com/code-mode/

> "In short, LLMs are better at writing code to call MCP, than at calling MCP directly."
— https://blog.cloudflare.com/code-mode/

> "This means that the AI cannot possibly write code that leaks any keys, solving a common security problem seen in AI-authored code today."
— https://blog.cloudflare.com/code-mode/

### Vercel
> "Rather than thinking about MCP like a REST API, you can instead think about it like a tailored toolkit that helps an AI achieve a particular task."
— https://vercel.com/changelog/mcp-server-support-on-vercel

---

## 8. Sources checked

**Directly fetched (official):**
- https://modelcontextprotocol.io/specification/2025-11-25/basic/security_best_practices
- https://blog.modelcontextprotocol.io/posts/2026-07-28/
- https://www.anthropic.com/engineering/advanced-tool-use
- https://www.anthropic.com/engineering/code-execution-with-mcp
- https://code.claude.com/docs/en/monitoring-usage
- https://developers.openai.com/api/docs/guides/tools-connectors-mcp
- https://openai.github.io/openai-agents-python/mcp/
- https://learn.microsoft.com/en-us/agent-framework/overview/agent-framework-overview
- https://docs.cloud.google.com/mcp/overview
- https://blog.cloudflare.com/code-mode/
- https://zed.dev/blog/mcp

**Read via search index (official pages):** anthropic.com news pages; claude.com resources; code.claude.com/docs/en/mcp; developers.openai.com Codex MCP/customization/mcp-server; docs.github.com Copilot MCP; code.visualstudio.com MCP docs; github.blog registry posts; geminicli.com MCP/A2A/ACP docs; cursor.com MCP docs and permissions; zed.dev MCP docs; jetbrains.com AI Assistant/IDE MCP server docs; junie.jetbrains.com MCP docs; docs.windsurf.com and windsurf.com blog; docker.com MCP blogs and docs.docker.com MCP catalog docs; snyk.io articles and github.com/snyk/agent-scan; cisco-ai-defense docs, Cisco blogs and data sheet; NVIDIA NeMo Agent Toolkit and Guardrails docs; livekit.com blog and docs.livekit.io; developers.deepgram.com and github.com/deepgram/mcp; developers.cloudflare.com MCP docs; vercel.com MCP docs, changelog and observability docs; modelcontextprotocol.io registry; open-telemetry semantic-conventions-genai docs.

**Unreachable:** none of the 16 target domains were unreachable. Individual pages that were not directly fetched are noted above; no company was skipped.

**Known uncertainty:**
- `UNVERIFIED:` Google Cloud "50+ managed MCP servers" count (secondary source).
- `UNVERIFIED:` Google launched A2A in April 2025 (secondary source; A2A's own site is primary for the protocol's current role).
- `UNVERIFIED:` A2A is hosted in the same AAIF foundation as MCP (secondary source; not confirmed on an AAIF page).
- `UNVERIFIED:` Codex MCP server removal date of September 2026 (OpenAI documents the removal; the date comes from a secondary review).
- `UNVERIFIED:` JetBrains AI Assistant remote MCP OAuth support status (secondary source; docs are in flux).
- `UNVERIFIED:` JetBrains Junie 100-tool limit (secondary source).
- `UNVERIFIED:` Windsurf renamed Devin Desktop in June 2026 (the rename is reflected in current docs paths, but I did not fetch a rename announcement).
- `UNVERIFIED:` Vercel MCP server write capabilities (deploys, env vars, domains) beyond what the official docs state; secondary source.
- SDK observability coverage varies by language and version (Dash0 secondary summary); treat as a snapshot, not a guarantee.
