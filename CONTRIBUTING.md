# Contributing to mcpflight

Thanks for stopping by. This project is maintained in the open with a strict paper trail,
so the trail matters as much as the code. The short version:

1. Read `docs/engineering/CODING_TRAIL.md` (rules) and skim `DECISIONS.md` (settled decisions).
2. Pick a task from `docs/plans/PLAN.md`; status lives in `docs/FIX_STATUS.yaml`.
3. Implement exactly that task, with tests and docs in the same change.
4. Prove it: paste real command output in your PR (template enforces this).
5. One logical change per commit, Conventional Commits (`type(scope): summary`).

Full protocol: `docs/engineering/CODING_TRAIL.md`.

## Setup

- Rust stable (MSRV 1.89; edition 2024). Install via [rustup](https://rustup.rs):
  `rustup toolchain install stable`
- No other services needed. Everything is local-first; there is no server to run.

## Everyday commands

```sh
cargo build
cargo test --features dev-fixture # unit + integration tests
cargo fmt --check               # formatting (run `cargo fmt` to fix)
cargo clippy --all-targets --features dev-fixture -- -D warnings
cargo run --bin fake-server --features dev-fixture     # tiny MCP server fixture for manual checks
cargo run -- --help             # CLI surface
```

CI runs fmt, clippy `-D warnings`, tests on Linux/macOS/Windows, and cargo-deny
(license/advisory/ban checks). PRs must be green.

## Ground rules

- **stdout is sacred in `wrap` mode.** Only JSON-RPC frames may reach stdout; all logs go
  to stderr. A stray `println!` corrupts the protocol stream.
- **Never block the agent.** Recording is best-effort on a side channel; dropped records
  are counted and surfaced, never silently stalled on.
- **Redacted by default.** Captured payloads may contain secrets; redaction runs before
  anything touches disk, and session stores are user-owned local files.
- **Evidence over claims.** "Done" means code + tests + pasted output. See CODING_TRAIL.
- **Docs travel with code.** A decision without a `DECISIONS.md` entry did not happen.

## Reporting bugs

Open an issue with: the MCP client and server involved, the exact command/config used,
what you expected vs. what happened, and (redacted!) `mcpflight export` output if you have
it. Never attach unredacted captures that may contain tokens or file contents.

## Security issues

See `SECURITY.md`. Do not open a public issue for vulnerabilities.
