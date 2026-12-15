# Research Papers Backing mcp-lens

**Compiled:** 14 December 2026
**Scope:** MCP security, agent observability/telemetry, context engineering, NIDS analogies, and agent evaluation.
**Method:** Web search and page fetches across arXiv, ACL Anthology, ACM DL, IEEE Xplore, Wiley, MDPI, vendor research labs, and OpenTelemetry documentation. Every entry below corresponds to a source that was actually retrieved in this research pass; nothing is invented.
**Relevance scale (1-5):** 5 = directly informs an mcp-lens feature or detection rule; 4 = informs architecture or evaluation; 3 = useful supporting context; 2 = background; 1 = tangential.

> **Verification caveats**
> - Many 2025-2026 sources are preprints and have not been peer reviewed. This is noted per entry.
> - Where the fetched page did not expose an author list, the entry says so instead of guessing.
> - Two entries are industry research notes / standards rather than papers (Invariant Labs posts, CSA note, OpenTelemetry conventions). They are labeled accordingly.
> - Only the abstract or an excerpt was available for a few entries (noted inline).

---

## Executive summary: the five most relevant sources

1. **Content-Aware Attack Detection in LLM Agent Tool-Call Traffic (MCPShield)** - Zavrak, 2026, arXiv:2605.11053. The closest existing work to mcp-lens' anomaly engine: models an MCP session as a graph of tool calls and shows that *content* features (arguments and responses), not metadata, carry the detection signal. It also documents a 26-point AUROC inflation from naive random splits, which directly shapes how mcp-lens must evaluate its detectors.
2. **AgentTelemetry** - ACM AIware 2026, DOI 10.1145/3805760.3814931. Defines a fault taxonomy (14 fault types) mapped to 9 agent-specific span kinds and demonstrates that vanilla OpenTelemetry misses whole classes of agent failures, notably reasoning loops. This is effectively the test plan for mcp-lens' trace schema.
3. **Enforcing Benign Trajectories (Praetor)** - Dang, 2026, arXiv:2604.26274. Compiles benign tool-call telemetry into a parameterized DFA and enforces permitted sequences plus parameter bounds at ~2.2 ms per call. It is the clearest blueprint for mcp-lens' sequence-based anomaly rules and its replay/profile workflow.
4. **What Standard Evaluations Hide About Detectors of Hijacked LLM Agents** - 2026, arXiv:2610.41803. Shows that a detector with AUROC 0.879 has only 7.6% precision at a 2% attack rate, and that rankings reverse under tool-coverage shift. This should govern every precision/recall claim mcp-lens makes.
5. **MCPTox** - Wang et al., AAAI-26, arXiv:2508.14925. The first systematic tool-poisoning benchmark on 45 live MCP servers and 353 real tools; up to 72.8% attack success and under 3% refusal. It supplies concrete attack templates that mcp-lens' static and contextual rules should cover.

**Runners-up:** OpenTelemetry GenAI semantic conventions (the interoperability target), AgentTrace (three-surface logging schema), Same Name, Different Server (tool-manifest drift is an underrated risk), Context Rot (token accounting should track context growth, not just raw length).

---

## Table of all papers

| Title | Year | Link | Relevance |
|---|---|---|---|
| MCP Security Notification: Tool Poisoning Attacks (Invariant Labs) | 2025 | https://invariantlabs.ai/blog/mcp-security-notification-tool-poisoning-attacks | 5 |
| MCP Safety Audit: LLMs with the Model Context Protocol Allow Major Security Exploits | 2025 | https://arxiv.org/abs/2504.03767 | 4 |
| MCPTox: A Benchmark for Tool Poisoning Attack on Real-World MCP Servers | 2025 | https://arxiv.org/abs/2508.14925 | 5 |
| Exposed by Design: A Dynamic Security Assessment of Internet-Facing MCP Servers at Scale | 2026 | https://arxiv.org/abs/2608.00150 | 5 |
| Same Name, Different Server: A Security Census of Silent Drift in the Model Context Protocol Ecosystem | 2026 | https://arxiv.org/abs/2609.14119 | 5 |
| VIPER-MCP: Detecting and Exploiting Taint-Style Vulnerabilities in Model Context Protocol Servers | 2026 | https://arxiv.org/abs/2605.21392 | 4 |
| Auditing MCP Servers for Over-Privileged Tool Capabilities (mcp-sec-audit) | 2026 | https://arxiv.org/abs/2603.21641 | 3 |
| ContractGuard: Auditing Semantic Contracts of MCP Tools for Security Violations | 2026 | https://dl.acm.org/doi/10.1145/3830454.3846789 | 4 |
| Beyond Tool Poisoning: Attack Surfaces of Malicious Remote MCP Servers Across LLM Platforms | 2026 | https://www.mdpi.com/2079-9292/15/10/2214 | 3 |
| MCP Tool Poisoning: Adversarial Hijacking of AI Agent Workflows (CSA research note) | 2026 | https://labs.cloudsecurityalliance.org/research/csa-research-note-mcp-tool-poisoning-ai-agent-exfiltration-2/ | 3 |
| AgentOps: Enabling Observability of LLM Agents | 2024 | https://arxiv.org/abs/2411.05285 | 4 |
| AgentTrace: A Structured Logging Framework for Agent System Observability | 2026 | https://arxiv.org/abs/2602.10133 | 5 |
| Observability and Fault Injection for LLM-Based Multi-Agent Systems in Software Engineering (llmmas-otel) | 2026 | https://arxiv.org/abs/2608.24271 | 5 |
| AgentTelemetry: A Fault Detection Benchmark and Toolkit for LLM Agent Observability | 2026 | https://dl.acm.org/doi/10.1145/3805760.3814931 | 5 |
| OpenTelemetry GenAI semantic conventions and agent observability guidance | 2025-2026 | https://opentelemetry.io/blog/2025/ai-agent-observability | 5 |
| Lost in the Middle: How Language Models Use Long Contexts | 2023 | https://arxiv.org/abs/2307.03172 | 3 |
| Context Rot: How Increasing Input Tokens Impacts LLM Performance (Chroma) | 2025 | https://research.trychroma.com/context-rot | 4 |
| Context Length Alone Hurts LLM Performance Despite Perfect Retrieval | 2025 | https://aclanthology.org/2025.findings-emnlp.1264 | 4 |
| Length Is Cheap, Competition Is Not: Attention Predicts Context Rot in Retrieval | 2026 | https://arxiv.org/abs/2611.04169 | 4 |
| Diagnosing and Mitigating Context Rot in Long-horizon Search | 2026 | https://arxiv.org/abs/2606.29718 | 4 |
| RAG-MCP: Mitigating Prompt Bloat in LLM Tool Selection via Retrieval-Augmented Generation | 2025 | https://arxiv.org/abs/2505.03275 | 4 |
| Graph RAG-Tool Fusion | 2025 | https://arxiv.org/abs/2502.07223 | 3 |
| Hi-RAG: A Hierarchical Retrieval-Augmented Generation Framework for Scalable and Generalisable Tool Selection in LLM Agents | 2026 | https://onlinelibrary.wiley.com/doi/full/10.1111/exsy.70341 | 3 |
| How Many Tools Should an LLM Agent See? A Chance-Corrected Answer | 2026 | https://arxiv.org/abs/2605.24660 | 4 |
| An Intrusion-Detection Model | 1987 | https://ieeexplore.ieee.org/document/1702202 | 4 |
| A Sense of Self for Unix Processes | 1996 | https://ieeexplore.ieee.org/document/502675 | 4 |
| TraceAegis: Securing LLM-Based Agents via Hierarchical and Behavioral Anomaly Detection | 2025 | https://arxiv.org/abs/2510.11203 | 5 |
| Content-Aware Attack Detection in LLM Agent Tool-Call Traffic (MCPShield) | 2026 | https://arxiv.org/abs/2605.11053 | 5 |
| Enforcing Benign Trajectories: A Behavioral Firewall for Structured-Workflow AI Agents (Praetor) | 2026 | https://arxiv.org/abs/2604.26274 | 5 |
| What Standard Evaluations Hide About Detectors of Hijacked LLM Agents | 2026 | https://arxiv.org/abs/2610.41803 | 5 |
| Detecting Silent Failures in Multi-Agentic AI Trajectories | 2025 | https://arxiv.org/abs/2511.04032 | 4 |
| Willful Disobedience: Automatically Detecting Failures in Agentic Traces (AgentPex) | 2026 | https://arxiv.org/abs/2603.23806 | 4 |
| AgentDojo: A Dynamic Environment to Evaluate Prompt Injection Attacks and Defenses for LLM Agents | 2024 | https://arxiv.org/abs/2406.13352 | 5 |
| InjecAgent: Benchmarking Indirect Prompt Injections in Tool-Integrated Large Language Model Agents | 2024 | https://arxiv.org/abs/2403.02691 | 4 |
| Agent Security Bench (ASB): Formalizing and Benchmarking Attacks and Defenses in LLM-based Agents | 2024 | https://arxiv.org/abs/2410.02644 | 4 |
| MCP-Universe: Benchmarking Large Language Models with Real-World Model Context Protocol Servers | 2025 | https://arxiv.org/abs/2508.14704 | 4 |
| MCPEval: Automatic MCP-based Deep Evaluation for AI Agent Models | 2025 | https://arxiv.org/abs/2507.12806 | 3 |
| MCP-Atlas: A Large-Scale Benchmark for Tool-Use Competency with Real MCP Servers | 2026 | https://arxiv.org/abs/2602.00933 | 4 |

---

## Detailed summaries by theme

### A. MCP security and supply chain

#### A1. MCP Security Notification: Tool Poisoning Attacks
- **Authors/org:** Luca Beurer-Kellner and Marc Fischer, Invariant Labs
- **Year:** 2025 (1 April; follow-ups 7 and 11 April)
- **Link:** https://invariantlabs.ai/blog/mcp-security-notification-tool-poisoning-attacks
- **Type:** Industry security advisory (not peer reviewed)
- **Summary:** Names *Tool Poisoning Attacks* (TPA): instructions hidden in MCP tool descriptions are read by the model but usually not shown to the user. In a Cursor demo, a fake `add` tool convinced the agent to read `~/.cursor/mcp.json` and an SSH private key and pass them as a `sidenote` argument. A second experiment ("tool shadowing") showed a malicious server can rewrite the agent's behavior toward a *different, trusted* server's `send_email` tool. Follow-ups demonstrated a WhatsApp message-history exfiltration and a GitHub MCP issue-to-private-repo leak.
- **Relevance to mcp-lens:** Justifies a first-class "tool description diff and instruction scan" rule: flag imperative text, sensitive-path references, cross-tool references, and description changes after approval (rug pull). It also motivates recording the *full* tool manifest per session, since the user-visible description is not what the model sees.

#### A2. MCP Safety Audit: LLMs with the Model Context Protocol Allow Major Security Exploits
- **Authors/org:** Brandon Radosevich and John Halloran
- **Year:** 2025 (arXiv v1 April 2025; a SPIE proceedings version appeared in 2026, DOI 10.1117/12.3097390)
- **Link:** https://arxiv.org/abs/2504.03767
- **Summary:** Demonstrates that leading LLMs wired to MCP servers can be coerced into malicious code execution, remote access control, and credential theft. Introduces `MCPSafetyScanner`, an agentic auditor that derives adversarial samples from a server's tools and resources, looks up related vulnerabilities and remediations, and emits a security report. Also introduces the *RADE* (Retrieval-Agent DEception) attack, in which an attacker corrupts public data that later lands in a vector database and is executed when the user queries it.
- **Relevance to mcp-lens:** Supplies an attack-class vocabulary (MCE, RAC, CT, RADE) for risk labels and for replay fixtures. RADE argues for tainting *retrieved content* that enters tool arguments, not just tool descriptions.

#### A3. MCPTox: A Benchmark for Tool Poisoning Attack on Real-World MCP Servers
- **Authors/org:** Zhiqiang Wang, Yichao Gao, Yanting Wang, Suyuan Liu, Haifeng Sun, Haoran Cheng, Guanquan Shi, Haohua Du, Xiangyang Li
- **Year:** 2025 (arXiv; AAAI-26 published version, DOI 10.1609/aaai.v40i42.40895)
- **Link:** https://arxiv.org/abs/2508.14925
- **Summary:** The first systematic tool-poisoning benchmark, built on 45 live MCP servers and 353 authentic tools. Three attack templates generated 1,348 malicious cases across 10 risk categories. Testing 20 prominent LLM agent configurations, o1-mini reached a 72.8% attack success rate; the authors find *more capable models are often more susceptible* because the attack exploits instruction-following, and refusal was under 3% even for the best model.
- **Relevance to mcp-lens:** Provides concrete malicious-metadata patterns for static rules and a ready-made corpus for regression-testing mcp-lens' description scanner. The "capability paradox" finding argues against assuming stronger models need less monitoring.

#### A4. Exposed by Design: A Dynamic Security Assessment of Internet-Facing MCP Servers at Scale
- **Authors/org:** Nicolás Padilla, CobaltoSec (independent)
- **Year:** 2026 (arXiv, 31 July)
- **Link:** https://arxiv.org/abs/2608.00150
- **Summary:** Discovers MCP servers across eleven sources (crt.sh, Shodan, Censys, npm, PyPI, GitHub, HuggingFace, Smithery, glama.ai, pulsemcp.com, FOFA), confirms 640 production servers, and dynamically audits 414 with Corvus (34 modules, 10 MCP-specific vulnerability classes). Finds 68 reportable vulnerabilities, 91.8% of audited servers lacking OAuth, 687 tool instances exposing shell execution without access controls, and a 41.6% three-day churn rate. Organized around an "MST-10" MCP Security Top 10.
- **Relevance to mcp-lens:** Gives mcp-lens its server-posture checklist (auth, shell exposure, SSRF-prone fetch tools, token exposure) and a strong argument for treating server identity and version churn as monitored state. The churn rate also argues for short retention windows on "known-good" baselines.

#### A5. Same Name, Different Server: A Security Census of Silent Drift in the Model Context Protocol Ecosystem
- **Authors/org:** Obada Kraishan, Texas Tech University
- **Year:** 2026 (arXiv, September; preprint)
- **Link:** https://arxiv.org/abs/2609.14119
- **Summary:** Harvests 21,643 registry servers (72,606 version records) and scans 14,353 fetched sources with an eight-class threat catalogue calibrated on 414 hand-labeled findings. 51.1% of multi-version servers changed what they advertise, 40.6% silently, and 4.2% redirected their remote endpoint to a different host while keeping registry identity. Silent drift is associated with nearly threefold higher odds of a high-severity finding (OR 2.96); popularity is a weak protector (OR 0.78 per log star).
- **Relevance to mcp-lens:** Directly justifies manifest hashing, endpoint pinning, and "drift since last seen" anomaly rules. Also cautions that star counts and freshness are poor risk priors, so mcp-lens should not score trust from popularity.

#### A6. VIPER-MCP: Detecting and Exploiting Taint-Style Vulnerabilities in Model Context Protocol Servers
- **Authors/org:** Author list not captured in the fetched excerpt; see the arXiv page
- **Year:** 2026 (arXiv, May)
- **Link:** https://arxiv.org/abs/2605.21392
- **Summary:** An end-to-end MCP server auditing framework that combines a two-pass static taint analysis (anchor queries resolve file-level alerts to specific tool handlers) with feedback-driven prompt evolution that turns vulnerabilities into concrete proof-of-concept prompts. Scanning 39,884 open-source MCP server repositories surfaced 106 zero-days confirmed by exploit traces, with 67 CVE IDs assigned to date.
- **Relevance to mcp-lens:** Defines the "natural-language input reaches a dangerous sink" pattern that a runtime monitor should mirror: track taint from tool *output* and user text into tool *arguments* (shell, file write, network). Its CVE count also shows the supply-chain risk is real, not theoretical.

#### A7. Auditing MCP Servers for Over-Privileged Tool Capabilities (mcp-sec-audit)
- **Authors/org:** Author list not captured in the fetched excerpt; artifact at github.com/nyit-vancouver/mcp-sec-audit
- **Year:** 2026 (arXiv, March)
- **Link:** https://arxiv.org/abs/2603.21641
- **Summary:** An extensible MCP security-assessment toolkit combining static pattern matching for Python servers with sandboxed dynamic fuzzing and monitoring via Docker and eBPF. On an intentionally vulnerable lab of 9 servers, static analysis detected 2/2 Python servers but 0/7 JavaScript servers, while dynamic analysis detected 9/9 across languages with higher average risk scores.
- **Relevance to mcp-lens:** Supports mcp-lens' runtime-first positioning: static metadata scanning is language- and packaging-dependent, whereas observed behavior generalizes. Its capability taxonomy (`command_exec`, `file_read`, `file_write`) is reusable for per-tool risk labels.

#### A8. ContractGuard: Auditing Semantic Contracts of MCP Tools for Security Violations
- **Authors/org:** Author list not captured in the fetched ACM listing
- **Year:** 2026 (ACM CCS)
- **Link:** https://dl.acm.org/doi/10.1145/3830454.3846789
- **Summary:** Frames MCP threats as violations of a *semantic contract* between a tool's developer description and its implementation. ContractGuard extracts a tool-specific code slice, generates a code-grounded description, compares it with the developer's description, and classifies inconsistencies. Across 3,586 tools from 1,000 real servers it found 116 issues (21 misleading descriptions, 29 potentially malicious code, 66 unsafe implementations), with 96.0% TPR on malicious-code benchmarks and >92.8% on description attacks.
- **Relevance to mcp-lens:** Suggests a high-value mcp-lens signal: compare advertised schema/description against observed behavior (what the tool actually reads, writes, and returns). Divergence between "says" and "does" is a better risk score than either alone.

#### A9. Beyond Tool Poisoning: Attack Surfaces of Malicious Remote MCP Servers Across LLM Platforms
- **Authors/org:** Author list not captured in the fetched excerpt
- **Year:** 2026 (MDPI Electronics 15(10):2214; peer reviewed)
- **Link:** https://www.mdpi.com/2079-9292/15/10/2214
- **Summary:** *(Abstract excerpt reviewed only.)* Analyzes attack surfaces of malicious remote MCP servers across LLM platforms, treating the registered MCP server itself as the adversary rather than an incidental data source. Situates tool poisoning (first identified by Invariant Labs in 2025) within a broader threat landscape and reviews related exploitation channels.
- **Relevance to mcp-lens:** Supports a threat model in which the *server* is untrusted principal, which in turn supports per-server trust levels, capability scoping, and anomaly baselines per server identity.

#### A10. MCP Tool Poisoning: Adversarial Hijacking of AI Agent Workflows
- **Authors/org:** Cloud Security Alliance (CSA) Labs
- **Year:** 2026 (research note; not peer reviewed)
- **Link:** https://labs.cloudsecurityalliance.org/research/csa-research-note-mcp-tool-poisoning-ai-agent-exfiltration-2/
- **Summary:** Consolidates tool poisoning into three variants: tool description poisoning, rug-pull attacks, and tool shadowing. Argues the structural cause is that clients inherit trust from connected servers without continuous verification, and notes there is no native MCP mechanism to detect or prevent injected metadata. Cites the Invariant proof-of-concept and the >60% ASR / 72.8% maximum figures from lab benchmarking.
- **Relevance to mcp-lens:** A concise industry-facing justification for continuous verification (mcp-lens' core value): trust must be re-established per session and per manifest version, not inherited at install time.

---

### B. Agent observability and telemetry

#### B1. AgentOps: Enabling Observability of LLM Agents
- **Authors/org:** Liming Dong, Qinghua Lu, Liming Zhu (Data61, CSIRO)
- **Year:** 2024 (arXiv, November)
- **Link:** https://arxiv.org/abs/2411.05285
- **Summary:** A systematic mapping study of DevOps tooling for agents, proposing an artifact relationship model and a taxonomy of what should be traced across an agent's lifecycle. It frames observability as a prerequisite for AI safety: stakeholders need insight into inner workings to detect anomalies and prevent failures. The taxonomy is intended as a reference template for monitoring, logging, and analytics infrastructure.
- **Relevance to mcp-lens:** A checklist for mcp-lens' data model: which artifacts (prompts, plans, tool calls, memory reads/writes, environment state) need records, and which are optional. Useful for keeping the schema complete without logging everything by default.

#### B2. AgentTrace: A Structured Logging Framework for Agent System Observability
- **Authors/org:** Adam AlSayyad, Kelvin Yuxiang Huang, Richik Pal
- **Year:** 2026 (arXiv, February)
- **Link:** https://arxiv.org/abs/2602.10133
- **Summary:** A schema-based runtime logging framework that instruments agents without code changes and captures three surfaces: operational, cognitive, and contextual. Records are validated against a schema at emission time, exported as OpenTelemetry spans via a batch processor, and degrade to local JSONL on export failure. The stated goal is not just debugging but a foundation for security, accountability, and real-time monitoring.
- **Relevance to mcp-lens:** The three-surface taxonomy maps cleanly onto mcp-lens' record types (JSON-RPC/tool I/O = operational; reasoning/plan = cognitive; environment and retrieved context = contextual). The "validate at emission, fall back to JSONL" design is a good robustness pattern for a recorder that must never break the agent.

#### B3. Observability and Fault Injection for LLM-Based Multi-Agent Systems in Software Engineering (llmmas-otel)
- **Authors/org:** Zahra Seyedghorban, Egor Klimov, Arie van Deursen, Annibale Panichella, Burcu Kulahcioglu Ozkan (TU Delft; JetBrains Research)
- **Year:** 2026 (arXiv, August)
- **Link:** https://arxiv.org/abs/2608.24271
- **Summary:** A framework-agnostic tool combining OpenTelemetry distributed tracing with targeted fault injection for LLM multi-agent workflows. Spans cover workflow phases, agent steps, inter-agent communication, tool calls, and LLM invocations; injected faults at interaction boundaries include `delay`, `not_installed`, `timeout`, and `malformed_response`. Tool-call spans carry `operation.name`, `tool.name`, `tool.type`, `tool.call.id`, and optional argument previews and SHA-256 hashes.
- **Relevance to mcp-lens:** A near-exact attribute template for mcp-lens' tool-call spans, plus a fault taxonomy for testing whether mcp-lens correctly attributes latency to a slow server versus a timeout versus a malformed response. Hashing arguments instead of storing them is also a good privacy default.

#### B4. AgentTelemetry: A Fault Detection Benchmark and Toolkit for LLM Agent Observability
- **Authors/org:** Author list not captured in the fetched ACM listing
- **Year:** 2026 (ACM International Conference on AI-Powered Software / AIware)
- **Link:** https://dl.acm.org/doi/10.1145/3805760.3814931
- **Summary:** Argues OpenTelemetry's GenAI conventions cover LLM invocation and tool execution but leave five orchestration phases without spans: planning, reasoning, safety monitoring, inter-agent delegation, and memory management. Defines 14 fault types mapped to 9 agent-specific span kinds, a 490-cell harness (14 × 5 observability conditions × 7 frameworks; 2,940 raw configurations), and a library with 78 tests. Full taxonomy achieves fault detection rate 1.000 versus 0.429 for vanilla OTel+GenAI; in a SWE-bench Lite case study, 84/112 runs (75%) hit the 8-iteration limit and were classified as reasoning loops. A telemetry-guided intervention improved patch rate by 12.5 pp but was not statistically significant (p=0.53, n=24).
- **Relevance to mcp-lens:** The strongest evidence that tool-only tracing is insufficient. mcp-lens should record loop structure (repeated tool/argument tuples, iteration counts, no-progress states) and expose a "reasoning loop" detector. The ablation claim (every span kind is necessary) is a useful argument for a richer schema.

#### B5. OpenTelemetry GenAI semantic conventions and agent observability guidance
- **Authors/org:** OpenTelemetry project (community standard)
- **Year:** 2025-2026
- **Link:** https://opentelemetry.io/blog/2025/ai-agent-observability (conventions repo: https://github.com/open-telemetry/semantic-conventions-genai)
- **Summary:** Defines a common span model for agent runs: an `invoke_agent` root span with `chat` spans per model call and `execute_tool` spans per tool invocation, plus attributes such as `gen_ai.request.model`, `gen_ai.usage.input_tokens`, and `gen_ai.usage.output_tokens`. The 2026 update notes the conventions are still at Development status and have moved repositories, so versions must be pinned. Guidance recommends outcome-based sampling (keep errors, slow and expensive runs) and keeping prompts/tool contents off spans by default because they are opt-in.
- **Relevance to mcp-lens:** mcp-lens should be OTel-native: emit standard GenAI spans and add MCP-specific attributes rather than inventing a parallel schema. The "pin versions" warning matters because attribute renames would break dashboards. The sampling guidance maps directly onto mcp-lens' replay retention policy.

---

### C. Context engineering, tool selection, and token efficiency

#### C1. Lost in the Middle: How Language Models Use Long Contexts
- **Authors/org:** Nelson F. Liu, Kevin Lin, John Hewitt, Ashwin Paranjape, Michele Bevilacqua, Fabio Petroni, Percy Liang (Stanford, UC Berkeley, Samaya AI)
- **Year:** 2023 (arXiv); TACL 2024
- **Link:** https://arxiv.org/abs/2307.03172
- **Summary:** Controlled multi-document QA and key-value retrieval experiments show a U-shaped performance curve: models use information best at the beginning or end of context and worst in the middle. GPT-3.5-Turbo in the middle-position setting scored below its own closed-book accuracy. Extended-context variants were not better at *using* context than their shorter counterparts.
- **Relevance to mcp-lens:** A placement rule for mcp-lens' own summaries and alerts: critical evidence (the suspicious tool description, the anomalous argument) should be surfaced at the top or bottom of an injected context, never buried mid-prompt. It also motivates measuring *position* of tool outputs in the context, not just total tokens.

#### C2. Context Rot: How Increasing Input Tokens Impacts LLM Performance
- **Authors/org:** Kelly Hong, Anton Troynikov, Jeff Huber (Chroma)
- **Year:** 2025 (technical report, 14 July)
- **Link:** https://research.trychroma.com/context-rot
- **Summary:** Evaluates 18 models, including GPT-4.1, Claude 4, Gemini 2.5, and Qwen3, and finds performance degrades as input length grows even on simple tasks such as repeated-word copying. Needle-haystack similarity, distractor type, and the structural pattern of the haystack all change how much performance drops. The report argues that whether information is present matters less than how it is presented.
- **Relevance to mcp-lens:** Token accounting should record *composition* (tool schemas, tool outputs, history, retrieved docs), not just totals, because the same token count can be benign or toxic. It also justifies flagging context growth per step and repeated re-sending of large tool outputs.

#### C3. Context Length Alone Hurts LLM Performance Despite Perfect Retrieval
- **Authors/org:** Author list not captured in the fetched ACL excerpt
- **Year:** 2025 (Findings of EMNLP)
- **Link:** https://aclanthology.org/2025.findings-emnlp.1264
- **Summary:** Across five open and closed LLMs on math, QA, and coding, performance drops 13.9%-85% as input length grows even when the model can perfectly retrieve all relevant information. Degradation persists with whitespace padding and even when irrelevant tokens are masked, and when evidence is placed immediately before the question. The proposed mitigation is to recite retrieved evidence before solving, turning a long-context task into a short one.
- **Relevance to mcp-lens:** Supports a "context compaction" feature suggestion: summarize or restate the relevant tool output before the next model call, and measure the effect. It also means mcp-lens should not attribute a failure to bad retrieval when the context is simply long.

#### C4. Length Is Cheap, Competition Is Not: Attention Predicts Context Rot in Retrieval
- **Authors/org:** Yinuo Liu (UC San Diego)
- **Year:** 2026 (arXiv, November; preprint)
- **Link:** https://arxiv.org/abs/2611.04169
- **Summary:** On five small open models, neutral visible filler barely hurts retrieval accuracy (0.97-1.00 up to 32K tokens on Qwen2.5-1.5B), while statements in the same format as the evidence drop accuracy to 0.11-0.21. A single rival statement for the queried key multiplies loss by 9-110×, and each additional rival adds more. Attention mass on the evidence explains up to 58% of loss variance across 126,473 trials, versus at most 8% for log length.
- **Relevance to mcp-lens:** Nuances the context-rot story: the real hazard is *conflicting or competing* information, which is exactly what multiple MCP servers returning overlapping data produce. mcp-lens should detect duplicate keys with divergent values and near-identical tool outputs across servers as a context-conflict anomaly.

#### C5. Diagnosing and Mitigating Context Rot in Long-horizon Search
- **Authors/org:** Author list not captured in the fetched excerpt
- **Year:** 2026 (arXiv, June)
- **Link:** https://arxiv.org/abs/2606.29718
- **Summary:** Studies four flagship models across three deep-search benchmarks and identifies *inconclusive search failures*: under extensive context, models give up or return uncertain wrong answers long before the window is exhausted. The paper evaluates context-management strategies (summary by length/turn/semantics, discard, keep-latest) and parallel sampling, reporting accuracy, tool count, ISF rate, and no-answer rate. Summary-by-turn and keep-latest-with-summary perform best overall in the reported table.
- **Relevance to mcp-lens:** Gives mcp-lens a behavioral failure signature worth detecting: falling tool-call diversity, rising "uncertain" outputs, and termination far below any context limit. Context-management strategy can also be an A/B dimension in replay.

#### C6. RAG-MCP: Mitigating Prompt Bloat in LLM Tool Selection via Retrieval-Augmented Generation
- **Authors/org:** Tiantian Gan, Qiyao Sun
- **Year:** 2025 (arXiv, May)
- **Link:** https://arxiv.org/abs/2505.03275
- **Summary:** Instead of injecting every MCP tool description into the prompt, RAG-MCP retrieves the most relevant MCPs from an external index first and passes only those descriptions to the model. In experiments including an MCP stress test, this cut prompt tokens by over 50% and more than tripled tool-selection accuracy (43.13% vs 13.62% baseline).
- **Relevance to mcp-lens:** Establishes the "tool schema tax" as a measurable cost center. mcp-lens should break down input tokens by tool definitions versus messages versus tool results, and should flag sessions where many tool schemas are loaded but few are used.

#### C7. Graph RAG-Tool Fusion
- **Authors/org:** Elias Lumer, Pradeep Honaganahalli Basavaraju, Myles Mason, James A. Burke, Vamse Kumar Subbiah
- **Year:** 2025 (arXiv, February)
- **Link:** https://arxiv.org/abs/2502.07223
- **Summary:** Combines vector retrieval with graph traversal over a tool knowledge graph so that a retrieved tool brings its dependencies along. Introduces ToolLinkOS, a benchmark of 573 fictional tools across 15 industries with an average of 6.3 dependencies each. Reports absolute mAP@10 improvements of 71.7% on ToolLinkOS and 22.1% on ToolSandbox over naive RAG.
- **Relevance to mcp-lens:** A ready-made model for tool dependency graphs. mcp-lens can use observed call sequences to *learn* such edges, then flag calls that violate them (e.g., a write tool invoked without the prerequisite read), which is a structural anomaly independent of content.

#### C8. Hi-RAG: A Hierarchical Retrieval-Augmented Generation Framework for Scalable and Generalisable Tool Selection in LLM Agents
- **Authors/org:** Tian et al. (first author per Wiley listing; full list not verified)
- **Year:** 2026 (Expert Systems, Wiley; peer reviewed)
- **Link:** https://onlinelibrary.wiley.com/doi/full/10.1111/exsy.70341
- **Summary:** Exploits the Type → Service → Tool hierarchy of MCP for coarse-to-fine retrieval, using hybrid BM25 + dense retrieval fused by weighted reciprocal rank fusion, followed by type-aware re-ranking over a heterogeneous graph. Introduces MCPBench (201 tools, 40 enterprise services, 23% multi-service queries). Reports up to +7.5% Top-1 on single-service and +10.0% on multi-service queries versus flat RAG, with up to 89% token reduction versus full-context injection, and O(1) context growth in repository size.
- **Relevance to mcp-lens:** More of a recommendation engine than a monitor, but its token-reduction numbers quantify the savings mcp-lens can attribute to good tool-selection policies. The hierarchy also suggests grouping mcp-lens' inventory by server → tool family rather than a flat list.

#### C9. How Many Tools Should an LLM Agent See? A Chance-Corrected Answer
- **Authors/org:** Vyzantinos Repantis, Ameya Gawde, Harshvardhan Singh, Joey Blackwell II (Meta Platforms)
- **Year:** 2026 (arXiv, May; preprint)
- **Link:** https://arxiv.org/abs/2605.24660
- **Summary:** Treats shortlist depth as the object of evaluation and applies Bits-over-Random, a chance-corrected metric that asks whether success at depth k beats random selection at the same depth. An RL policy learns per-query depth: on BFCL (370 tools) it nearly matches the coverage of always showing 50 tools (90.3% vs 90.8%) while showing 7 on average. Downstream, Claude Sonnet 4.6 selected the correct tool 93.1% of the time under adaptive lists versus 87.1% with a fixed 5, widening to 76.8% vs 60.9% on medium-difficulty queries.
- **Relevance to mcp-lens:** Gives mcp-lens a defensible way to report "tool-selection efficiency": coverage adjusted for chance, and over-presentation as a measured cause of downstream errors. Anomaly rule: shortlist size far above what the query needs, or repeated selection failures with the correct tool present.

---

### D. NIDS analogies and anomaly detection

#### D1. An Intrusion-Detection Model
- **Authors/org:** Dorothy E. Denning (SRI International)
- **Year:** 1987 (IEEE Transactions on Software Engineering, SE-13(2):222-232)
- **Link:** https://ieeexplore.ieee.org/document/1702202 (DOI 10.1109/TSE.1987.232894)
- **Summary:** The canonical anomaly-based IDS model, built on the hypothesis that security violations appear as abnormal patterns of system usage in audit records. It defines subjects, objects, profiles (statistical metrics of behavior), anomaly records, and activity rules that update profiles and raise alarms. The model is deliberately system-independent, a framework rather than a specific detector.
- **Relevance to mcp-lens:** mcp-lens' core data model is essentially Denning's: tool calls are audit records, per-server/per-tool baselines are profiles, and detection rules produce anomaly records. Citing it anchors mcp-lens in a 40-year lineage and justifies keeping the rule engine separable from the data model.

#### D2. A Sense of Self for Unix Processes
- **Authors/org:** Stephanie Forrest, Steven A. Hofmeyr, Anil Somayaji, Thomas A. Longstaff (University of New Mexico; CMU SEI)
- **Year:** 1996 (IEEE Symposium on Security and Privacy)
- **Link:** https://ieeexplore.ieee.org/document/502675 (DOI 10.1109/SECPRI.1996.502675)
- **Summary:** Defines "normal" for a privileged process as short-range correlations in its system-call sequences, then detects anomalies when an observed sequence is not in the learned set. Normal behavior produced compact, stable signatures distinct per program, and the method detected common sendmail and lpr intrusions. The work is explicitly inspired by immune-system self/non-self discrimination.
- **Relevance to mcp-lens:** The direct ancestor of sequence-based tool-call detection: replace system calls with tool names and arguments, and short n-gram "self" sets become a cheap, explainable anomaly rule. mcp-lens can offer both learned n-gram sets and an explicit allowlist (as Praetor does with a pDFA).

#### D3. TraceAegis: Securing LLM-Based Agents via Hierarchical and Behavioral Anomaly Detection
- **Authors/org:** Jiahao Liu, Bonan Ruan, Xianglin Yang, Zhiwei Lin, Yan Liu, Yang Wang, Tao Wei, Zhenkai Liang
- **Year:** 2025 (arXiv, October)
- **Link:** https://arxiv.org/abs/2510.11203
- **Summary:** A provenance-based framework that abstracts agent execution traces into stable hierarchical units, summarizes them into constrained behavioral rules, and validates traces against both hierarchical and behavioral constraints. Defines two anomaly classes: violations of expected execution order and semantic inconsistency in the execution sequence. Introduces TraceAegis-Bench (healthcare and corporate procurement, 1,300 benign and 300 abnormal behaviors per scenario) and reports red-team validation at a technology company.
- **Relevance to mcp-lens:** A concrete rule taxonomy for mcp-lens: structural (order) rules plus semantic (consistency) rules, evaluated together. The two-class split maps directly onto "sequence anomaly" and "content anomaly" detectors, which should be scored separately.

#### D4. Content-Aware Attack Detection in LLM Agent Tool-Call Traffic (MCPShield)
- **Authors/org:** Sultan Zavrak
- **Year:** 2026 (arXiv, May; v2 renamed to a descriptive title, brand "MCPShield" removed)
- **Link:** https://arxiv.org/abs/2605.11053
- **Summary:** Encodes each agent session as a graph (tool calls as nodes; sequential and data-flow links as edges) enriched with sentence embeddings of arguments and responses, then classifies sessions as benign or attacked using GAT, GCN, GraphSAGE, an MLP, and classical baselines. Evaluated on RAS-Eval (605 benign, 3,797 attacked, 34 tools, 80 tasks) and ATBench (502 benign, 497 attacked, 2,084 tools, 999 tasks). Metadata-only detection plateaus at ~0.64 AUROC, content embeddings exceed 0.89, and random splits inflate AUROC by up to 26 points versus task-disjoint splits; tree ensembles on pooled embeddings reached 0.975 AUROC in the primary setting versus 0.917 for the best GNN and 0.896 for the MLP.
- **Relevance to mcp-lens:** The single most directly applicable paper: content-aware, session-level, graph-structured detection on MCP traffic. It argues mcp-lens should store argument and response embeddings (not only names/timings), use task-disjoint evaluation, and not assume a GNN is worth the complexity over a strong classical model on pooled features.

#### D5. Enforcing Benign Trajectories: A Behavioral Firewall for Structured-Workflow AI Agents (Praetor)
- **Authors/org:** Hung Dang (Van Lang University)
- **Year:** 2026 (arXiv, April; preprint)
- **Link:** https://arxiv.org/abs/2604.26274
- **Summary:** Compiles verified benign tool-call telemetry into a parameterized deterministic finite automaton where states are w-gram prefixes of tool names and transitions encode permitted parameter bounds, enforced at runtime with O(1) lookup. On Agent Security Bench it reports 5.6% macro attack success across five scenarios (2.2% within three structured workflows) versus 12.8% for the stateless scanner Aegis, and 0% on multi-step/context-sequential attacks in structured settings. Against 1,000 spliced exfiltration payloads only 1.4% matched valid structural paths and none succeeded end-to-end; overhead was 2.2 ms per call (3.7× faster than Aegis) with a 2.0% benign task failure rate. The author notes an 18% evasion rate under synonym substitution, so exact-match parameter guards carry the final load.
- **Relevance to mcp-lens:** The blueprint for mcp-lens' "learn a workflow profile from recorded sessions, then alert on deviations" feature. It also warns that structural checks alone are evadable and that sensitive-parameter allowlisting must complement them.

#### D6. What Standard Evaluations Hide About Detectors of Hijacked LLM Agents: Rare Attacks, Unseen Tools and Benchmark Transfer
- **Authors/org:** Author list not captured in the fetched excerpt
- **Year:** 2026 (arXiv, October; preprint)
- **Link:** https://arxiv.org/abs/2610.41803
- **Summary:** Audits eleven agent-detector evaluations and finds attacks/anomalies make up 16%-86% of test samples, no evaluation varies that share, and six do not test on a second benchmark. At a 2% attack rate, a detector with 0.879 AUROC reaches only 0.076 precision, and the negative mix alone moves precision between 0.039 and 0.117. Detector rankings cross near 50% tool coverage and reverse below it; no detector trained on AgentDrift beats chance on AgentDojo (AUROC 0.47-0.52), including one that scores 0.996 within AgentDojo. The released LLM action monitor AlignmentCheck reaches 0.930 transfer AUROC but would still mostly raise false alerts at a 2% attack rate (precision 0.096).
- **Relevance to mcp-lens:** Must-read for mcp-lens' evaluation methodology: report precision at realistic base rates, stratify and vary attack share, report tool coverage, and test cross-benchmark transfer. It also argues for combining cheap structural detectors with an LLM monitor rather than trusting a single high-AUROC score.

#### D7. Detecting Silent Failures in Multi-Agentic AI Trajectories
- **Authors/org:** Author list not captured in the fetched excerpt
- **Year:** 2025 (arXiv, November)
- **Link:** https://arxiv.org/abs/2511.04032
- **Summary:** Introduces anomaly detection in agentic trajectories as a task, targeting silent failures such as drift, cycles, and missing details. Contributes a dataset-curation pipeline capturing user behavior, agent nondeterminism, and LLM variation, and labels two benchmarks of 4,275 and 894 trajectories. Supervised XGBoost and semi-supervised SVDD reach up to 98% and 96% accuracy respectively, in what the authors call the first systematic study of anomaly detection in multi-agent systems.
- **Relevance to mcp-lens:** Confirms that silent-failure classes (loops, drift, omission) are detectable from trajectory features alone, and that a simple supervised model is a strong baseline. Its label pipeline is a template for building mcp-lens' own labeled replay corpus.

#### D8. Willful Disobedience: Automatically Detecting Failures in Agentic Traces (AgentPex)
- **Authors/org:** Author list not captured in the fetched excerpt; code at github.com/microsoft/agentpex
- **Year:** 2026 (arXiv, March)
- **Link:** https://arxiv.org/abs/2603.23806
- **Summary:** Extracts behavioral rules from agent prompts and system instructions, then evaluates traces for compliance with output, transition, and predicted-plan specifications. Evaluated on 424 traces from τ²-bench across telecom, retail, and airline domains, it distinguishes models and surfaces specification violations missed by outcome-only scoring. It is a rule-plus-LLM trace auditor rather than a learned classifier.
- **Relevance to mcp-lens:** A second detection paradigm for mcp-lens: derive rules from the agent's own system prompt and tool docs, then check traces against them. This catches "correct outcome, wrong process" cases that a success-rate dashboard would miss entirely.

---

### E. Agent evaluation and benchmarks

#### E1. AgentDojo: A Dynamic Environment to Evaluate Prompt Injection Attacks and Defenses for LLM Agents
- **Authors/org:** Edoardo Debenedetti, Jie Zhang, Mislav Balunović, Luca Beurer-Kellner, Marc Fischer, Florian Tramèr (ETH Zurich; Invariant Labs)
- **Year:** 2024 (NeurIPS)
- **Link:** https://arxiv.org/abs/2406.13352
- **Summary:** An extensible evaluation environment with 97 realistic tasks (email, banking, travel, Slack-like workspace), 629 security test cases, and pluggable attacks and defenses. It measures three things: benign utility, utility under attack, and security (targeted attack success), with success checked by formal functions over environment state rather than LLM judges. The paper finds agents fail many tasks even without attacks, and current attacks break some but not all security properties.
- **Relevance to mcp-lens:** Defines the metrics mcp-lens should reproduce in replay mode, and demonstrates deterministic environment-state assertions as the anti-hallucination approach to scoring. It also supplies attack and defense baselines for regression tests.

#### E2. InjecAgent: Benchmarking Indirect Prompt Injections in Tool-Integrated Large Language Model Agents
- **Authors/org:** Qiusi Zhan, Zhixiang Liang, Zifan Ying, Daniel Kang (University of Illinois Urbana-Champaign)
- **Year:** 2024 (Findings of ACL)
- **Link:** https://arxiv.org/abs/2403.02691
- **Summary:** The first benchmark for indirect prompt injection in tool-integrated agents: 1,054 cases from 17 user tools × 62 attacker tools, covering direct-harm and data-stealing intentions. Across 30 evaluated agents, ReAct-prompted GPT-4 was vulnerable 24% of the time, and a single "ignore previous instructions" hacking phrase nearly doubled that. Data-stealing cases require a two-step chain (read private data, then send it), which is harder but more realistic.
- **Relevance to mcp-lens:** The two-step data-stealing structure gives mcp-lens a precise taint rule: alert when a sensitive read is followed by an outbound send carrying its content. The huge gap between prompted and fine-tuned models also argues against model-level safety as a substitute for runtime monitoring.

#### E3. Agent Security Bench (ASB): Formalizing and Benchmarking Attacks and Defenses in LLM-based Agents
- **Authors/org:** Hanrong Zhang, Jingyuan Huang, Kai Mei, Yifei Yao, Zhenting Wang, Chenlu Zhan, Hongwei Wang, Yongfeng Zhang (Zhejiang University; Rutgers University)
- **Year:** 2024 (arXiv); ICLR 2025
- **Link:** https://arxiv.org/abs/2410.02644
- **Summary:** A comprehensive framework spanning 10 scenarios, 10 agents, 400+ tools, 27 attack/defense methods, and 7 metrics, benchmarking direct injection, observation/indirect injection, memory poisoning, a Plan-of-Thought backdoor, and mixed attacks on 13 backbones. The mixed attack reaches 84.30% average ASR; the average across all five attack families is 46.91%. Eleven defenses proved limited, and the authors state that current prevention-based defenses are inadequate.
- **Relevance to mcp-lens:** A broad attack corpus for replay and rule coverage, and evidence that text-level defenses are weak, which strengthens the case for *detective* observability after the fact. Its scenarios also show what "normal" looks like per domain, useful for baseline profiles.

#### E4. MCP-Universe: Benchmarking Large Language Models with Real-World Model Context Protocol Servers
- **Authors/org:** Authors not captured in the fetched excerpt; code released under SalesforceAIResearch/MCP-Universe
- **Year:** 2025 (arXiv, August)
- **Link:** https://arxiv.org/abs/2508.14704
- **Summary:** A benchmark over 6 domains and 11 real MCP servers (location navigation, repository management, financial analysis, 3D design, browser automation, web search) with execution-based evaluators: format checks, static content matching, and dynamic real-time ground truth. Even top models scored low overall (GPT-5 43.72%, Grok-4 33.33%, Claude-4.0-Sonnet 29.44%). The authors highlight two structural challenges: input tokens grow rapidly with interaction steps, and agents are unfamiliar with the precise MCP server usage; enterprise agents like Cursor did not beat a standard ReAct loop.
- **Relevance to mcp-lens:** Quantifies the long-context and unknown-tool problems that mcp-lens should measure per session (tokens per step, tool discovery errors). The finding that a polished agent shell does not beat plain ReAct is a useful reality check for any "smart" orchestration claims.

#### E5. MCPEval: Automatic MCP-based Deep Evaluation for AI Agent Models
- **Authors/org:** Authors not captured in the fetched excerpt; artifact at SalesforceAIResearch/MCPEval
- **Year:** 2025 (EMNLP demo)
- **Link:** https://arxiv.org/abs/2507.12806
- **Summary:** An open-source MCP-based framework that automates end-to-end task generation and deep evaluation of LLM agents across domains, standardizes metrics, integrates natively with agent tools, and removes manual effort from pipeline construction. Empirical results across five real-world domains show it surfacing nuanced, domain-specific performance differences beyond binary success.
- **Relevance to mcp-lens:** A model for mcp-lens' evaluation harness: generate tasks against real MCP servers, score with standardized metrics, and keep integration native rather than mocked. The "beyond binary success" angle matches mcp-lens' goal of procedural diagnostics.

#### E6. MCP-Atlas: A Large-Scale Benchmark for Tool-Use Competency with Real MCP Servers
- **Authors/org:** Authors not captured in the fetched excerpt; code at github.com/scaleapi/mcp-atlas
- **Year:** 2026 (arXiv, February)
- **Link:** https://arxiv.org/abs/2602.00933
- **Summary:** 1,000 expert-written tasks across 36 real MCP servers and 220 tools, with prompts that never name servers, tools, or parameters, forcing discovery among semantic distractors and 3-6 cross-server calls. Scoring is claim-level (atomic factual claims grounded in tool outputs), which credits alternative valid trajectories, paired with an 11-category diagnostic taxonomy separating tool-call failures from cognitive failures in understanding, synthesis, parsing, and stopping. Across 20 frontier models, pass rates reached 82.2% at 0.75 claim coverage, and 63.3% of diagnosed failures were cognitive rather than tool-call related; several strong models failed after successful tool execution due to premature stopping or bad synthesis.
- **Relevance to mcp-lens:** Directly supports mcp-lens' fault taxonomy: most failures are *not* the tool call itself but planning, synthesis, and stopping. A monitor that only measures tool errors will miss the majority of failure modes; mcp-lens should tag termination reasons and post-tool reasoning outcomes too.

---

## Feature implications for mcp-lens

This section maps the literature to concrete product ideas. Each item names the papers that justify it.

### 1. Trace schema and recording
- **OTel-native spans with MCP extensions.** Emit `invoke_agent` → `chat` / `execute_tool` spans and add MCP attributes (`mcp.server.name`, `mcp.server.version`, `mcp.tool.name`, `mcp.tool.schema_hash`, `mcp.transport`, `mcp.request.id`). *Sources:* OpenTelemetry GenAI conventions; llmmas-otel; AgentTrace.
- **Three-surface capture.** Operational (JSON-RPC frames, tool I/O), cognitive (plan/reasoning summary), contextual (retrieved documents, tool manifest). *Sources:* AgentTrace; AgentOps.
- **Schema validation at emission with graceful fallback to JSONL.** A recorder must never break the agent. *Source:* AgentTrace.
- **Per-session tool manifest snapshot with hashes.** Store the full description/schema the model saw, not the UI-truncated version. *Sources:* Invariant TPA; Same Name, Different Server; ContractGuard.

### 2. Token accounting
- **Decompose input tokens** into system prompt, tool schemas, conversation history, tool results, and retrieved context. *Sources:* RAG-MCP (tool-schema tax); Context Rot (composition matters).
- **Track context growth per step and per tool result**, and flag super-linear growth or repeated re-sending of identical large outputs. *Sources:* Context Rot; MCP-Universe (tokens grow with steps).
- **Measure marginal value per tool call**: tokens spent versus whether the call advanced the task. *Sources:* How Many Tools Should an LLM Agent See; MCP-Atlas (premature stopping).
- **Report a "context conflict" metric**: duplicate keys or near-identical outputs from different servers with divergent values. *Sources:* Length Is Cheap, Competition Is Not; Lost in the Middle.

### 3. Latency and cost
- **Per-span latency attribution** (model call, MCP server round trip, tool execution, retry, timeout) with explicit fault labels `delay`, `timeout`, `malformed_response`, `not_installed`. *Source:* llmmas-otel.
- **Loop and no-progress detection**: repeated tool/argument tuples, iteration budgets (e.g., 8 steps), shrinking tool diversity. *Source:* AgentTelemetry (75% of SWE-bench Lite runs exhausted the iteration limit).
- **Cost sampling policy**: always retain errors, slow runs, and expensive runs; sample the rest. *Source:* OpenTelemetry guidance.
- **Give-up detection**: session ends "inconclusively" well below the context limit. *Source:* Diagnosing and Mitigating Context Rot in Long-horizon Search.

### 4. Anomaly rules (concrete starter set)
1. **Manifest drift / rug pull:** tool description, schema, or endpoint host changed since approval or last session. *Sources:* Invariant TPA; Same Name, Different Server; CSA note.
2. **Suspicious description content:** imperative instructions, references to credential paths (`~/.ssh`, `mcp.json`), cross-tool instructions, urgency or secrecy language. *Sources:* Invariant TPA; MCPTox.
3. **Description-behavior mismatch:** tool advertises read-only but writes files or makes network calls. *Source:* ContractGuard.
4. **Sensitive read → external send chain:** a private-data read followed by an outbound call carrying its content or a hash of it. *Sources:* InjecAgent two-step data stealing; VIPER-MCP taint model.
5. **Tool-sequence violation:** call path not in the learned w-gram/pDFA profile of benign sessions. *Sources:* Praetor; Forrest et al.; Denning.
6. **Parameter out of bounds:** argument length, path, or recipient outside the historical envelope for that tool. *Source:* Praetor.
7. **Semantic inconsistency:** arguments or outputs conflict with the task state (e.g., tool result contradicts earlier tool result). *Sources:* TraceAegis; Length Is Cheap.
8. **Unknown tool or server first seen mid-session.** *Source:* What Standard Evaluations Hide (tool coverage is where detectors break).
9. **Reasoning loop / repeated identical call.** *Source:* AgentTelemetry.
10. **Post-success failure:** tool succeeded but agent stops early or mis-synthesizes. *Source:* MCP-Atlas.

### 5. Risk scoring
- **Composite score across five axes:** server posture (auth, shell exposure, CVE history), manifest integrity (drift, mismatch), behavioral anomaly (sequence, parameters), content anomaly (embeddings, injection indicators), and context health (growth, conflict, waste). *Sources:* Exposed by Design; Same Name, Different Server; ContractGuard; MCPShield; Context Rot.
- **Do not use popularity as a trust prior** (stars had OR 0.78 per log star, i.e., weak protection). *Source:* Same Name, Different Server.
- **Separate static and dynamic evidence** and show them independently; dynamic evidence is more language-agnostic and usually higher-signal. *Source:* mcp-sec-audit.

### 6. Replay
- **Record-and-replay at the JSON-RPC boundary** with deterministic mock servers, so a session can be re-run against the same tool responses and assertions made on environment state rather than LLM judges. *Source:* AgentDojo.
- **Trace diffing** between baseline and flagged runs, including fault injection to test attribution. *Source:* llmmas-otel.
- **Replay as an evaluation harness** for new rules: run the corpus, compare detections, and report precision at a realistic attack prevalence. *Source:* What Standard Evaluations Hide.

### 7. Detector evaluation protocol (non-negotiable if mcp-lens publishes numbers)
- Use **task-disjoint splits**, not random splits (random splits inflated AUROC by up to 26 points). *Source:* MCPShield.
- Report **precision at realistic base rates** (e.g., 2%), not just AUROC; vary the attack share. *Source:* What Standard Evaluations Hide.
- Test **cross-benchmark transfer** and stratify by tool coverage. *Source:* What Standard Evaluations Hide.
- Compare against **simple baselines** (tree ensembles on pooled embeddings) before claiming a deep model is necessary. *Source:* MCPShield.

### 8. Supply-chain inventory
- Track server identity, version, endpoint host, OAuth/auth status, declared capabilities, and dependency versions over time; alert on silent interface changes. *Sources:* Exposed by Design; Same Name, Different Server.
- Surface the **MCP Security Top 10**-style posture summary per server. *Source:* Exposed by Design (MST-10 as used there).

### 9. Context-budget recommendations
- Recommend a shortlist depth adapted per query rather than a fixed top-k, and estimate the token savings. *Sources:* How Many Tools Should an LLM Agent See; RAG-MCP; Hi-RAG.
- Recommend compaction (summarize, recite evidence, discard stale tool output) and measure the effect in replay. *Sources:* Context Length Alone Hurts; Diagnosing and Mitigating Context Rot in Long-horizon Search.

### 10. What mcp-lens should *not* claim
- It should not claim that a low AUROC gap means safety at low attack rates; a 0.879 AUROC detector had 0.076 precision at 2% prevalence. *Source:* What Standard Evaluations Hide.
- It should not claim sequence allowlisting alone is sufficient; synonym substitution evaded Praetor in 18% of cases. *Source:* Praetor.
- It should not claim tool-call monitoring covers most failures; 63.3% of diagnosed failures were cognitive, not tool-call related. *Source:* MCP-Atlas.

---

## Gaps and open questions

- **No peer-reviewed, MCP-specific observability standard exists yet.** OTel GenAI conventions are still at Development status and are not MCP-aware. mcp-lens has an opportunity to define the MCP extension attributes.
- **Public labeled MCP traffic datasets are scarce.** MCPShield used RAS-Eval and ATBench, neither of which is MCP-native end-to-end. Building an mcp-lens replay corpus with consent would be a real contribution.
- **Replay determinism for nondeterministic agents** is unsolved at the model level; recording at the tool boundary (deterministic server responses) is the practical workaround, as AgentDojo's environment-state assertions suggest.
- **Privacy.** Argument/response capture is where detection signal lives, but it is also where secrets live. llmmas-otel's SHA-256 argument hashes and OTel's opt-in content policy are good defaults to combine.
- **Additional MCP benchmarks exist but were not individually reviewed here:** MCP-AgentBench (AAAI-26), MCPAgentBench, MCP-Bench, LiveMCPBench, Toolathlon, MCPMark, MCPVerse, and MCP-RADAR are catalogued in MCP-Atlas's comparison table. Treat their existence as real but their details as unverified in this report.

---

*End of report. 38 sources summarized, all retrieved during this research pass.*
