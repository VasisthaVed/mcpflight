# Getting started

## Install (from source, for now)

Prerequisites: Rust ≥ 1.89 (rustup), and a C compiler for the bundled
SQLite (`cc`). On Windows with the `windows-gnu` toolchain, point `cc` at a
real MinGW gcc — the rustup sysroot gcc has no compiler backend, and a
Cygwin `gcc.exe` on PATH will poison the SQLite build:

```powershell
# Windows (GNU toolchain) one-time per shell:
$env:CC_x86_64_pc_windows_gnu = "C:\path\to\mingw64\bin\gcc.exe"
$env:CFLAGS = "-D_WIN32_WINNT=0x0601"
```

MSVC on Windows and the default toolchains on Linux/macOS need nothing extra.

```sh
git clone https://github.com/VasisthaVed/mcpflight
cd mcpflight
cargo install --path .
mcpflight --version
```

## Capture your first session

mcpflight is a **per-server shim**: add it in front of a server command in
your host's MCP config. Example for Claude Code / Cursor / VS Code
(`mcpServers` JSON):

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "mcpflight",
      "args": ["wrap", "--server-name", "filesystem", "--",
               "npx", "-y", "@modelcontextprotocol/server-filesystem"]
    }
  }
}
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.filesystem]
command = "mcpflight"
args = ["wrap", "--server-name", "filesystem", "--",
        "npx", "-y", "@modelcontextprotocol/server-filesystem"]
```

Hosts start MCP servers in the background, so you won't see mcpflight
output attached to the server — that's expected. Everything is recorded
under `~/.mcpflight/sessions/` (override with `MCPFLIGHT_HOME`).

Payloads are **redacted by default** (credential-shaped keys/values
masked). `--capture-content off|full` stores raw frames — explicit opt-in
only, and exported files can contain secrets.

## Read what happened

```sh
mcpflight sessions            # what was recorded, when, how many errors (+ total disk)
mcpflight prune --older-than 30d --dry-run   # what retention would delete
mcpflight prune --older-than 30d --max-size 500MB   # delete old stores (active captures kept)
mcpflight stats               # latency p50/p95, errors, and the context tax per server
mcpflight stats --json        # machine-readable
mcpflight tui                 # live timeline (q quits, / filters, Enter detail)
mcpflight audit               # anomaly tripwires: manifest drift, suspicious tools, loops…
mcpflight doctor              # paths/permissions sanity check
```

The **context tax** line is the token estimate of all tool definitions in
the session (`o200k_base`, labeled as an estimate) — what your servers cost
in context before the first prompt.

## Export and replay

```sh
mcpflight export <session-prefix> --format jsonl --out bug.jsonl   # share a bug
mcpflight export <session-prefix> --format otel                    # OTel spans JSON
mcpflight replay <session-prefix>                                  # SAFE mock replay (no upstream)
```

`replay` serves the recording as a mock MCP server - the real server never
runs, so nothing can be sent, deleted, or charged twice. Use it to
reproduce a failure deterministically in CI: `replay` exits non-zero only
when a gate flag trips (`--fail-on-error`, `--max-latency-ms <N>`); see
`mcpflight replay --help`.

## Live verify (careful)

```sh
mcpflight verify --live <session-prefix> -- npx -y @modelcontextprotocol/server-filesystem
```

This **re-executes recorded tool calls against the real server** to check
whether the recording is stale. Tools not annotated `readOnlyHint: true`
are skipped unless `--allow-mutating` is passed. Annotations are untrusted
hints — treat `--live` like running the calls yourself.

## Try without a real server

```sh
cargo run --bin fake-server --features dev-fixture   # fixture MCP server (echo tool) on stdio
```

Or run the end-to-end test, which wraps the fake server and exercises
capture → stats → replay:

```sh
cargo test --features dev-fixture
```
