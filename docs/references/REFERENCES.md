# REFERENCES.md - source index

Curated index of the sources that shaped this project. Full source lists (288 unique URLs)
live in the appendix of each research report under `docs/research/`.

## 1. MCP specification & standards

| Source | URL | Used for |
|---|---|---|
| MCP spec (latest, 2026-07-28) | https://modelcontextprotocol.io/specification/latest | Protocol shape, stateless core |
| MCP 2026-07-28 release post | https://blog.modelcontextprotocol.io/posts/2026-07-28/ | Breaking changes, deprecations, auth direction |
| MCP security best practices | https://modelcontextprotocol.io/specification/2025-11-25/basic/security_best_practices | Threat model (token passthrough, confused deputy, SSRF) |
| MCP tools spec (2026-07-28) | https://modelcontextprotocol.io/specification/2026-07-28/server/tools | Tool annotations are untrusted; `isError` result semantics |
| SEP-414 (trace context in `_meta`) | https://modelcontextprotocol.io/community/seps/414-request-meta | `traceparent` propagation |
| OTel MCP semantic conventions | https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/mcp.md | Span/metric names we emit |
| MCP SDK tiers | https://modelcontextprotocol.io/community/sdk-tiers | Rust SDK tier status |

## 2. Rust stack

| Crate/tool | URL | Notes |
|---|---|---|
| rmcp (official MCP SDK) | https://crates.io/crates/rmcp | 3.14.0, Apache-2.0, MSRV 1.88 |
| rust-sdk | https://github.com/modelcontextprotocol/rust-sdk | Source + examples |
| ratatui | https://docs.rs/ratatui | TUI, `TestBackend` for tests |
| tiktoken-rs | https://docs.rs/tiktoken-rs | `o200k_base` + `cl100k_base` token estimates |
| notify | https://docs.rs/notify | TUI live-tail file watching (native + polling) |
| clap | https://crates.io/crates/clap | CLI |
| tokio | https://crates.io/crates/tokio | Async runtime |
| rusqlite | https://crates.io/crates/rusqlite | Bundled SQLite storage |
| insta | https://docs.rs/insta | Snapshot tests |
| cargo-dist | https://axodotdev.github.io/cargo-dist/book/ | Release binaries |
| Rust API guidelines | https://rust-lang.github.io/api-guidelines/necessities.html | License convention (MIT OR Apache-2.0) |

## 3. Competitors & adjacent tools

| Tool | URL | Stars (Dec 2026) |
|---|---|---|
| MCP Inspector (official) | https://github.com/modelcontextprotocol/inspector | 11.5k |
| MCPJam Inspector | https://github.com/MCPJam/inspector | 2.4k |
| mcp-proxy | https://github.com/sparfenyuk/mcp-proxy | 2.9k |
| Docker MCP Gateway | https://github.com/docker/mcp-gateway | 1.7k |
| mcp-hub | https://github.com/ravitemer/mcp-hub | 531 |
| Context Mode | https://github.com/mksglu/context-mode | 40k |
| mcp-scope (per-server shim pattern) | https://github.com/srujanchidarla/mcp-scope | 0 |
| mcpscope / mcp-observer (fleet DB) | https://github.com/td-02/mcp-observer | 4 |
| mcp-cassette (mock replay + snapshot) | https://github.com/ivermin1123/mcp-cassette | 1 |
| tare-mcp (tool token cost) | https://github.com/nishantmodak/tare-mcp | 4 |
| mcp-checkup (context tax audit) | https://github.com/mohitgurnani1/mcp-checkup | 2 |
| mcp-cap (PCAP analysis - name owner) | https://github.com/mcpcap/mcpcap | 54 |

## 4. Commercial observability

| Vendor | URL |
|---|---|
| Sentry MCP observability | https://sentry.io/resources/mcp-observability/ |
| Datadog MCP client monitoring | https://docs.datadoghq.com/llm_observability/guide/monitor_mcp_client |
| Langfuse | https://langfuse.com/ |
| Arize Phoenix | https://arize.com/docs/phoenix/integrations/developer-tools/coding-agents |

## 5. Research papers

Full table with links and relevance scores: `docs/research/04-research-papers.md`.
Most load-bearing for the design:

- **MCPShield** - content-aware MCP tool-call detection; task-disjoint evaluation protocol.
- **AgentTelemetry** - 14-fault taxonomy for agent failures; iteration-limit evidence.
- **Praetor** - pDFA behavioral firewall over tool-call sequences.
- **MCPTox** - tool-poisoning benchmark (72.8% max attack success, <3% refusal).
- **What Standard Evaluations Hide** - detector precision collapses at realistic attack rates.
- **Invariant TPA / ContractGuard** - tool poisoning and description-behavior mismatch.
- **AgentDojo / InjecAgent** - two-step data-stealing attack chains; deterministic replay.

## 6. Engineering practice

| Source | URL |
|---|---|
| AGENTS.md convention | https://agents.md |
| Architecture Decision Records | https://adr.github.io/ |
| Conventional Commits | https://www.conventionalcommits.org/ |
| Keep a Changelog | https://keepachangelog.com/ |
| Diátaxis (doc structure) | https://diataxis.fr/ |
| Mermaid (diagrams-as-code) | https://mermaid.js.org/ |
| SQLite WAL mode | https://www.sqlite.org/wal.html |
| tokio-process-tools (Windows Job Object) | https://github.com/lpotthast/tokio-process-tools |
| MCP tool annotations (risk vocabulary) | https://blog.modelcontextprotocol.io/posts/2026-03-16-tool-annotations/ |
| mcp-cassette (record/replay pattern) | https://mcpcassette.dev/ |
| mcporter (strict record/replay) | https://mcporter.sh/record-replay.html |
| mcp-context-cost token methodology | https://athakur3.github.io/mcp-context-cost/METHODOLOGY.html |
| SARIF 2.1.0 (CI results format) | https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html |
| JUnit XML common format | https://github.com/sembi-oss/junitxml |
| k6 thresholds (metric budgets) | https://grafana.com/docs/k6/latest/using-k6/thresholds/ |

## 7. Industry statements

Quoted with URLs in `docs/research/02-industry-messaging.md`. Key primary sources:

- https://www.anthropic.com/news/model-context-protocol
- https://www.anthropic.com/news/donating-the-model-context-protocol-and-establishing-of-the-agentic-ai-foundation
- https://www.anthropic.com/engineering/code-execution-with-mcp
- https://www.anthropic.com/engineering/advanced-tool-use
- https://code.claude.com/docs/en/monitoring-usage
