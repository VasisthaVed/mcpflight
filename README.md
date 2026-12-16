<div align="center">

# mcpflight

**See what your agent's tools actually did — with the token bill attached.**

Observability for the Model Context Protocol: capture every JSON-RPC frame between
an MCP client and its servers, measure latency, errors, and **context tax**, then
replay sessions safely in CI. Local-first, redacted by default, zero telemetry.

![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![MSRV](https://img.shields.io/badge/MSRV-1.89%2B-orange.svg)
![Rust](https://img.shields.io/badge/Rust-edition%202024-dea584.svg)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)

</div>

> **The context tax:** 13 MCP servers can put ~40k tokens of tool definitions into your
> model's context before you type a word. mcpflight measures that number from your real
> traffic — per server, per tool — so you can see what your setup actually costs.

> **Status:** P0–P5 implemented in-tree (pre-release). Build from source below;
> GitHub/crates.io release pending account setup (Phase 6).

## Why

MCP is how agents reach tools (~47k servers in the official registry, ~500M SDK downloads
a month), but the wire is a black box:

- Was the tool called at all? With what arguments? Did it time out, or return `isError`?
- What did this server cost in tokens before the first prompt?
- Did a tool's description silently change since you approved it ("rug pull")?

mcpflight brings packet-capture-grade visibility to that layer, in a single Rust binary
with a terminal-native UI. It never sends your prompts or tool results anywhere.

## Quickstart (from source)

```sh
git clone https://github.com/VasisthaVed/mcpflight
cd mcpflight
cargo install --path .

# Put the shim in front of a server in your host's MCP config, e.g. Claude Code:
#   "filesystem": {
#     "command": "mcpflight",
#     "args": ["wrap", "--server-name", "filesystem", "--",
#              "npx", "-y", "@modelcontextprotocol/server-filesystem"]
#   }

mcpflight stats    # latency, error rates, context tax across all captured sessions
mcpflight tui      # timeline viewer, per server / per tool
```

> End-to-end today: `cargo test --features dev-fixture` wraps the bundled `fake-server` fixture and
> exercises capture → stats (context tax) → mock replay.

## Commands

| Command | What |
|---|---|
| `mcpflight wrap [--server-name N] -- <server command>` | Transparent per-server capture shim |
| `mcpflight init [--config <path>] [--dry-run]` | Wrap this host's stdio MCP servers in place (backs up configs) |
| `mcpflight stats [session]` | p50/p95 latency, error rate, context tax |
| `mcpflight tui [session]` | Multi-session timeline in the terminal |
| `mcpflight audit [session]` | Anomaly tripwires: manifest drift, suspicious tools, loops… |
| `mcpflight replay <session>` | **Safe mock replay** — the recording stands in for the server; upstream never runs |
| `mcpflight verify --live <session>` | Opt-in live re-fire to detect stale recordings (gated) |
| `mcpflight export <session>` | Portable JSONL traces |
| `mcpflight sessions` | List recorded sessions |
| `mcpflight prune [--older-than 30d] [--max-size 500MB] [--dry-run]` | Delete old session stores (active captures are never deleted) |
| `mcpflight doctor` | Check config, transports, permissions |

## How it works

```mermaid
flowchart LR
  A["MCP client<br/>(Claude Code, Codex, Cursor…)"] -->|"wrap shim"| L["mcpflight<br/>byte-faithful relay"]
  L -->|"forwarded unchanged"| S["MCP server"]
  L -.->|"copy, recorded async"| DB[("per-session SQLite<br/>~/.mcpflight/sessions/")]
  DB --> T["stats · TUI · replay · OTel export"]
```

- **Transparency first.** Frames are forwarded byte-for-byte; recording happens on a side
  channel that can drop (and count) records but never stalls the agent.
- **stdout is sacred.** Only protocol frames reach stdout; all logs go to stderr.
- **Redacted by default.** Credential-shaped keys/values are masked before disk.
- **Spec-current.** Relays both MCP eras (2025-11-25 and the stateless 2026-07-28 core,
  incl. MRTR `input_required` retries) without assuming a handshake.
- **OTel-native.** The event model maps to OpenTelemetry MCP semantic conventions, so
  traces plug into Sentry / Datadog / Grafana instead of competing with them.

## Context tax, honestly

Token numbers are *estimates* (canonical tool JSON counted with `o200k_base`, estimator
labeled on every figure) and a **lower bound**: payloads are redacted before storage, so a
manifest can be smaller than what the server sent. They are a reproducible index for
comparing servers and catching regressions - not a billing-exact claim. Methodology:
`docs/research/06-fix-study.md`.

## Roadmap

| Phase | Ships |
|---|---|
| P0 Foundation | ✅ scaffold, CI, frame parser, fake server |
| P1 Capture core | ✅ per-server relay, session registry, per-session SQLite recorder, pairing/latency, redaction, JSONL export |
| P2 Stats + TUI | ✅ latency/errors, **context tax report**, terminal timeline |
| P3 Replay + verify | ✅ safe mock replay + CI gates, gated live verify |
| P4 OTel export | ✅ MCP semconv spans, JSON + OTLP/HTTP push (loopback) |
| P5 Baselines + rules | ✅ manifest hash/drift, 12 anomaly tripwires, evaluation protocol doc |
| P6 Launch | 🚧 release workflow + docs ready; publish pending accounts |

Detail: [`docs/plans/PLAN.md`](docs/plans/PLAN.md) ·
Execution plan: [`docs/plans/PLAN.md`](docs/plans/PLAN.md)

## Development

```sh
cargo test --features dev-fixture             # tests
cargo fmt --check                            # formatting
cargo clippy --all-targets --features dev-fixture -- -D warnings    # lint (CI denies warnings)
cargo run --bin fake-server                  # MCP fixture server on stdio
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | cargo run --bin fake-server
```

Rust ≥ 1.89 (edition 2024). Contributions welcome — start with
[`CONTRIBUTING.md`](CONTRIBUTING.md); the process (evidence-based, one logical change per
commit) lives in [`docs/engineering/CODING_TRAIL.md`](docs/engineering/CODING_TRAIL.md).

## Documentation map

| Path | What |
|---|---|
| [`docs/plans/PLAN.md`](docs/plans/PLAN.md) | Human plan: problem, phases, risks |
| [`docs/design/ARCHITECTURE.md`](docs/design/ARCHITECTURE.md) | High-level + low-level design |
| [`docs/design/DESIGN_LANGUAGE.md`](docs/design/DESIGN_LANGUAGE.md) | Product/UX language |
| [`DECISIONS.md`](DECISIONS.md) | Decision log with rationale (D-001…) |
| [`docs/research/`](docs/research/) | Evidence base (market, industry, stack, papers, practices) |
| [`docs/references/REFERENCES.md`](docs/references/REFERENCES.md) | Curated source index |

## License

Dual-licensed under MIT **or** Apache-2.0 — [`LICENSE-MIT`](LICENSE-MIT) /
[`LICENSE-APACHE`](LICENSE-APACHE). Use whichever suits you.

---

Built in the open, with a paper trail. If mcpflight shows you something your agent did
that you didn't expect, it did its job.
