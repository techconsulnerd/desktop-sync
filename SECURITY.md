# Security Policy

## Supported versions

Security fixes are provided for the latest release line.

| Version | Supported |
| ------- | --------- |
| 1.x     | ✅        |
| < 1.0   | ❌        |

## Reporting a vulnerability

**Please do not open a public issue for security problems.**

Report vulnerabilities privately through GitHub's **Security → Report a
vulnerability** (private security advisory) on this repository. If that is not
available to you, contact the maintainer privately via their GitHub profile
([@techconsulnerd](https://github.com/techconsulnerd)) to arrange a private
channel.

Please include:

- A description of the issue and its impact.
- Steps to reproduce, or a proof of concept.
- Affected version, platform, and rclone engine source (built-in, system, or
  custom binary).
- Any relevant logs with **secrets removed**.

### What to expect

- Acknowledgement of your report as soon as possible, usually within a few
  days.
- An assessment and, where warranted, a fix and a coordinated disclosure
  timeline agreed with you.
- Credit in the release notes if you would like it.

## Scope

In scope:

- This application's frontend and Rust backend.
- Handling of rclone credentials, OAuth tokens, remote configuration, and job
  data.
- The local rclone RC interface and sidecar process management.
- Update/download verification of rclone binaries.

Out of scope:

- Vulnerabilities in rclone itself or third-party storage providers. Report
  those upstream to the [rclone project](https://github.com/rclone/rclone).
- Issues that require an attacker to already have full control of the user's
  machine or account.
- Social engineering, or physical access attacks.

## Security design notes

- rclone's RC server is bound to `127.0.0.1` with random credentials generated
  per run.
- `rclone.conf` is never edited directly; all remote changes go through
  rclone's RC API.
- OAuth tokens and passwords are never logged.
- Downloaded rclone binaries are verified against the official
  `SHA256SUMS` before use.
- Users handling sensitive remotes should protect `rclone.conf` (for example
  with `RCLONE_CONFIG_PASS`) and keep their OS account secure.

## Safe harbor

We will not pursue legal action against researchers who act in good faith,
follow this policy, and avoid privacy violations, data destruction, or
disruption of other users while testing.
