# Threat model

> Scope: mcpflight v0/v1 as designed in `docs/design/ARCHITECTURE.md`.
> Companion: `SECURITY.md` (reporting). Assets at risk are the *recorded
> payloads* — prompts, tool results, file contents, tokens — because a
> capture tool concentrates exactly the data an attacker wants.

## 1. Assets & trust boundaries

| Asset | Where it lives | Sensitivity |
|---|---|---|
| Captured frames (prompts, tool I/O) | `~/.mcpflight/sessions/*.db` | **High** — may contain code, PII, tokens |
| Tool manifests | same DB, `manifests` table | Medium — model-facing text |
| Redaction config / policies | CLI flags, env | Low |

Trust boundaries: (a) the MCP client↔mcpflight↔server pipe — mcpflight is
*inside* it by design; (b) the local filesystem (session stores); (c) the two
opt-in loopback network surfaces: OTLP export push and the HTTP capture
reverse proxy (`wrap --url`).

## 2. Threats and mitigations

| # | Threat | Mitigation | Residual risk |
|---|---|---|---|
| T1 | Secret in tool payload written to disk unredacted | `redacted` default: credential-key denylist + token-shape scrubbing (bearer, `sk-`, JWT, PEM, GitHub/AWS shapes) before insert; `--capture-content off` is explicit opt-in | Novel token shapes can slip through — redaction is a strong default, not a guarantee (documented in README) |
| T2 | Captured store exfiltrated/read by another local user/process | Per-user home dir files; no daemon; user can inspect/purge (`export`, file deletion) | Same-user processes can read the DB — inherent to a local capture tool |
| T3 | Log/probe output leaks into protocol stream (stdout corruption or disclosure to the model) | stdout reserved for frames in `wrap`; all diagnostics to stderr; integration test asserts byte-identical forwarding vs a direct run | A future `println!` regression — mitigated by review + e2e test |
| T4 | Malicious/compromised MCP server lies in tool annotations to get auto-approved or live-replayed | Annotations treated as untrusted hints; live `verify` is opt-in and skips non-read-only tools by default (D-015) | User override `--allow-mutating` re-runs real calls — documented, flagged |
| T5 | Replay of a recording executes side effects (send/delete/charge) | Mock replay is the default and *never contacts upstream*; live re-fire is a separate gated command | Recording itself may contain sensitive args — same handling as T1 |
| T6 | OTLP export pushes span attributes (incl. session id) to a collector | Opt-in only; loopback HTTP endpoint default; stdout/stderr disclose before/after; span attributes exclude payloads by default | User pointing at a remote collector exfiltrates metadata — their choice, documented |
| T7 | Resource exhaustion via huge frames / chatty server | Bounded recorder channel (drop+count, never stall); batched DB writes; frame payload recorded but forwarding unaffected | Dropped records under extreme load (counted and surfaced, never silent) |
| T8 | Supply chain (crates, install scripts) | cargo-deny in CI (licenses/advisories/bans); lockfile committed; release binaries from tagged CI | First-party code is the attack surface until audited |
| T9 | Local HTTP capture listener: DNS-rebinding / Host-header attacks | Loopback-only bind (resolved once, then bound - no TOCTOU); Host must be a loopback name with the listener port, foreign Origin headers are refused; hop-by-hop headers filtered; concurrent connections capped; the listener is a local capture tool with no auth | Same-machine processes can reach the listener while capturing - run it only for the capture you need (the MCP Inspector RCE, CVE-2025-49596, and the MCP SDK rebinding advisories - CVE-2026-42559 - are the cautionary tales) |
| T10 | `query` SQL escapes the store: `ATTACH`/`VACUUM INTO` write files, `PRAGMA query_only = 0` re-enables writes | Read-only open + `query_only` + deny-by-default authorizer (only SELECT/read/function/recursive allowed) | A future SQLite action code not in the allowlist is denied by default; reads of other attached schemas are impossible because ATTACH is denied |

## 3. Non-goals

mcpflight is an observability tool, not an enforcement point: it does not
block tool calls, sandbox servers, or authenticate users. Rule findings are
tripwires for human review (see `detector-eval.md`), not security verdicts.

## 4. Reporting

See `SECURITY.md`. Highest-value reports: a secret shape that survives
redaction, any non-protocol byte reaching stdout in `wrap`, and any path
where recorded data leaves the machine without an explicit user action.
