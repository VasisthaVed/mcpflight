# DESIGN_LANGUAGE.md - product & UX language

The design language for **mcpflight** (D-013; folder codename `mcp-lens` until P0-1 rename).
Everything here is a rule unless marked [opinion].

**Hero metric:** the **context tax** - estimated tokens of all tool definitions in a session,
measured from captured traffic (D-016). It leads the README and `stats` output.

## 1. Identity

- **Metaphor: the lens.** We make what is invisible visible. We do not judge, block, or route
  in v0 - we show. Copy should read like an instrument, not a guardian: "here is what happened",
  not "we protected you".
- **One-liner:** "See what your agent's tools actually did."
- **Personality:** calm, precise, terse. A flight recorder, not a dashboard salesman.
- **Anti-identity:** no telemetry by default, no cloud account, no "AI magic" language.

## 2. Voice & tone

| Do | Don't |
|---|---|
| State the fact: "12 calls to `filesystem.read_file`" | Hype: "powerful insights!" |
| Name the actor: "server `github` returned error -32601" | Passive: "an error occurred" |
| Quantify with basis: "~39.9k tokens (tiktoken, cl100k)" | Bare numbers with no method |
| Admit limits: "latency measured at the proxy boundary" | Overclaim |

## 3. CLI language

**Verbs** (one word, no synonyms):

| Command | Means |
|---|---|
| `mcpflight wrap -- <cmd>` | Run any MCP client/server command under capture |
| `mcpflight stats [session]` | Aggregate numbers from recorded sessions |
| `mcpflight tui [session]` | Live or recorded timeline in the terminal |
| `mcpflight replay <session>` | Replay a recording as a mock server (no side effects) |
| `mcpflight verify <session> -- <cmd>` | Drift-check: re-fire at the live server and diff |
| `mcpflight query <session> --sql <q>` | Ad-hoc SQL over one session store |
| `mcpflight audit [session]` | Heuristic tripwires over recorded traffic |
| `mcpflight export <session>` | Emit JSONL / OTel / OTLP |
| `mcpflight init` | Add `wrap` entries to host MCP configs |
| `mcpflight prune` | Retention: delete old/size-capped stores |
| `mcpflight sessions` | List recorded sessions |
| `mcpflight doctor` | Check config, transport, permissions |

**Flag grammar:** `--capture-content off|redacted|full` (default `redacted`),
`--json` on every command, `--db <path>`, `--session <id>`, `--fail-on-error`,
`--max-latency-ms <n>`. Long flags only; short flags only for `-h`, `-V`.

**Output rule:** human-readable by default, `--json` always available, never mixed.
Machine output goes to stdout; logs always to stderr (stdout is protocol-sacred).

## 4. TUI visual language

- **Layout:** three zones - header (session, transport, clock), timeline (scrollable
  frame list), footer (per-server stats strip + key hints). Details pane on selection.
- **Color semantics (never color alone):**
  - red `#e5484d` = error / failed call
  - amber `#f5a524` = warning (slow, suspicious, dropped records)
  - cyan `#4ccce6` = info / request
  - green `#46a758` = ok / response
  - dim = timestamps, ids, noise
- Every color cue has a glyph or text label (`ERR`, `SLOW 1.2s`, `DROP 3`).
- **Density:** one line per frame: `12:04:11.382  c2s  tools/call  filesystem.read  42ms  1.2k tok  ok`
- **Keys:** `q` quit, `/` filter, `enter` detail, `r` replay selection, `e` export,
  `g/G` top/bottom, `?` help.
- **Monochrome-safe:** the UI must be fully readable with color off (`NO_COLOR`).

## 5. Error message grammar

`<what failed> - <why> - <what to do>`

Example: `cannot open database C:\Users\x\.mcpflight\sessions.db - file is locked by another mcpflight instance - close it or pass --db <path>`

Never: "Something went wrong", "Error: unknown error", stack traces in the default output
(only with `RUST_BACKTRACE=1`).

## 6. Naming inside the product

- A captured exchange is a **frame**; a run of frames is a **session**; paired traffic is a
  **call** (request + response).
- Servers are named by their config key, tools by their MCP name (`server:tool`).
- File formats: `.mcptrace` (JSONL, one frame per line); per-session SQLite stores
  `<session-id>.db` under `~/.mcpflight/sessions/` (D-014).

## 7. Documentation language

Diátaxis split: `docs/guides/` (how-to), `docs/reference/` (facts), `docs/explanation/`
(why), `docs/research/` (evidence). Every number in docs cites its basis or is labeled
estimate. Diagrams are Mermaid text, never screenshots of diagrams.

## 8. Accessibility & safety defaults

- `NO_COLOR` respected; screen-reader-friendly plain mode `--plain`.
- Content capture is `redacted` by default (secret-like keys and values masked).
- Network surfaces are loopback-only and opt-in: the HTTP capture proxy binds `127.0.0.1`
  (non-loopback binds are refused) and OTLP export pushes to a collector you choose.
- All recorded payloads are user-owned data: `mcpflight export` and `mcpflight purge` exist
  from day one.
