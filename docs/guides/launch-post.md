# Launch post (draft)

Every number below was measured on this machine; the session data is real
traffic from the runs described, not a mock.

## mcpflight v0.2.0 - see what your agent's tools actually did

MCP is how agents call tools now. But once an agent talks to three or four
servers, nobody can answer the basic questions:

- **How many tokens do my tool definitions cost before I type anything?**
  (The context tax. Independent measurements put the median MCP server at
  ~4.6k tokens of definitions - the heaviest above a whole 200k window.)
- **Which tool call was slow, and which one failed silently?**
- **Did the server change its tool descriptions after I approved it?**

`mcpflight` wraps any MCP server - stdio or Streamable HTTP - records the
traffic locally, redacts secrets before anything touches disk, and answers
those questions offline:

```bash
cargo install mcpflight

mcpflight wrap -- npx -y @modelcontextprotocol/server-filesystem .
mcpflight stats          # per-tool latency, error rate, context tax
mcpflight audit          # OWASP-tagged tripwires: rug pulls, shadowing, poisoning
mcpflight replay <session>   # the recording becomes the server - zero side effects
mcpflight verify <session> -- <server>  # drift-check the live server in CI
```

### Measured on real traffic

A five-minute working session across three wrapped servers - two backed by
hosted Nemotron models (30B and 120B) and one file-workspace server:

| Metric | Result |
|---|---|
| Wall time | 295 s |
| Frames captured | 39 (17 requests, 17 responses, 1 JSON-RPC error, 3 notifications, 1 invalid line) |
| Dropped records | **0** |
| Pairing | 17/17 requests paired |
| LLM tool-call latency | 30B p50 **19.1 s**, p95 19.8 s; 120B 2.4 s / 20.3 s |
| Workspace tool latency | p50 0.4 ms, p95 4.2 ms |
| Context tax | 171 tok (4-tool server), 66 tok each (1-tool servers), fleet 303 |

The 120B haiku call spent 20 s and returned an **empty string with
`isError: false`**. That is exactly the silent failure `mcpflight audit`
flags (`empty-result`), and exactly why you watch traffic instead of trusting
it.

### What it is not

Not a gateway, not a blocker, not a dashboard SaaS. It is a local flight
recorder with a query language (SQLite), an OTel export that plugs into
Datadog/Grafana/Honeycomb, and a replay engine deterministic enough for CI.
No telemetry, no cloud account; your payloads never leave the machine.

### Numbers about the tool itself

- 136 tests, fmt and clippy clean, 3-platform release binaries with
  checksums and build-provenance attestations
- MCP spec `2026-07-28` targeted, `2025-11-25` legacy captures still work
- Context-tax method is labeled and versioned - estimates, not billing claims

Install: `cargo install mcpflight` · [GitHub](https://github.com/VasisthaVed/mcpflight) · [crates.io](https://crates.io/crates/mcpflight)
