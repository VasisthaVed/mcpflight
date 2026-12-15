# mcp-lens — Engineering Practices Research (Rust)

**Researched:** 2026-12-14
**Toolchain baseline:** Rust 1.100.1 stable, released 2026-11-27 ([Rust release notes](https://doc.rust-lang.org/stable/releases.html), [version.rs](https://version.rs/))
**MCP spec target:** 2026-07-28, with backward compatibility for 2025-11-25 and earlier
**Scope:** MCP Rust SDK, MCP wire protocol, Rust stack, project layout, CI/release, testing, licensing, performance.

> Verification method: every crate version and MSRV below was read from the crates.io API (`https://crates.io/api/v1/crates/{name}` and `/versions`) on 2026-12-14, not recalled from memory. Items I could not verify are marked **UNVERIFIED:**.

---

## Executive summary

- **The Rust MCP ecosystem is mature enough for this tool.** The official SDK is `rmcp` (modelcontextprotocol/rust-sdk), currently **3.14.0** (published 2026-12-14), Apache-2.0, MSRV **1.88**, edition 2024. It implements the stable MCP **2026-07-28** spec and remains compatible with **2025-11-25** and earlier ([rmcp on crates.io](https://crates.io/crates/rmcp), [rust-sdk README](https://github.com/modelcontextprotocol/rust-sdk)).
- **The protocol changed shape in 2026-07-28.** MCP is now stateless: no `initialize` handshake, per-request metadata in `_meta`, and `server/discover` replaces the capability exchange. Legacy peers (2025-11-25 and older) still use `initialize` → result → `notifications/initialized`. A proxy must relay both eras without assuming either ([2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog), [2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)).
- **Recommended architecture: a byte-faithful stdio relay for capture, with `rmcp` used for replay and (later) HTTP work.** Forwarding each `ServerHandler` method through a `Peer<RoleClient>` works (and is what existing Rust proxies such as `rmcp-proxy`, `hyper-mcp-proxy`, and `mcp-rtk` do), but it is per-method and therefore lossy for unknown methods and exact payloads. An observability tool should record raw frames and forward them unchanged ([rmcp-proxy](https://docs.rs/crate/rmcp-proxy/latest), [hyper-mcp-proxy](https://github.com/hyper-mcp-rs/hyper-mcp-proxy), [mcp-rtk proxy source](https://docs.rs/mcp-rtk/latest/src/mcp_rtk/proxy.rs.html)).
- **Stack:** `clap` 4.6.10, `ratatui` 0.30.2 + `crossterm` 0.29.0, `tokio` 1.54.2, `serde` 1.0.230 / `serde_json` 1.0.157, `rusqlite` 0.44.0 (bundled SQLite) rather than `sqlx` 0.9.1, `tracing` 0.1.44 + `tracing-subscriber` 0.3.23, `anyhow` 1.0.105 + `thiserror` 2.0.21, `insta` 1.49.0, `proptest` 1.12.0, `criterion` 0.8.2.
- **MSRV:** set `rust-version = "1.89"` initially. That is the highest MSRV among the runtime dependencies (`rusqlite` 0.44 requires 1.89; `rmcp` 3.14 and `ratatui` 0.30 require 1.88; `tokio`/`clap` require 1.85). `sqlx` would raise the floor to **1.94**.
- **Release:** `cargo-dist` 0.34.0 generates the GitHub release workflow; `cargo-release` 1.1.7 handles version bump/tag/publish. Build Linux (gnu + musl, x64 + arm64), macOS (x64 + arm64), and Windows (x64 + arm64) on native runners where possible.
- **License:** dual **MIT OR Apache-2.0** is the Rust-ecosystem default and is recommended ([Rust API Guidelines, C-PERMISSIVE](https://rust-lang.github.io/api-guidelines/necessities.html)). Comparable MCP tools are split: `mcpobservatory` Apache-2.0, `mcpscope` MIT, `mcplens` MIT, `rmcp-proxy` MIT, `mcp-proxy` (Rust) Apache-2.0/MIT.
- **Performance:** on a hello-world benchmark, a Rust binary starts in **0.60 ms** vs **12.5 ms** for CPython and **35.5 ms** for Node, and a stripped Rust binary is **330 KiB** vs a **66 MB** Node runtime or **108 MB** CPython installation ([CanuteTheGreat, 2026-12-10](https://blog.canutethegreat.com/index.php/2026/12/10/language-showdown-part-2-startup-build-size/)). For a proxy launched once per MCP session this is nice-to-have, not decisive; the real wins are single-binary distribution and no runtime dependency.
- **Biggest risks:** MCP spec churn; losing transparency if the proxy speaks typed MCP instead of raw frames; writing anything non-protocol to stdout; Windows stdio quirks; capturing secrets; SQLite WAL-reset bug in SQLite < 3.51.3; and cross-compiling bundled SQLite.

---

## Verified stack table

All versions below were read from the crates.io API on **2026-12-14**. Each crate name in the first column links to its crates.io page. MSRV is the `rust_version` published in crates.io version metadata unless a docs page is cited.

### Runtime dependencies

| Crate | Version | Purpose | Why |
|---|---|---|---|
| [rmcp](https://crates.io/crates/rmcp) | **3.14.0** | MCP protocol SDK (client + server, stdio + Streamable HTTP) | Official SDK from the MCP org; Apache-2.0; MSRV 1.88; implements 2026-07-28 and is compatible with 2025-11-25 and earlier ([README](https://github.com/modelcontextprotocol/rust-sdk)). Needed for replay, typed MCP work, and future HTTP transports. |
| [clap](https://crates.io/crates/clap) | **4.6.10** | CLI parsing | De-facto standard; derive API; MSRV 1.85; MIT OR Apache-2.0. |
| [ratatui](https://crates.io/crates/ratatui) | **0.30.2** | TUI widgets, layout, terminal abstraction | The maintained Rust TUI library (successor of tui-rs); MIT; MSRV 1.88; `TestBackend` for tests ([docs](https://docs.rs/ratatui)). |
| [crossterm](https://crates.io/crates/crossterm) | **0.29.0** | Terminal backend, raw mode, key events | Cross-platform terminal input/output used with ratatui; MIT; MSRV 1.63. |
| [tokio](https://crates.io/crates/tokio) | **1.54.2** | Async runtime, process and pipe I/O | `rmcp` is tokio-based, so tokio is required anyway; needed for child-process pipes, channels, signals; MSRV 1.85. |
| [serde](https://crates.io/crates/serde) | **1.0.230** | Serialization traits | Required by `rmcp` and `serde_json`. |
| [serde_json](https://crates.io/crates/serde_json) | **1.0.157** | JSON-RPC parsing and storage | Streaming/raw-value support; compact serialization escapes newlines, which keeps stdio framing valid. |
| [rusqlite](https://crates.io/crates/rusqlite) | **0.44.0** | Embedded SQLite storage | Synchronous, thin, bundled SQLite; ideal for a single-writer local tool; MIT; MSRV 1.89. See the rusqlite vs sqlx section. |
| [tokio-rusqlite](https://crates.io/crates/tokio-rusqlite) | **0.10.0** (optional) | Async adapter over rusqlite | Lets the writer live on its own thread without hand-rolling the channel; MIT. A dedicated thread + `std::sync::mpsc`/`tokio::sync::mpsc` is an equally valid alternative. |
| [tracing](https://crates.io/crates/tracing) | **0.1.44** | Structured logging/diagnostics | Already a dependency of `rmcp`; spans for proxy/DB/TUI tasks. |
| [tracing-subscriber](https://crates.io/crates/tracing-subscriber) | **0.3.23** | Log filtering and formatting | `EnvFilter`; **must** write to stderr, never stdout. |
| [anyhow](https://crates.io/crates/anyhow) | **1.0.105** | Application-level error context | Convenient at the binary boundary (`main`/commands), not in library APIs. |
| [thiserror](https://crates.io/crates/thiserror) | **2.0.21** | Typed error enums in the library | Keeps proxy/store errors matchable for tests and callers. |
| [jiff](https://crates.io/crates/jiff) | **1.1.1** (optional) | Timestamps | `rmcp` already depends on `jiff ^1`; sharing it avoids a second datetime crate. Store epoch microseconds in SQLite regardless. |
| [uuid](https://crates.io/crates/uuid) | **1.29.3** (optional) | Session IDs | UUIDv7 gives sortable, time-ordered IDs if you prefer them over an integer session key. |
| [tiktoken-rs](https://crates.io/crates/tiktoken-rs) | **0.12.1** (optional) | Token estimates | Approximate only; tokenizers differ per model. Label the column `estimated_tokens` and store the tokenizer name. |

### Development and test-only

| Crate | Version | Purpose | Why |
|---|---|---|---|
| [insta](https://crates.io/crates/insta) | **1.49.0** | Snapshot assertions (JSON-RPC transcripts, TUI buffers) | `assert_json_snapshot!` / `assert_compact_json_snapshot!` serialize any `Serialize` value; `cargo insta review` workflow ([docs](https://docs.rs/insta/latest/insta/macro.assert_json_snapshot.html)). |
| [cargo-insta](https://crates.io/crates/cargo-insta) | **1.49.0** | Snapshot review CLI | Pairs with `insta`; same release version. |
| [proptest](https://crates.io/crates/proptest) | **1.12.0** | Property-based tests | Frame parser round-trips, line splitter invariants, ID correlation; MSRV 1.88. |
| [criterion](https://crates.io/crates/criterion) | **0.8.2** | Benchmarks | Stable-channel benchmarking with statistics; MSRV 1.86; `[[bench]] harness = false`. |
| [assert_cmd](https://crates.io/crates/assert_cmd) | **2.2.2** | CLI integration tests | Locates the built binary via `CARGO_BIN_EXE_*` and asserts exit status/stdout/stderr. |
| [predicates](https://crates.io/crates/predicates) | **3.1.4** | Assertions for CLI output | Used with `assert_cmd`. |
| [tempfile](https://crates.io/crates/tempfile) | **3.27.0** | Isolated temp DB/config dirs | Prevents tests from touching the user's real SQLite file. |
| [termlens](https://crates.io/crates/termlens) | **0.11.12** (candidate) | PTY end-to-end TUI tests | Young crate (about 19k downloads); evaluate before committing. `expectrl` 0.9.0 is a more established alternative. **UNVERIFIED:** maturity and Windows support. |
| [expectrl](https://crates.io/crates/expectrl) | **0.9.0** | PTY interaction tests | Mature expect-like automation for driving the real binary. |

### Release and CI tooling

| Tool | Version | Purpose | Why |
|---|---|---|---|
| [cargo-dist](https://crates.io/crates/cargo-dist) | **0.34.0** | Cross-platform release artifacts + generated GitHub Actions workflow | Supports Windows/Linux/macOS x64+arm64, archives, installers, checksums; `dist init` generates `release.yml` ([docs](https://axodotdev.github.io/cargo-dist/book/)). |
| [cargo-release](https://crates.io/crates/cargo-release) | **1.1.7** | Version bump, commit, tag, publish | Integrates with dist via tags (`v1.0.0` = unified workspace release) ([dist + cargo-release guide](https://axodotdev.github.io/cargo-dist/book/workspaces/cargo-release-guide.html)). |
| [cargo-nextest](https://crates.io/crates/cargo-nextest) | **0.9.152** | Faster test runner | Optional; parallel test binaries, better retries/output. `cargo test` is sufficient initially. |
| [cargo-deny](https://crates.io/crates/cargo-deny) | **0.22.3** | License/advisory/duplicate checks | Catches a GPL dependency or an RUSTSEC advisory in CI. |
| [cargo-hack](https://crates.io/crates/cargo-hack) | **0.6.48** | Feature/version matrix checks | `cargo hack check --rust-version` verifies the declared MSRV ([docs](https://github.com/taiki-e/cargo-hack)). |

**Toolchain:** Rust **1.100.1** stable (2026-11-27) is current ([Rust releases](https://doc.rust-lang.org/stable/releases.html)). `rmcp` and `ratatui` are edition 2024 crates (crates.io metadata); edition 2024 requires Rust 1.85+ ([Rust 2024 edition guide](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)). MSRV recommendation: **1.89** (see MSRV policy).

---

## MCP Rust SDK findings

### rmcp is the official SDK

- Repository: [modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk). Crates: `rmcp` (core) and `rmcp-macros` (tool/prompt macros).
- Current version **3.14.0**, published **2026-12-14**, Apache-2.0, MSRV **1.88**, edition 2024, roughly 65M total downloads and 2,800+ dependents ([crates.io](https://crates.io/crates/rmcp)).
- It implements the stable MCP **2026-07-28** specification and remains fully compatible with **2025-11-25** and earlier ([README](https://github.com/modelcontextprotocol/rust-sdk)).
- 3.x is a major break from 2.x: result types gained `resultType`, `tools/call`/`prompts/get`/`resources/read` can return `InputRequiredResult` (MRTR), and the Tasks API moved to an extension ([migration guide](https://github.com/modelcontextprotocol/rust-sdk/discussions/969)).

### API shape

From the [transport module docs](https://docs.rs/rmcp/latest/rmcp/transport/index.html) and [Peer docs](https://docs.rs/rmcp/latest/rmcp/service/struct.Peer.html):

- **Services:** implement `ServerHandler` (when acting as an MCP server) or `ClientHandler` (when acting as an MCP client). `ServiceExt::serve(transport)` starts the service and returns a running handle.
- **Peer:** `Peer<RoleClient>` / `Peer<RoleServer>` is the typed handle to the other side. It exposes methods such as `list_tools`, `call_tool`, `call_tool_once`, `read_resource`, `get_prompt`, `send_request`, `send_notification`, `notify_cancelled`, `notify_progress`, and `peer_info`.
- **Transport:** the public trait is:

```rust
pub trait Transport<R>: Send
where
    R: ServiceRole,
{
    type Error: std::error::Error + Send + Sync + 'static;

    fn send(&mut self, item: TxJsonRpcMessage<R>)
        -> impl Future<Output = Result<(), Self::Error>> + Send + 'static;

    fn receive(&mut self)
        -> impl Future<Output = Option<RxJsonRpcMessage<R>>> + Send;

    fn close(&mut self)
        -> impl Future<Output = Result<(), Self::Error>> + Send;
}
```

  Source: [docs.rs Transport](https://docs.rs/rmcp/latest/rmcp/transport/trait.Transport.html). Note the `send` future must be `Send + 'static` (it cannot borrow `&mut self`), and a dropped `send` future must not leave a partial message on the wire. This matters if you try to wrap a transport to record messages: a naive `async fn send(&mut self, ...)` wrapper will not satisfy the `'static` bound. **UNVERIFIED:** the exact wrapper pattern that satisfies it without buffering the whole message yourself.

- **Built-in transports:**

| Peer | Client side | Server side |
|---|---|---|
| stdio | `TokioChildProcess` (`transport-child-process`) | `stdio()` (`transport-io`) |
| Streamable HTTP | `StreamableHttpClientTransport` (`transport-streamable-http-client[-reqwest]`) | `StreamableHttpService` (`transport-streamable-http-server`) |
| In-process / tests | `WorkerTransport` (`transport-worker`), `AsyncRwTransport`, `SinkStreamTransport` | same |

  Source: [transport docs](https://docs.rs/rmcp/latest/rmcp/transport/index.html).
- **Client lifecycle modes (3.x):** `serve()` keeps the legacy `initialize` lifecycle; `ClientServiceExt::serve_with_lifecycle` selects `ClientLifecycleMode::Initialize`, `Discover`, or `Auto` (probe `server/discover`, fall back to legacy). See the [README](https://github.com/modelcontextprotocol/rust-sdk).

### Writing a proxy with rmcp

There is **no dedicated official proxy example** in the rmcp README as of 3.14.0. Existing Rust proxies implement the downstream side as an `ServerHandler` and hold a `Peer<RoleClient>` (or `RunningService`) for the upstream side:

- `rmcp-proxy` 0.1.3 (MIT) forwards stdio ↔ SSE by implementing `ServerHandler` methods that call the corresponding `RunningService<RoleClient, _>` methods ([docs.rs source](https://docs.rs/crate/rmcp-proxy/latest/source/src/proxy_handler.rs)).
- `hyper-mcp-proxy` describes `src/proxy.rs` as a `ProxyHandler` implementing `rmcp::ServerHandler`, one instance per session ([README](https://github.com/hyper-mcp-rs/hyper-mcp-proxy)).
- `mcp-rtk` holds `upstream: Peer<RoleClient>`, implements `ServerHandler`, and forwards `list_tools`/`call_tool` ([proxy.rs source](https://docs.rs/mcp-rtk/latest/src/mcp_rtk/proxy.rs.html)).
- `mcp-streamable-proxy` documents a `ProxyHandler` between Streamable HTTP sessions and a backend ([docs.rs](https://docs.rs/mcp-streamable-proxy/latest/mcp_streamable_proxy/)).

Minimal Cargo setup:

```toml
[dependencies]
rmcp = { version = "3.14", features = [
    "client", "server",
    "transport-child-process",  # client-side stdio (spawn a server)
    "transport-io",             # server-side stdio (be an MCP server)
    "transport-worker",         # in-process transport for tests
] }
tokio = { version = "1.54", features = [
    "rt-multi-thread", "macros", "process", "io-std", "io-util", "sync", "time", "signal",
] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
```

Connect to the upstream server and serve the downstream client:

```rust
use rmcp::{
    ServiceExt,
    transport::{ConfigureCommandExt, TokioChildProcess, stdio},
};
use tokio::process::Command;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Upstream: mcp-lens is the MCP client of the real server.
    let upstream = ()
        .serve(TokioChildProcess::new(Command::new("npx").configure(|cmd| {
            cmd.arg("-y").arg("@modelcontextprotocol/server-everything");
        }))?)
        .await?;

    // Downstream: mcp-lens is the MCP server for the AI agent.
    let proxy = ProxyHandler::new(upstream.peer().clone());
    let downstream = proxy.serve(stdio()).await?;
    downstream.waiting().await?;
    Ok(())
}
```

The forwarding handler (illustrative; see the caveat below):

```rust
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::*,
    service::{Peer, RequestContext, RoleClient},
};

#[derive(Clone)]
struct ProxyHandler {
    upstream: Peer<RoleClient>,
    peer: Option<Peer<RoleServer>>,
    cached_info: ServerConfig, // mirror the upstream capabilities once at startup
}

impl ServerHandler for ProxyHandler {
    fn get_info(&self) -> ServerConfig { self.cached_info.clone() }
    fn get_peer(&self) -> Option<Peer<RoleServer>> { self.peer.clone() }
    fn set_peer(&mut self, peer: Peer<RoleServer>) { self.peer = Some(peer); }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let started = std::time::Instant::now();
        let result = self.upstream.list_tools(request).await;
        record("tools/list", started.elapsed(), &result); // mcp-lens recorder
        result.map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let started = std::time::Instant::now();
        // `call_tool_once` passes an MRTR `input_required` result through
        // instead of driving the extra rounds inside the proxy.
        let result = self.upstream.call_tool_once(request).await;
        record("tools/call", started.elapsed(), &result);
        result.map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }

    // ... list_resources, read_resource, list_prompts, get_prompt,
    // on_progress, on_cancelled, etc.
}
```

**Why this is not enough for mcp-lens:** a per-method `ServerHandler` proxy only forwards methods it implements. Unknown methods, extension methods, exact JSON bytes, and some notification ordering can be lost or rewritten. For an observability tool whose job is to show what actually crossed the wire, capture at the byte/line layer instead:

```rust
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Clone, Copy)]
enum Direction { ClientToServer, ServerToClient }

async fn pump<R, W>(
    reader: R,
    mut writer: W,
    direction: Direction,
    tx: tokio::sync::mpsc::Sender<Frame>,
) -> std::io::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut reader = BufReader::new(reader);
    let mut line = Vec::with_capacity(8 * 1024);
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line).await?;
        if n == 0 { break; }                        // EOF: propagate half-close
        let frame = Frame::parse(direction, &line); // metadata copy; raw bytes kept
        let _ = tx.try_send(frame);                 // never block the protocol path
        writer.write_all(&line).await?;
        writer.flush().await?;
    }
    writer.shutdown().await
}
```

Run `pump(client_stdin, child_stdin, ClientToServer, tx.clone())` and `pump(child_stdout, client_stdout, ServerToClient, tx)` concurrently with `tokio::try_join!`. `Frame::parse` and `Frame` are ours; the tokio APIs (`AsyncBufReadExt::read_until`, `AsyncWriteExt::write_all`) are standard.

### Alternative Rust MCP crates

| Crate | Version | License | Notes |
|---|---|---|---|
| [rmcp](https://crates.io/crates/rmcp) | 3.14.0 | Apache-2.0 | Official; most used; 2026-07-28. Recommended. |
| [rust-mcp-sdk](https://crates.io/crates/rust-mcp-sdk) | 2.1.1 | MIT | Community SDK from rust-mcp-stack; MSRV 1.89; claims Tier 1 conformance and 100% of the official conformance suite for 2026-07-28 ([README](https://github.com/rust-mcp-stack/rust-mcp-sdk)). Strong alternative. |
| [mcpkit](https://github.com/praxiomlabs/mcpkit) | 0.7 (per README) | Apache-2.0 | Macro-centric (`#[mcp_server]`), runtime-agnostic, implements 2025-11-25 with four-version negotiation ([README](https://github.com/praxiomlabs/mcpkit)). |
| [turbomcp](https://crates.io/crates/turbomcp) | 4.0.0-beta.3 | MIT | Macro-driven; speaks 2025-06-18, 2025-11-25, 2026-07-28 ([are we learning yet](https://www.arewelearningyet.com/agents/)). Beta. |

Recommendation: use `rmcp` for the official protocol model and the best ecosystem support, and keep the relay independent of the SDK so swapping it later is cheap.

### MCP spec details a proxy must respect

All from the official specification unless noted.

1. **JSON-RPC 2.0 base.** Every message follows JSON-RPC 2.0 ([jsonrpc.org](https://www.jsonrpc.org/specification)). Requests have a string or integer `id`; MCP forbids `null` IDs. Notifications have no `id` and must not be answered. Responses carry either `result` or `error` ([MCP 2026-07-28 basics](https://modelcontextprotocol.io/specification/2026-07-28/basic)).
2. **`resultType` discriminator (2026-07-28).** Successful results now include `resultType`: `"complete"`, `"input_required"` (MRTR), or extension-defined values. Clients must treat an absent `resultType` as `"complete"` for backward compatibility. A proxy should store it rather than parse only the old shape ([MCP basics](https://modelcontextprotocol.io/specification/2026-07-28/basic)).
3. **stdio framing.** One JSON-RPC message per line; messages are newline-delimited and **MUST NOT contain embedded newlines**. The server reads stdin and writes stdout; stdout must contain **only** valid MCP messages; stderr is for any logging. The client must not write non-MCP data to stdin. Shutdown is by closing the child's stdin and waiting; escalate to terminate/kill on timeout ([stdio spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)).
4. **Message directions.** In 2026-07-28, servers do not initiate JSON-RPC requests and clients do not send responses; server-to-client interactions are carried inside `InputRequiredResult` (MRTR). In 2025-11-25 and earlier, servers *can* send requests to clients (`sampling/createMessage`, `elicitation/create`, `roots/list`), so a proxy must relay both directions generically if it supports legacy peers ([transports overview](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports), [2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)).
5. **Statelessness (2026-07-28).** Each request carries protocol version and client capabilities in `_meta` (`io.modelcontextprotocol/protocolVersion`, `clientCapabilities`, optional `clientInfo`); servers may identify themselves in result `_meta`. There is no `initialize` handshake and no protocol-level session ([MCP basics](https://modelcontextprotocol.io/specification/2026-07-28/basic), [changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog)).
6. **Legacy initialize handshake.** For 2025-11-25 and earlier: client sends `initialize` (protocolVersion, capabilities, clientInfo); server replies with its protocolVersion, capabilities, serverInfo, optional instructions; client sends `notifications/initialized`. Version negotiation: server echoes the requested version if supported, otherwise returns one it supports ([2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)).
7. **Streamable HTTP.** Each JSON-RPC message is its own HTTP POST to one MCP endpoint. The client must send `Accept: application/json, text/event-stream`. The response is either a single JSON object or a request-scoped SSE stream. 2026-07-28 removed the GET stream and protocol sessions; legacy versions (2025-03-26 … 2025-11-25) had `Mcp-Session-Id`, GET streams, server requests on SSE, and `Last-Event-ID` resumption. Headers mirror body fields: `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name` (and `Mcp-Param-*` from `x-mcp-header`), with `-32020 HeaderMismatch` on mismatch ([Streamable HTTP spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http)).
8. **Error codes.** Standard JSON-RPC: `-32700` parse, `-32600` invalid request, `-32601` method not found, `-32602` invalid params, `-32603` internal. MCP reserves `-32020` HeaderMismatch, `-32021` MissingRequiredClientCapability, `-32022` UnsupportedProtocolVersion. `-32002` (resource not found) is legacy and must not be emitted by 2026-07-28 implementations, though clients should still accept it ([MCP basics — error codes](https://modelcontextprotocol.io/specification/2026-07-28/basic)).
9. **Primitives.** Server features: resources, prompts, tools (plus deprecated logging). Client features: elicitation; sampling and roots are deprecated in 2026-07-28. Utilities: completion and pagination ([MCP overview](https://modelcontextprotocol.io/specification/2026-07-28/basic)). Method names a recorder will see include `tools/list`, `tools/call`, `resources/list`, `resources/read`, `resources/templates/list`, `prompts/list`, `prompts/get`, `completion/complete`, `server/discover`, `subscriptions/listen`, plus notifications and legacy `initialize`/`notifications/initialized` (see rmcp `Peer` method list: [docs.rs](https://docs.rs/rmcp/latest/rmcp/service/struct.Peer.html)).
10. **Pagination.** List methods use `next_cursor`; a proxy must pass cursors through unchanged and not merge pages unless explicitly replaying ([rmcp README](https://github.com/modelcontextprotocol/rust-sdk)).

---

## Architecture sketch

### Data flow (stdio, v1)

```
┌────────────┐    stdin      ┌──────────────────────────────┐    stdin     ┌────────────┐
│  AI agent  │ ────────────► │           mcp-lens           │ ───────────► │ MCP server │
│  (client)  │               │                              │              │  (child)   │
│            │ ◄──────────── │  c2s pump ──► s2c pump       │ ◄─────────── │            │
└────────────┘    stdout     │      │            ▲          │    stdout    └────────────┘
                             │      ▼            │          │
                             │  ┌─────────┐  ┌──┴───────┐  │
                             │  │ frame   │  │ forward  │  │
                             │  │ parser  │  │ raw bytes│  │
                             │  └────┬────┘  └──────────┘  │
                             │       │ try_send (bounded)  │
                             │       ▼                     │
                             │  ┌─────────────┐            │
                             │  │ SQLite      │◄── stats   │
                             │  │ writer task │    queries │
                             │  └──────┬──────┘            │
                             │         │ broadcast       │
                             │         ▼                   │
                             │  ┌─────────────┐            │
                             │  │ TUI event   │            │
                             │  │ loop        │            │
                             │  └─────────────┘            │
                             └──────────────────────────────┘
                                       │
                                 replay engine (rmcp client) ──► upstream on demand
```

Design rules:

- **The protocol path never waits on the recorder.** Parse a copy, `try_send` to a bounded channel, and forward the original bytes. If the channel is full, count a dropped record (and surface it in the TUI) rather than stalling the agent.
- **One writer, batched transactions.** A single SQLite connection owned by a dedicated task/thread; drain the channel and insert in batches (`BEGIN … COMMIT`). The Mako guide reports 50–100× faster inserts when batching ([Mako, 2026-07-23](https://www.mako.ai/guides/sqlite/connect-from-rust)).
- **Read-only TUI.** The TUI reads from SQLite and a broadcast channel; it never writes to the protocol streams. All logs go to stderr.
- **Half-close semantics.** When the client closes stdin, shut down the child's stdin and wait; on timeout kill the child (Windows: `TerminateProcess`/Job Objects) ([stdio spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)).
- **stdout is sacred.** Any `println!` in mcp-lens corrupts the MCP stream. Enforce with code review, `clippy::print_stdout` (restriction lint), and an integration test that asserts mcp-lens stdout contains only valid JSON-RPC lines.

### Transparent relay vs. semantic proxy

| | Byte-faithful relay | rmcp `ServerHandler` proxy |
|---|---|---|
| Preserves unknown methods/extensions | Yes | No (only implemented methods) |
| Preserves exact JSON bytes/ordering | Yes | No (typed round-trip) |
| MRTR / legacy server→client requests | Pass through untouched | Must be modeled per method |
| Effort | Low for stdio; moderate for HTTP | Low for basic methods |
| Recording hooks | At the line/frame boundary (ideal) | Inside each handler (per-method) |
| Use in mcp-lens | **Capture path (v1)** | **Replay, typed queries, HTTP bridging** |

Recommendation: keep the capture path a relay; use `rmcp` for replay (spawn a client to the upstream and issue a recorded request) and for the future Streamable HTTP server/client if you want the SDK's session/stream handling. For HTTP transparency, a middleware over the HTTP layer (recording exact POST bodies and SSE events) is structurally the same idea as the stdio relay.

### Storage schema (SQLite)

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;   -- durability trade-off; see WAL notes
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;

CREATE TABLE sessions (
    id               INTEGER PRIMARY KEY,
    started_at_us    INTEGER NOT NULL,
    ended_at_us      INTEGER,
    transport        TEXT NOT NULL,          -- 'stdio' | 'streamable-http'
    protocol_version TEXT,                   -- from initialize result or _meta
    client_info      TEXT,                   -- JSON
    server_info      TEXT,                   -- JSON
    command          TEXT                    -- redacted argv
);

CREATE TABLE frames (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    seq              INTEGER NOT NULL,
    ts_us            INTEGER NOT NULL,
    direction        TEXT NOT NULL CHECK (direction IN ('c2s', 's2c')),
    kind             TEXT NOT NULL,          -- 'request' | 'notification' | 'response' | 'error' | 'invalid'
    method           TEXT,
    rpc_id           TEXT,                   -- JSON id encoded as text ('1', '"abc"')
    request_id       INTEGER REFERENCES frames(id),  -- paired request
    latency_us       INTEGER,
    result_type      TEXT,                   -- resultType when present
    is_error         INTEGER NOT NULL DEFAULT 0,
    error_code       INTEGER,
    payload_bytes    INTEGER NOT NULL,
    payload          TEXT NOT NULL,          -- raw JSON line (redacted if enabled)
    est_tokens       INTEGER
);

CREATE INDEX frames_session_ts ON frames(session_id, ts_us);
CREATE INDEX frames_method     ON frames(session_id, method);
CREATE INDEX frames_request    ON frames(request_id);
```

Pairing rule: a response pairs with the most recent unanswered request having the same `(direction reversed, rpc_id)`. IDs are scoped to the sender, so never pair across directions without reversing.

Stats query examples:

```sql
-- p50/p95 per method using SQLite's bundled window functions
WITH ordered AS (
    SELECT method, latency_us,
           ROW_NUMBER() OVER (PARTITION BY method ORDER BY latency_us) AS rn,
           COUNT(*)     OVER (PARTITION BY method)                     AS n
    FROM frames
    WHERE session_id = ?1 AND latency_us IS NOT NULL
)
SELECT method,
       MAX(CASE WHEN rn = CAST(n * 0.50 AS INTEGER) + 1 THEN latency_us END) AS p50_us,
       MAX(CASE WHEN rn = CAST(n * 0.95 AS INTEGER) + 1 THEN latency_us END) AS p95_us,
       MAX(n) AS samples
FROM ordered
GROUP BY method;
```

SQLite has supported window functions since 3.25 (2018) ([SQLite window functions](https://www.sqlite.org/windowfunctions.html)), and `rusqlite`'s `bundled` feature ships a current SQLite, so this is safe ([rusqlite](https://crates.io/crates/rusqlite)).

### SQLite choice: rusqlite vs sqlx

| Criterion | rusqlite 0.44.0 | sqlx 0.9.1 |
|---|---|---|
| Model | Synchronous, blocking | Async, pool-based |
| SQLite | First-class (bundled via `libsqlite3-sys`) | Bundled or system (`sqlite` / `sqlite-unbundled`) |
| Compile-time query checking | No | Yes (`query!`), but needs `DATABASE_URL` at build time or a prepared offline cache |
| Pooling | Via `r2d2_sqlite` / `deadpool-sqlite` | Built in |
| Async integration | `tokio-rusqlite` or a dedicated thread + channel | Native |
| MSRV (verified) | **1.89** | **1.94** |
| Weight / compile time | Lower | Higher |
| Best fit | Embedded, single-process, local tools | Backend services, Postgres/MySQL, async pools |

Sources: [Mako guide](https://www.mako.ai/guides/sqlite/connect-from-rust), [TeaQL](https://teaql.io/blog/why-teaql-supports-both-sqlx-and-rusqlite/), [SQLx SQLite docs](https://docs.rs/sqlx/latest/sqlx/sqlite/), [Hysen Labs](https://hysenlabs.com/projects/transact-rs-sqlx).

**Honest recommendation for mcp-lens: rusqlite.** SQLite is local and in-process; there is no network wait to overlap, and a single writer connection is the correct shape. The TUI needs low-latency reads, and `rusqlite` is simpler and lighter with a lower MSRV. Use `tokio-rusqlite` (or a dedicated writer thread) so blocking calls never run on tokio worker threads. Choose `sqlx` only if you later add a real async backend, want compile-time SQL checking badly, or already standardize on it. Its MSRV cost (1.94) is real.

### Project layout

Following the [Cargo package layout](https://doc.rust-lang.org/cargo/guide/project-layout.html) and [Cargo targets](https://doc.rust-lang.org/cargo/reference/cargo-targets.html) conventions:

```
mcp-lens/
├── Cargo.toml                 # [package] + [workspace] (single-package workspace is fine)
├── Cargo.lock                 # commit for a binary
├── rust-toolchain.toml         # optional: pin stable channel
├── README.md
├── LICENSE-MIT
├── LICENSE-APACHE
├── CHANGELOG.md
├── dist-workspace.toml        # cargo-dist config
├── .github/workflows/
│   ├── ci.yml
│   └── release.yml            # generated by `dist init`
├── docs/research/
├── src/
│   ├── main.rs                # thin: clap parse, init tracing, run
│   ├── lib.rs                 # public modules for integration tests
│   ├── cli.rs
│   ├── config.rs
│   ├── proxy/
│   │   ├── mod.rs
│   │   ├── framing.rs         # newline codec, size cap
│   │   ├── relay.rs           # c2s/s2c pumps, half-close
│   │   ├── record.rs          # metadata extraction, redaction, token estimate
│   │   └── http.rs            # later: Streamable HTTP
│   ├── store/
│   │   ├── mod.rs            # schema, migrations
│   │   ├── writer.rs         # single writer + batching
│   │   ├── queries.rs
│   │   └── stats.rs          # p50/p95, error rate
│   ├── tui/
│   │   ├── mod.rs
│   │   ├── app.rs            # state machine, key handling
│   │   ├── ui.rs             # draw
│   │   └── widgets/
│   ├── replay.rs
│   └── bin/
│       └── fake-mcp-server.rs # test fixture binary (test = false)
├── tests/
│   ├── cli.rs                 # assert_cmd end-to-end
│   ├── proxy_stdio.rs         # wraps the fake server
│   ├── snapshots/             # insta .snap files
│   └── common/mod.rs
├── benches/
│   ├── framing.rs
│   └── store.rs
└── examples/
    └── fake_mcp_server.rs
```

Guidance:

- **Single crate first.** A workspace is justified when you split the core library from the TUI or publish multiple crates (e.g., `mcp-lens-core` plus `mcp-lens`). Until then it adds overhead. The Cargo book's layout supports one package with a library, binary, tests, benches, and examples.
- **Keep `main.rs` thin.** Put logic in `lib.rs` and modules; integration tests can then use the public API (Cargo integration tests link the library) ([Cargo targets](https://doc.rust-lang.org/cargo/reference/cargo-targets.html)).
- **A second bin target for the fake MCP server** is the most reliable way to launch it from integration tests (`CARGO_BIN_EXE_*`), rather than hunting for an example binary.
- **`benches/` with `harness = false`** for criterion; **`examples/`** for runnable demos documented in the README.

---

## Testing strategy

### 1. Unit tests (in-module `#[cfg(test)]`)

- **Framing:** split on `\n` only; tolerate `\r\n` on read; reject/flag embedded newlines; handle partial reads, empty lines, EOF without trailing newline, oversized lines (cap), invalid UTF-8.
- **Classification:** request vs notification vs response vs error vs invalid; `resultType` present/absent; error code extraction.
- **Correlation:** pair responses to requests by ID and direction; out-of-order responses; duplicate IDs; missing responses; server→client requests (legacy) get their own ID space.
- **Stats:** percentile edge cases (empty set, one sample, even/odd counts), error rate, per-method grouping.
- **Redaction:** key-based (`password`, `token`, `secret`, `api_key`, `Authorization`) and value-based patterns; never redact the JSON-RPC envelope needed for correlation.
- **Token estimate:** deterministic heuristic; bounded time on huge payloads.
- **Migrations:** open an old schema fixture, migrate, assert the new schema and row preservation.

### 2. Property-based tests (`proptest`)

- For arbitrary JSON values: `encode(frame(v))` → `decode` yields `v` (round-trip).
- For arbitrary byte sequences: the line splitter never yields a frame containing an unescaped `\n`, and concatenating frames reconstructs the input minus delimiters.
- For arbitrary request/response interleavings: correlation never pairs across directions and never pairs an already-paired request.
- Fuzz the parser with `cargo-fuzz` later if desired (not in the current stack).

### 3. Integration with a fake MCP server

Build `src/bin/fake-mcp-server.rs` as a tiny stdio server that:

- reads newline JSON-RPC from stdin and writes to stdout,
- answers `initialize` (legacy) and `server/discover` (modern) with canned capabilities,
- implements `tools/list` (two tools), `tools/call` (success, tool error, slow call with `notifications/progress`),
- emits a `notifications/tools/list_changed`,
- can be told (env var) to write garbage to stdout or exit mid-request, so mcp-lens's error handling is testable.

Tests use `assert_cmd::Command::cargo_bin("mcp-lens")` to run mcp-lens with the fake server as the wrapped command, feed scripted JSON-RPC lines on stdin, and assert:

- stdout lines are byte-identical to the fake server's responses (transparency),
- exit code and stderr are sane,
- the SQLite DB (tempfile) contains the expected sessions/frames, latency ≥ 0, correct pairing and error flags.

For protocol-level tests that don't need a process, `rmcp`'s `WorkerTransport` / `tokio::io::duplex` lets you run a real `rmcp` server and client in-process ([transport docs](https://docs.rs/rmcp/latest/rmcp/transport/index.html)).

### 4. Snapshot tests of JSON-RPC transcripts

Use `insta`'s JSON macros ([`assert_json_snapshot!`](https://docs.rs/insta/latest/insta/macro.assert_json_snapshot.html), [`assert_compact_json_snapshot!`](https://docs.rs/insta/latest/insta/macro.assert_compact_json_snapshot.html)) on a normalized transcript struct rather than raw payloads:

```rust
#[derive(serde::Serialize)]
struct RecordedFrame {
    direction: &'static str,
    kind: &'static str,
    method: Option<String>,
    id: Option<String>,
    latency_us: Option<u64>, // set to None or a fixed value in snapshots
    error_code: Option<i64>,
    payload: serde_json::Value,
}

#[test]
fn tools_call_roundtrip() {
    let frames = run_scripted_session(include_str!("fixtures/tools_call.jsonl"));
    insta::assert_json_snapshot!(frames);
}
```

Redact volatile fields (timestamps, durations, generated session IDs, absolute paths) with `insta` redactions or by normalizing before serializing. Commit `.snap` files; never commit `.snap.new`. In CI, set `INSTA_UPDATE=no`: insta's default `auto` mode behaves as `no` in CI and as `new` locally ([insta docs](https://docs.rs/insta/latest/insta/)).

### 5. TUI testing

Layered approach, following the [Ratatui snapshot recipe](https://ratatui.rs/recipes/testing/snapshots/):

1. **State/model tests:** drive `App::handle_key` and `App::apply_event` directly; assert on the model, no terminal.
2. **Rendering tests:** `Terminal::new(TestBackend::new(80, 24))`, draw, then assert with `terminal.backend().assert_buffer_lines([...])` for exact layout (including styles) or `insta::assert_snapshot!(terminal.backend())` for large screens. `TestBackend` exercises the real double-buffer/diff path.
3. **Style-sensitive tests:** snapshot text does not capture color/modifier reliably; use `Buffer`/cell assertions for selection highlight and error colors. **UNVERIFIED:** the exact style coverage of `TestBackend` snapshots in ratatui 0.30.2; verify with a spike.
4. **PTY end-to-end tests (few, slow):** run the real binary under a pseudo-terminal with `termlens` 0.11.12 or `expectrl` 0.9.0, send keys, assert screen content and clean exit/alternate-screen restore. These catch raw-mode, panic-hook, and resize bugs that `TestBackend` cannot. Do **not** call `ratatui::init()`/`run()` inside unit tests; they put the real terminal in raw mode ([ratatui testing notes](https://www.irurueta.com/apps/cli/ratatui-testing-and-ecosystem.html)).
5. **Platform reality:** PTY tests are easiest on Unix; Windows console tests may need ConPTY support. Mark them `#[cfg(unix)]` initially and add a Windows smoke test via `assert_cmd`.

### 6. Benchmarks (`criterion`)

- `framing`: parse 1 MiB of JSON-RPC lines; split a 100 MiB stream.
- `store`: insert 10k frames in one transaction vs 10k autocommit inserts; p95 query over 1M rows.
- `tui`: render a 200-row timeline at 80×24 and 200×50.
- Optional `hyperfine` end-to-end: `mcp-lens --version` startup and a scripted 1k-message relay, comparing release builds.

---

## CI/release plan

### GitHub Actions CI

Tooling sources: [dtolnay/rust-toolchain](https://github.com/dtolnay/rust-toolchain), [Swatinem/rust-cache](https://github.com/Swatinem/rust-cache), [rust.code-maven CI guide](https://rust.code-maven.com/github-actions), [Microsoft RustTraining CI chapter](https://microsoft.github.io/RustTraining/engineering-book/ch11-putting-it-all-together-a-production-cic.html).

```yaml
name: ci
on:
  push: { branches: [main] }
  pull_request:

env:
  CARGO_TERM_COLOR: always

jobs:
  fmt:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
        with: { components: rustfmt }
      - run: cargo fmt --all -- --check

  clippy:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
        with: { components: clippy }
      - uses: Swatinem/rust-cache@v2
      - run: cargo clippy --all-targets --all-features -- -D warnings

  test:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - run: cargo test --all-features --locked

  msrv:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@1.89.0
      - uses: Swatinem/rust-cache@v2
      - uses: taiki-e/install-action@cargo-hack
      - run: cargo hack check --rust-version --workspace --all-targets

  deny:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: cargo install cargo-deny --locked
      - run: cargo deny check
```

Notes:

- `actions/checkout@v7` is what the current dtolnay/rust-toolchain README shows; runner and action majors move independently, so pin and update deliberately.
- Cache only what helps: `Swatinem/rust-cache@v2` caches the Cargo registry and `target/`; use separate keys per OS/target and `save-if` on main to avoid PR cache churn ([RustTraining](https://microsoft.github.io/RustTraining/engineering-book/ch11-putting-it-all-together-a-production-cic.html)).
- Add a `--no-default-features` clippy/test leg if features become meaningful; `cargo hack` can generate the matrix.
- Optional: coverage with `cargo-llvm-cov`, and `cargo nextest` for speed.

### Cross-compilation targets

Recommended release matrix ([cargo-dist target list](https://axodotdev.github.io/cargo-dist/book/reference/config.html)):

| Target | Runner strategy |
|---|---|
| `x86_64-unknown-linux-musl` | Native `ubuntu-24.04` (static Linux binary; best portability) |
| `aarch64-unknown-linux-musl` | Native `ubuntu-24.04-arm` runner (cargo-dist defaults to native arm runners since 0.32.0) |
| `x86_64-unknown-linux-gnu` | Native Ubuntu (optional; glibc floor matters) |
| `aarch64-unknown-linux-gnu` | Native arm runner |
| `x86_64-apple-darwin` | `macos-15-intel` |
| `aarch64-apple-darwin` | `macos-14`/`macos-latest` (Apple Silicon) |
| `x86_64-pc-windows-msvc` | `windows-2025` |
| `aarch64-pc-windows-msvc` | `windows-11-arm` (cargo-dist 0.34.0 supports it natively) |

Sources: [cargo-dist 0.34.0 release notes](https://github.com/axodotdev/cargo-dist/releases), [Irurueta native binaries guide](https://www.irurueta.com/apps/cli/native-binaries-and-cross-compilation.html).

For targets you cannot build natively, use [`cross`](https://github.com/cross-rs/cross) (Docker/Podman-based) or `cargo-zigbuild` (Zig as linker, supports Linux/macOS, not Windows). **Risk:** `rusqlite` with `bundled` compiles SQLite C code, so cross targets need a working C cross-compiler; native runners avoid this. **UNVERIFIED:** whether cargo-dist's musl cross build succeeds out of the box with bundled SQLite; test early.

### Release automation

1. `cargo release patch|minor|major --execute` (cargo-release 1.1.7) bumps versions, commits, tags (`vX.Y.Z`), optionally publishes to crates.io and pushes.
2. The tag triggers the dist-generated `release.yml`: plan → build matrix → archives/installers/checksums → GitHub Release ([cargo-dist docs](https://axodotdev.github.io/cargo-dist/book/introduction.html)).
3. crates.io publish needs `CARGO_REGISTRY_TOKEN` as a repository secret; consider `cargo publish --dry-run` in CI on PRs.
4. Add installers (`shell`, `powershell`, `homebrew` tap) once the binary is stable. Dist also supports npm packages and MSI installers.

### MSRV policy

- Declare `rust-version = "1.89"` in `[package]` (or `[workspace.package]` with `rust-version.workspace = true`).
- Rationale: the highest current runtime-dependency MSRV is rusqlite 0.44 at 1.89 (rmcp and ratatui are 1.88, tokio/clap 1.85). Current stable is 1.100.1, so 1.89 is a conservative floor with a wide grace window ([Cargo rust-version docs](https://doc.rust-lang.org/cargo/reference/rust-version.html), [Rust releases](https://doc.rust-lang.org/stable/releases.html)).
- Policy statement for the README: *"MSRV is 1.89. It may be raised in a minor release when a dependency or a needed language feature requires it; the change is documented in CHANGELOG.md. CI always tests the declared MSRV."* Cargo's docs explicitly treat changing `rust-version` as a minor incompatibility ([Cargo rust-version](https://doc.rust-lang.org/cargo/reference/rust-version.html)).
- Enforce with `cargo hack check --rust-version` or `cargo msrv verify` in CI ([cargo-hack](https://github.com/taiki-e/cargo-hack), [cargo-msrv book](https://gribnau.dev/cargo-msrv/)).
- Applications commonly track N-2 (about three months); 1.89 vs 1.100 is wider than N-2 but matches the dependency floor. Don't raise it just because stable is newer.

### License choice

Recommendation: **`MIT OR Apache-2.0`** (dual).

| Option | Pros | Cons |
|---|---|---|
| **MIT OR Apache-2.0** (recommended) | Rust ecosystem norm; maximum consumer compatibility; Apache-2.0 adds an explicit patent grant; MIT keeps GPLv2 compatibility | Two license files and a short README section |
| MIT only | Simplest; permissive; common among CLI tools | No explicit patent grant |
| Apache-2.0 only | Patent grant and trademark/notice discipline | Not GPLv2-compatible; more obligations (NOTICE, changes) |

Sources: [Rust API Guidelines C-PERMISSIVE](https://rust-lang.github.io/api-guidelines/necessities.html) recommends dual MIT/Apache-2.0 for maximum ecosystem compatibility; [The Cargo Book / Rust Book](https://doc.rust-lang.org/book/ch14-02-publishing-to-crates-io.html) notes the community commonly uses `MIT OR Apache-2.0`; the [Cargo manifest docs](https://doc.rust-lang.org/cargo/reference/manifest.html#the-license-and-license-file-fields) describe SPDX expressions.

What comparable tools use (verified from their repositories on 2026-12-14):

| Tool | Language | License |
|---|---|---|
| [mcpobservatory](https://github.com/vnmoorthy/mcpobservatory) | Rust | Apache-2.0 |
| [mcpscope](https://github.com/ProstoAndriuha/mcpscope) | Rust | MIT |
| [mcplens](https://github.com/0x-70da/mcplens) | Go | MIT |
| [mcp-proxy (joshrotenberg)](https://github.com/joshrotenberg/mcp-proxy) | Rust | Apache-2.0 |
| [mcp-proxy (stephenlacy/rmcp-proxy)](https://github.com/stephenlacy/mcp-proxy) | Rust | MIT |
| [mcp-proxy (sparfenyuk)](https://github.com/sparfenyuk/mcp-proxy) | Python | MIT |
| [rmcp](https://crates.io/crates/rmcp) itself | Rust | Apache-2.0 |

If mcp-lens stays a standalone CLI, MIT alone is perfectly defensible; dual is better if you later publish reusable library crates.

---

## Performance facts we can cite

Measured comparisons (cite with context; don't overgeneralize):

| Metric | Rust | Python | Node.js | Source |
|---|---|---|---|---|
| Hello-world startup, median of 50 runs | **0.60 ms** | 12.5 ms (CPython 3.15) | 35.5 ms (Node 26) | [CanuteTheGreat, 2026-12-10](https://blog.canutethegreat.com/index.php/2026/12/10/language-showdown-part-2-startup-build-size/) |
| Peak memory, hello world | **1.4 MB** | 8.6 MB | 28.7 MB | same |
| Hello-world binary, stripped | **330 KiB** (434 KiB unstripped) | n/a (23-byte script; runtime 108 MB on disk) | n/a (30-byte script; runtime 66 MB on disk) | same |
| JSON program binary, stripped | **406 KiB** | n/a | n/a | same |
| CLI invocation, 1,000-run loop | **0.010 s** total per run (author's measurement) | n/a | 0.204 s total per run | [mikenikles, 2025-01-07](https://mikenikles.com/blog/migrating-a-nodejs-cli-to-rust) |
| Packaged CLI binary | **987 KB** | n/a | 46 MB (`pkg` single executable) | same |

The same author concludes Rust is "roughly 40x faster" for the Node CLI case; the raw totals are 0.204 s vs 0.010 s, so quote the raw numbers or the author's conclusion rather than recomputing a ratio. A separate benchmark set also reports C at 596 µs, Go at 1.3 ms, and Python at 25.8 ms for startup, but on different hardware and methodology, so don't mix it with the table above ([language-bench](https://stijnris.github.io/language-bench/problems/startup/)).

**What this means for mcp-lens:**

- The proxy is launched as a child process by the MCP client for each session. Sub-millisecond startup and a few MB of RSS are pleasant, but once the session is running, JSON parsing, SQLite writes, and TUI rendering dominate.
- Single-binary distribution with no Node/Python runtime is the bigger practical win for users (`cargo install`, Homebrew, curl installer).
- **UNVERIFIED:** mcp-lens's own binary size and startup. With `rmcp` + `ratatui` + bundled SQLite expect a multi-MB binary (measure it). A release profile with `lto`, `codegen-units = 1`, and `strip` reduces size at the cost of build time ([Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)).
- SQLite durability matters more than raw CPU: WAL mode is "significantly faster in most scenarios" and lets readers run concurrently with the single writer; `synchronous = NORMAL` skips an fsync per commit at the cost of durability on power loss ([SQLite WAL docs](https://www.sqlite.org/wal.html)). Batch inserts and a single writer are the main levers.

---

## Risks and unknowns

1. **MCP spec churn.** The 2026-07-28 revision made MCP stateless and removed the `initialize` handshake and HTTP sessions; 2025-11-25 and earlier still use them. A proxy must support both eras and not assume one ([changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog), [2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)). *Mitigation:* version-agnostic relay; fixture servers for both; store the observed protocol version.
2. **Transparency loss if the proxy speaks typed MCP.** `ServerHandler` forwarding only covers implemented methods ([mcp-rtk](https://docs.rs/mcp-rtk/latest/src/mcp_rtk/proxy.rs.html), [rmcp-proxy](https://docs.rs/crate/rmcp-proxy/latest)). *Mitigation:* raw-frame relay for capture; use rmcp only for replay/HTTP.
3. **stdout corruption.** Any accidental print breaks the MCP stream ([stdio spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)). *Mitigation:* tracing to stderr only; `clippy::print_stdout`; integration test that validates every stdout line as JSON-RPC.
4. **Windows stdio.** Binary/text mode, CRLF, console vs pipe handles, and non-cancellable stdin reads are real hazards; rmcp itself notes tokio stdin cannot be cancelled and shutdown may wait for input/EOF ([rmcp README](https://github.com/modelcontextprotocol/rust-sdk), [tokio stdin docs](https://docs.rs/tokio/latest/tokio/io/fn.stdin.html)). *Mitigation:* test on `windows-latest`; use tokio process pipes; ensure binary mode; define a shutdown timeout and kill the child.
5. **Large payloads / memory blowups.** `read_until` is unbounded, and a multi-GB tool result can OOM the proxy. *Mitigation:* a capped line reader; store a truncated payload with an explicit marker and byte count; stream-to-disk option for huge frames. **UNVERIFIED:** the exact cap that keeps typical MCP traffic (file contents, screenshots) intact.
6. **Secrets on disk.** MCP payloads routinely contain tokens, file contents, and prompts. *Mitigation:* redact by key and pattern before insert; `0600` file permissions on Unix; `--no-payloads` metadata-only mode; document retention. Comparable tools market exactly this (mcp-spy's `--redact-pii`, mcpobservatory's key-name redaction) ([mcpspy.dev](https://mcpspy.dev/), [mcpobservatory](https://github.com/vnmoorthy/mcpobservatory)).
7. **SQLite correctness/durability.** WAL has one writer at a time and needs `busy_timeout`; `synchronous = NORMAL` can lose recent commits on power loss ([SQLite WAL](https://www.sqlite.org/wal.html)). Critically, SQLite versions 3.7.0–3.51.2 contain a rare WAL-reset corruption bug fixed in **3.51.3** (2026-03-13) ([SQLite WAL docs §11](https://www.sqlite.org/wal.html)). *Mitigation:* ensure the bundled SQLite is ≥ 3.51.3 (check `libsqlite3-sys`/`PRAGMA compile_options` or `sqlite_version()` in a test), keep a single writer, and checkpoint deliberately.
8. **Cross-compiling bundled SQLite.** `rusqlite`'s `bundled` feature compiles C, so musl/arm cross builds need a C cross toolchain ([rusqlite](https://crates.io/crates/rusqlite), [cross](https://github.com/cross-rs/cross)). *Mitigation:* native runners via cargo-dist; if a target fails, use `cross` with a proper image or fall back to `sqlite-unbundled` for that target. **UNVERIFIED:** cargo-dist + bundled SQLite on musl.
9. **TUI terminal corruption on panic.** Raw mode + alternate screen left active hides the panic. *Mitigation:* install a panic hook that calls `ratatui::restore()` before the default hook; also restore on normal exit and on `Ctrl-C`; add a PTY test that forces a panic. **UNVERIFIED:** exact restore API in ratatui 0.30.2.
10. **Replay side effects.** Replaying a `tools/call` can send emails, write files, or spend money. *Mitigation:* replay is opt-in per frame, shows the method/arguments, defaults to a dry run, and supports diffing the new response against the recorded one.
11. **Token estimates are approximations.** Different models tokenize differently. *Mitigation:* label as estimates, store the estimator name/version, never present as exact billing ([tiktoken-rs](https://crates.io/crates/tiktoken-rs)).
12. **rmcp 3.x instability.** 3.0 was a breaking wire-visible release and 3.14.0 is a same-day patch stream; APIs move ([migration guide](https://github.com/modelcontextprotocol/rust-sdk/discussions/969)). *Mitigation:* pin the minor, keep rmcp behind a small adapter module, and test upgrades.
13. **HTTP transport complexity.** Streamable HTTP has JSON-or-SSE responses, per-request streams, header/body mirroring, and a legacy session mode for older peers ([Streamable HTTP spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http)). *Mitigation:* defer to v2; design the recorder around a transport-agnostic `Frame` type now.
14. **MSRV drift.** Dependencies raise their MSRVs (rusqlite 1.89, sqlx 1.94). *Mitigation:* the MSRV CI job is authoritative; bump deliberately as a minor release.
15. **TUI testing tooling is young.** `termlens` has about 19k downloads and is a small crate; `ratatui-testlib` is 0.1.0. **UNVERIFIED:** their Windows support and stability. *Mitigation:* rely mostly on `TestBackend` + `insta`, keep PTY tests few and platform-gated.
16. **`rmcp` recording at the transport layer.** `Transport::send` requires a `Send + 'static` future, so a naive `&mut self` wrapper won't compile ([Transport docs](https://docs.rs/rmcp/latest/rmcp/transport/trait.Transport.html)). **UNVERIFIED:** whether `TxJsonRpcMessage`/`RxJsonRpcMessage` implement `Serialize` for clone-free recording. *Mitigation:* record at the byte layer, where both are irrelevant.

---

## Bottom line

Build mcp-lens as a single Rust package: a byte-faithful stdio relay for capture, a single-writer SQLite store in WAL mode, a ratatui TUI reading from the store, and `rmcp` 3.14 for replay and the future Streamable HTTP phase. Pin `rmcp` and the toolchain, set MSRV 1.89, license it MIT OR Apache-2.0, and let `cargo-dist` own cross-platform release artifacts. The protocol is the moving part, not the Rust stack.
