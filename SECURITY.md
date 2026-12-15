# Security Policy

## Supported versions

mcpflight is pre-1.0. Only the latest `main` build is security-supported; fixes land there
first and are called out in `CHANGELOG.md`.

## Reporting a vulnerability

Please report privately — do **not** open a public issue:

- Preferred: GitHub Private Vulnerability Reporting on this repository
  ("Security" tab → "Report a vulnerability"), once the public repo exists.
- Until then: contact the maintainer through their GitHub profile.

Include: affected version/commit, a minimal reproduction, and the impact you observed.
You will get an acknowledgement within a few days; fixes are credited in the changelog
unless you prefer to stay anonymous.

## Security posture (by design)

mcpflight sees MCP traffic locally, which can include prompts, file contents, and tokens.
The design treats captured data as toxic by default:

- **Local-first only.** No network listener in v0, no telemetry, nothing leaves the machine
  unless the user explicitly exports it.
- **Redacted by default.** Credential-shaped keys/values are masked before anything is
  written to disk; session stores are plain user-owned files that can be inspected,
  exported, or purged.
- **stdout discipline.** In `wrap` mode only protocol frames reach stdout; a logging bug
  cannot silently corrupt or leak into the agent's stream.
- **Loopback (future HTTP phases).** Any future network surface binds loopback and checks
  Host/Origin headers, following the lesson of the MCP Inspector RCE (CVE-2025-49596).

If you find a way for captured secrets to reach disk unredacted, stdout to gain non-protocol
output, or any network exposure — that is exactly what we want reported here.
