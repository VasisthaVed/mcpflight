# ARCHITECTURE.md - high-level and low-level design

> Status: v0 design fixed 2026-12-14 after `docs/research/06-fix-study.md` (topology, store
> contention, replay safety); refreshed 2026-12-18 for v0.2.0 (HTTP capture, live verify,
> query/audit/init/prune shipped). Backed by `docs/research/03-engineering-practices.md`
> (stack, relay-vs-proxy decision, SQLite schema) and
> `docs/research/02-industry-messaging.md` (OTel).

## 1. High-level design (HLD)

### 1.1 Context

```mermaid
flowchart LR
  subgraph Host["Host (developer machine)"]
    A["AI agent / MCP client<br/>(Claude Code, Codex, opencode, ...)"]
    L["mcpflight wrap<br/>(per-server shim, one per server)"]
    S1["MCP server A<br/>(stdio child)"]
    S2["MCP server B<br/>(stdio child)"]
    DB[("session stores<br/>~/.mcpflight/sessions/<id>.db")]
    T["TUI / stats / replay<br/>(aggregate via registry)"]
  end
  A <-- "stdin/stdout JSON-RPC" --> L
  L <-- "stdin/stdout" --> S1
  L <-- "stdin/stdout" --> S2
  L --> DB
  DB --> T
  T -. "replay requests" .-> S1
  X["OTLP backend (Sentry, Datadog, Grafana)<br/>phase 4"] -. "export" .- T
```

### 1.2 Principles

1. **Transparency first.** The proxy relays bytes unchanged; recording is a side effect that
   must never alter or delay the protocol stream (bounded channel + drop counter).
2. **stdout is sacred.** Only JSON-RPC frames go to stdout; every log goes to stderr.
3. **Local-first, private by default.** Network surfaces are loopback-only and opt-in (the HTTP
   capture proxy refuses non-loopback binds; OTLP export pushes only to a collector you name);
   content is redacted by default.
4. **OTel-native.** Our event model maps 1:1 to OTel MCP semconv (`mcp.method.name`,
   `gen_ai.tool.name`, `error.type`, `jsonrpc.request.id`, `network.transport`).
5. **Facts, not verdicts.** v0 records and measures; scoring/rules come later on top of the
   same data model.

### 1.3 v0 scope / non-goals

In (v0.2.0): stdio and Streamable HTTP capture (`wrap --` / `wrap --url`), SQLite store,
stats/query/audit, TUI, mock replay and live verify, JSONL/OTel/OTLP export, init, prune,
completions/man.
Out: blocking/enforcement, gateway routing, fleet/hosted mode, config-file precedence
(§2.8 - only `MCPFLIGHT_HOME` is read today).

### 1.4 Installation topology (per-server shim) - D-014

`mcpflight wrap` is installed **per MCP server**, in the host's MCP config, in front of the
server command - the pattern used by mcp-scope, mcp-cassette, and mcpscope. It is *never*
wrapped around the agent process: agent↔server pipes are internal to the host and invisible
to an outer wrapper.

```json
// Claude Code / Cursor / VS Code style host config
{ "mcpServers": { "filesystem": {
  "command": "mcpflight",
  "args": ["wrap", "--server-name", "filesystem", "--", "npx", "-y", "@modelcontextprotocol/server-filesystem"]
}}}
```

```toml
# Codex (~/.codex/config.toml)
[mcp_servers.filesystem]
command = "mcpflight"
args = ["wrap", "--server-name", "filesystem", "--", "npx", "-y", "@modelcontextprotocol/server-filesystem"]
```

- `--server-name` defaults to a guess from the command basename (mcp-scope does the same).
- Each `wrap` process owns exactly one session store file and registers itself in
  `~/.mcpflight/sessions/` (registry dir). `stats`/`tui` scan the registry and aggregate -
  that aggregation across per-server shims *is* the fleet view.

## 2. Low-level design (LLD)

### 2.1 Module tree

```
src/
  main.rs            # entry, clap dispatch (inline command definitions)
  lib.rs             # library root: module list, shared docs
  frame/             # newline JSON-RPC parser, frame model
  relay.rs           # byte-faithful stdio pump + Recorder (pairing, manifests)
  http.rs            # loopback reverse proxy for Streamable HTTP (`wrap --url`)
  store.rs           # SQLite writer, queries, schema versioning/migrations
  stats.rs           # percentiles, per-tool stats, context tax, fleet loading
  tui.rs             # ratatui app, views, keymap
  replay.rs          # mock replay (recording served as the server)
  verify.rs          # live verify: re-fire at the real server and diff
  export.rs          # JSONL, OTel spans, OTLP push
  rules.rs           # anomaly rules (`audit`) over recorded sessions
  redact.rs          # default redaction policy + keyed placeholders
  retention.rs       # prune policy
  init.rs            # host-config editing (VS Code, Codex, ...)
  tree.rs            # process-tree termination (Job Object / process group)
  config.rs          # paths and env (`MCPFLIGHT_HOME`)
```

### 2.2 Capture path (sequence)

```mermaid
sequenceDiagram
  participant Agent as Agent (client)
  participant Relay as mcpflight relay
  participant Child as MCP server
  participant Rec as Recorder (bounded ch)
  participant DB as SQLite writer
  participant TUI

  Agent->>Relay: stdout frame (bytes)
  Relay->>Child: forward unchanged (stdin)
  Relay->>Rec: try_send(copy)
  alt channel full
    Relay->>Relay: dropped += 1 (never block)
  end
  Child-->>Relay: response frame
  Relay-->>Agent: forward unchanged
  Relay->>Rec: try_send(copy)
  Rec->>DB: batch insert (BEGIN/COMMIT)
  DB-->>TUI: broadcast event
```

### 2.3 Frame pairing

- A response pairs with the most recent unanswered request with the same `rpc_id`,
  direction reversed. IDs are sender-scoped: never pair same-direction.
- Track `request_id` (FK to the request frame), `latency_us`, `is_error`, `error_code`.
- Notifications (`id` absent) are recorded unpaired. Invalid lines recorded as `kind=invalid`.

### 2.4 Storage

SQLite (WAL, synchronous=NORMAL, busy_timeout=5000). Tables `sessions` and `frames` -
full schema and stats SQL in `docs/research/03-engineering-practices.md` §Storage schema.
One writer connection per session, batched transactions; readers (TUI/stats) open read-only.

**Per-session files (D-014).** Each `wrap` writes `~/.mcpflight/sessions/<id>.db` and a
registry entry; aggregation reads many files. This removes multi-process write contention by
construction (SQLite WAL admits one writer at a time; `busy_timeout=5000` + `BEGIN IMMEDIATE`
+ short transactions make a shared DB viable — mcpscope does exactly that — but per-session
files are simpler and safer for v0). If a shared DB is ever adopted: `busy_timeout` on every
connection, `BEGIN IMMEDIATE` for writes, no slow work inside transactions.

### 2.5 Backpressure & shutdown

- Bounded channel (default 4096 frames); on overflow increment `dropped_records`, surface in TUI.
- **Forward first, process the copy.** The pump forwards original bytes immediately; parsing,
  redaction, pairing, and token estimation happen only on the recorder side. Nothing slow or
  fallible may sit on the forwarding path - a large payload must never stall the agent.
- Half-close: client stdin EOF → close child stdin → wait with timeout → kill child
  (Windows: Job Object). P1-1 spikes `tokio-process-tools` (Job Object + lossy streams,
  MSRV 1.89) against a hand-rolled `windows`-crate implementation; see research 06 Q6.
- On SIGINT: drain channel, commit batch, close DB, then exit.

### 2.6 Redaction pipeline

Always-on key denylist (`authorization`, `api_key`, `token`, `secret`, `password`, `cookie`,
`private_key`) + value patterns (bearer tokens, `sk-...`, PEM blocks, JWTs). Policy:
`off | redacted (default) | full`. Redaction happens before the payload hits SQLite.

### 2.7 Replay path - mock by default (D-015)

Two operations, never conflated:

- **`replay <session>` (default, safe):** serve the recording as a mock MCP server -
  recorded `tools/list` and responses matched by method + canonical arguments; repeated
  identical calls answered in recorded order; unknown calls get a JSON-RPC error. The real
  upstream is never contacted, so no side effects can occur. Used for CI gates
  (`--fail-on-error`, `--max-latency-ms`).
- **`verify --live <session>` (opt-in, shipped):** re-fire recorded requests at the real
  upstream and diff responses, to detect cassette staleness. By default it *skips* tools
  whose recorded annotations lack `readOnlyHint: true`; mutating tools need
  `--allow-mutating`. Annotations are untrusted hints (MCP blog 2026-03-16) - they filter,
  they never authorize.

Deterministic by design: the tool boundary is replayed, not the model.

### 2.8 Config precedence

Planned precedence (not implemented yet - v0 reads `MCPFLIGHT_HOME` only):
`--flags` > env `MCPFLIGHT_*` > project `./mcpflight.toml` > user `~/.mcpflight/config.toml`
> defaults.

### 2.9 Failure modes

| Failure | Behavior |
|---|---|
| Child crashes | Session marked ended, frames flushed, exit code propagated |
| DB locked | Retry with busy_timeout, then clear error per design language |
| Malformed frame | Record as `invalid`, forward anyway |
| Dropped records | Counted + shown; never silent |
