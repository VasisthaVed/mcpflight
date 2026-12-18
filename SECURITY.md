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

- **Local-first only.** Network surfaces are loopback-only and opt-in (the HTTP capture proxy,
  the OTLP push), no telemetry, nothing leaves the machine unless the user explicitly exports it.
- **Redacted by default.** Credential-shaped keys/values are masked before anything is
  written to disk; session stores and the manifest key are owner-only files (0700/0600 on
  Unix) that can be inspected, exported, or purged.
- **stdout discipline.** In `wrap` mode only protocol frames reach stdout; a logging bug
  cannot silently corrupt or leak into the agent's stream.
- **Loopback HTTP capture.** The proxy binds only loopback addresses, validates the Host
  header (a DNS-rebinding page cannot forge it), rejects foreign Origin headers, and caps
  concurrent connections - following the lesson of the MCP Inspector RCE (CVE-2025-49596)
  and the DNS-rebinding advisories in the MCP SDKs (CVE-2026-42559 and siblings).
- **`query` is read-only by construction.** Read-only open + `query_only` + a
  deny-by-default authorizer, so `ATTACH`, `VACUUM INTO` and pragma flips are refused.

If you find a way for captured secrets to reach disk unredacted, stdout to gain non-protocol
output, or any network exposure — that is exactly what we want reported here.
