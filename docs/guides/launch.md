# Launch checklist (P6-3 kit — execution pending accounts)

State at writing (2026-12-14): code, docs, and release workflow ready.
Blocked on: GitHub org/repo creation, crates.io account/token, domain.

## Before anything public

- [ ] Create GitHub org `mcpflight`, repo `mcpflight` (public), push `main`
- [ ] Register/point domain `mcpflight.dev` (or .com) at the repo/pages
- [ ] Rename local folder `mcp-lens` → `mcpflight` (codename cleanup, D-013)
- [ ] Confirm CI green on GitHub (fmt/clippy/tests×3 OS/cargo-deny)
- [ ] Record demo GIF: wrap filesystem server in Claude Code → `stats` showing context tax → error highlight in TUI (<5 MB, in README)

## v0.1.0 release

- [ ] Bump version, finalize `CHANGELOG.md` [Unreleased] → [0.1.0]
- [ ] Tag `v0.1.0` → `.github/workflows/release.yml` builds Linux/Windows/macOS binaries + GitHub Release
- [ ] Publish crate: `cargo publish` (needs crates.io token) — binary crates publish after GitHub release works
- [ ] Verify `cargo install mcpflight` in a clean dir/VM

## Announcement (in order)

- [ ] Hacker News: "Show HN: mcpflight – Wireshark for MCP traffic (context tax included)" + demo GIF, session transcript
- [ ] Reddit r/mcp: lead with the context-tax number from a real config (13 servers → tokens before first prompt)
- [ ] Awesome list PR: punkpeye/awesome-mcp-servers (99k★) under Tools/Devtools category
- [ ] Post the debugging story (invisible wire traffic) as a dev.to/blog post with a redacted JSONL transcript
- [ ] MCP Discord #showcase (if welcoming), X thread with the demo GIF

## Week 1 after launch

- [ ] Reply to every issue within 24h; label `good first issue` (frame-parser tests, Windows CI gremlins, docs typos)
- [ ] Watch for the first "works with X client" reports; add client configs to getting-started
- [ ] Collect the first OTel-backend integration request (P4 signal)
- [ ] Ship v0.1.1 with the top 3 issue fixes; blog the changelog

## Explicitly not doing at launch

- No paid tier, no telemetry, no hosted anything.
- No claims about detection precision (see detector-eval.md) — rules are tripwires.
- No "enterprise-ready" language until a threat-model review happens.
