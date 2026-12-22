<div align="center">

# Desktop Sync

**A desktop UI for rclone.** Configure remotes, build sync jobs, run them on demand or on a schedule, and watch every transfer live.

[![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8?logo=tauri&logoColor=white)](https://tauri.app)
[![Svelte](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)](https://svelte.dev)
[![Rust](https://img.shields.io/badge/Rust-2021-000000?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Tailwind CSS](https://img.shields.io/badge/Tailwind%20CSS-4-06B6D4?logo=tailwindcss&logoColor=white)](https://tailwindcss.com)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows-4B5563)

</div>

---

Desktop Sync is a cross-platform desktop app built on **Tauri 2 + Svelte 5 + Tailwind v4**. It wraps the real rclone engine in a native UI: remotes stay in your normal `rclone.conf`, transfers run through rclone, and every run is recorded with per-file errors you can inspect.

## Features

### Remotes
- Guided wizard for **Local**, **Google Drive**, **Dropbox**, **S3**, **SFTP**, **WebDAV**, and **custom rclone types**.
- OAuth sign-in that opens the consent URL for you and captures the token in the background.
- Test a remote's connection or remove it in one click.

### Sync jobs
- Create, edit, enable/disable, and delete jobs.
- **Sync**, **copy**, or **move** between any rclone source and destination.
- Folder browser for source and destination paths.
- Schedule **manually**, **every N minutes**, or **daily at a chosen time**.
- Per-job options: dry run, allow deletes, bandwidth limit, and exclude patterns.

### Live runs
- Real-time progress: bytes transferred, speed, ETA, current file, file count, and errors.
- Cancel a running job at any time.
- Run history with per-run stats and the full list of captured errors.
- Activity page across all jobs with status filters.
- Desktop notifications on success and failure (individually configurable).

### Engine and app
- Choose which rclone powers the app: **built-in**, **installed on this device**, or a **custom binary**.
- Check for updates, update the built-in rclone (SHA-256 verified), roll back, reset, or restart.
- Tray-resident: closing the window keeps schedules running; pause schedules from the tray.
- Dashboard with app/sidecar/rclone status and upcoming runs.
- Settings for bandwidth default, log level, autostart, close-to-tray, notifications, and missed-run catch-up.

### Under the hood
- rclone runs as a local sidecar (`rclone rcd`) bound to `127.0.0.1` with random credentials per run.
- `rclone.conf` is never edited directly; changes go through rclone's RC API.
- Tokens and passwords are never logged.
- Linux AppImage/deb and Windows NSIS installer built from one Docker pipeline.

## Getting started

### ⚠️ Windows SmartScreen Warning (first run)
On Windows, the first time you run the **Desktop Sync NSIS installer** (`Desktop Sync_1.0.1_x64-setup.exe`), Windows SmartScreen may warn that the publisher is untrusted or that the app was downloaded from the internet. This is expected for unsigned installers.

**To install anyway:**
1. Click **More info** → **Run anyway**
2. Or right-click the file → **Properties** → **Unblock** → **OK** → run the installer

This warning occurs because the NSIS installer is not code-signed with a trusted certificate. For production distribution, you would need to code-sign the installer with a code signing certificate. Until then, users must manually confirm the install.

If you installed via **winget**, the manifest automatically handles the download and installation, but the same SmartScreen warning may appear for the NSIS installer it runs.

### Requirements

- **Docker with Buildx.** No local Node, Rust, or Tauri toolchain is needed (or allowed, see [CONTRIBUTING.md](CONTRIBUTING.md)).
- Docker Compose is not used.
- The helper scripts are Bash scripts; on Windows run them from Git Bash or WSL.
- The build targets `linux/amd64`. On an arm64 host, create an emulating builder first:

  ```bash
  docker buildx create --use --name rclone-builder --driver docker-container --platform linux/amd64
  ```

### Commands

| Task | Command |
| --- | --- |
| UI dev preview in browser (mocked invoke) | `bash scripts/dev-ui.sh` → open http://localhost:8088 |
| Build all release artifacts (Linux AppImage/deb + Windows NSIS setup.exe) | `bash scripts/build.sh release` |
| Bump the app version (`Cargo.toml`, `package.json`, lockfiles) | `bash scripts/set-version.sh x.y.z` |
| Lint + typecheck + tests | `bash scripts/build.sh check` |
| One-off shell (npm/shadcn CLI, cargo, etc.) | `bash scripts/tool.sh` |
| Build the dev image only | `bash scripts/build.sh dev` |
| Reset BuildKit caches (slow, full re-download/recompile) | `docker buildx prune` |
| Inspect BuildKit cache usage | `docker buildx du` |

Build artifacts are exported directly into `./release/`.

<details>
<summary><b>Build notes</b></summary>

- `scripts/build.sh release` clears `./release/`, then runs `docker buildx bake release`. That target builds Linux and Windows artifacts sequentially and exports a flat `./release/`.
- Installer names and package metadata use the `src-tauri/Cargo.toml` version (`tauri.conf.json` has no `version`, so Tauri falls back to it). `scripts/check-version.sh` fails the check and release builds when `Cargo.toml`, `package.json`, and the newest `CHANGELOG.md` release disagree.
- Source is baked into images. There is no bind mount and no live file sync, so rerun `scripts/dev-ui.sh` after editing UI files. Build and check targets always use the current source.
- The first build runs `npm install` and downloads Cargo dependencies. BuildKit cache mounts persist npm, Cargo, cargo-xwin, and `src-tauri/target` data, so later builds are incremental.
- Lockfiles are not committed and are excluded from the build context; npm and Cargo resolve dependencies during image builds.
- Dockerfile changes are picked up automatically by Bake; there is no separate image build step.
- The Docker host must have several GB free: check `df -h /var/lib/docker` if builds fail with `No space left on device`.
- Release artifacts are generated by scripts; do not hand-edit them.

</details>

## Architecture

- **Frontend**: Svelte 5 SPA (Vite, no SvelteKit), Tailwind v4, shadcn-svelte components. It talks to the backend through typed Tauri IPC commands. In non-Tauri environments (the `dev` image in a browser), `src/lib/tauri.ts` falls back to mocks for UI iteration.
- **Backend** (Rust): spawns an **rclone sidecar** as `rclone rcd`, bound to `127.0.0.1` with random credentials at app start. Rclone source can be **Built-in** (app-shipped, or a verified app-data updated copy), **Installed on this device** (`rclone` on `PATH`), or **Custom binary**. OAuth `authorize` uses the same selected binary. All remote/job operations go through rclone's local RC REST API (`config/*`, `operations/list`, `sync/sync`, `job/*`, `core/stats`). `rclone.conf` is never edited directly; OAuth remotes run `rclone authorize <provider> --auth-no-open-browser`, the app captures the token from stdout, and opens the consent URL itself with an AppImage-safe environment (the UI also shows the link as a fallback).
- **Jobs**: stored as JSON in the app data dir (tauri-plugin-store), dispatched by an in-process tokio scheduler; progress is streamed to the UI as Tauri events (`job:update`, `job:finished`). Jobs only run while the app is running (tray-resident).
- **Tray**: closing the window hides it to tray; the tray menu has Show, Pause schedules, and Quit.
- **Build**: one `docker/Dockerfile` with `check`, `release`, and `dev` stages, driven by `docker-bake.hcl`. The `release` target builds Linux natively in the container and cross-compiles Windows with cargo-xwin + NSIS, then exports via BuildKit's local exporter. macOS is not buildable in a Linux container: use a Mac or GitHub Actions with `tauri-apps/tauri-action` later.
- **NSIS cross-compile**: the base image is Debian trixie, whose `nsis` package (3.11) ships the complete header set Tauri's installer template needs, including `Include/Win/RestartManager.nsh`, which older distros (bookworm's nsis 3.08) omit. The Dockerfile verifies those files exist at build time.
- **Sidecar fetch**: `scripts/fetch-rclone.sh` runs in a cached `sidecars` build stage and downloads the official rclone binaries into `src-tauri/binaries/`.
- **First-run sidecar fallback**: if no packaged sidecar or app-data shadow exists, `sidecar.rs::spawn_with_source` calls `download_latest_rclone_to_shadow`, downloading the official latest-stable release zip into `<app-data>/rclone-updates/` (connect timeout 15 s, total timeout 10 min; SHA-256 **required** and verified against `SHA256SUMS`). App data is writable on per-user, read-only, and system-wide installs. Packaged apps normally ship rclone and never use this fallback. (The legacy `download_rclone_binary` exe-dir helper remains for the plain `Supervisor::new` launcher.)
- **Vite dev**: the `dev` image runs Vite on `0.0.0.0:1420`, published as host port `8088`. Source is baked into the image; rerun the dev script after edits.

### rclone engine source and updates

Open **Settings → rclone engine**, choose a source, and **Save Settings**. Saving a source/path change stops and restarts only the app-owned `rcd` process; remotes, jobs, schedules, `rclone.conf`, and the app installation are untouched. Cancel active runs first (or explicitly confirm a forced restart); source changes during active runs require confirmation.

<details>
<summary><b>Engine details</b></summary>

- **Built-in resolution order**: `<app-data>/rclone-updates/rclone[.exe]` (user-updated shadow) → app-shipped `rclone` / `rclone.exe` → triple-suffixed development sidecar. Read-only app directories are fine when the shadow directory is writable.
- **Check for rclone updates** checks the official `https://downloads.rclone.org/version.txt`. **Update built-in rclone** downloads the latest stable `rclone-vX.Y.Z-<platform>.zip`, verifies `SHA256SUMS`, extracts to a temporary file, backs up the current shadow as `rclone[.exe].old`, atomically replaces where possible, restarts, and checks `core/version`. An optional pinned stable `vX.Y.Z` is supported by the `version` argument of `update_bundled_rclone`. No app reinstallation or whole-app update is needed. Linux/macOS executable mode is restored; Windows rclone is stopped first so it can be replaced. Supported release assets: Windows/macOS/Linux, amd64 + arm64 (plus rclone's arm/386 variants where published); app packaging targets are narrower.
- **Reset to app-bundled** removes only the app-data shadow and restarts. **Roll back** swaps the current shadow with `rclone[.exe].old`. **Restart** restarts the currently selected source. **Probe** reports the selected binary, `rclone version`, running version, shadow/system/app-bundled paths, and the last error. Failures (offline, no matching release, checksum mismatch, invalid ZIP, permissions, incompatible version, readiness timeout) do not silently switch source; checksum/download/extract failures leave the previous shadow intact. Keep a current backup: `.old` contains the previous *user-updated* copy, not a separate copy of app-shipped rclone.
- **Installed on this device**: selects the first `rclone[.exe]` on `PATH`. The app does not update package-manager/system rclone. Update that installation separately (for example with its package manager or `rclone selfupdate`), or choose **Built-in updated rclone**. **Custom binary**: full path to `rclone` / `rclone.exe`; no checksum or version management by this app. Rclone **v1.75.0 or newer** is recommended (this app targets rclone 1.75 RC/OAuth behavior); verify with `rclone version`. Readiness/RC errors show incompatibility. No shell arguments are accepted in the custom path.
- **Manual shadow update**: quit conflicting use; create `<app-data>/rclone-updates/`; place an official checksummed `rclone` (`rclone.exe` on Windows); restart the app or press Restart. The `shadowPath` in probe output gives the exact directory/file. To revert manually, remove the `rclone[.exe]` shadow or restore `.old`, then restart. Manual shadow contents are not re-checksummed by the app on launch; verify the official `SHA256SUMS` yourself.
- **Manual in-place update**: stop the app; back up and replace the app-shipped `rclone` / `rclone.exe` beside the app (or the matching triple-suffixed development name) **only if the directory is writable**; verify the release checksum; `chmod +x` on Unix; restart. Do this only when no shadow copy exists (shadow wins). No `rclone.conf`, schedule, or job reset is needed.

</details>

## Development

All toolchain work runs through Docker. See **[CONTRIBUTING.md](CONTRIBUTING.md)** for the full setup, coding conventions, tests, and commit guidelines.

```bash
bash scripts/dev-ui.sh      # browser preview at http://localhost:8088
bash scripts/build.sh check # lint + typecheck + tests
```

## Security

Please do not open public issues for security problems. See **[SECURITY.md](SECURITY.md)** for supported versions, scope, and how to report a vulnerability privately.

## License

Licensed under the **[Apache License 2.0](LICENSE)**.

```
Copyright 2026 techconsulnerd

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
```
