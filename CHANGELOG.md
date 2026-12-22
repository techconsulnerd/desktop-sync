# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.0.1] - 2026-12-22

### Fixed

- Google Drive and Dropbox remote setup now passes a custom OAuth client ID and
  client secret to `rclone authorize`, so the token is issued to the user's
  OAuth app instead of rclone's built-in app. Client credentials are supplied
  through the authorize process environment rather than its command line, and
  the client secret is stored in plain text as rclone expects so token refresh
  keeps using the same OAuth app.

## [1.0.0] - 2026-12-13

First public release. The app is a complete desktop front end for rclone:
configure remotes, define sync jobs, run them on demand or on a schedule, and
follow transfers live.

### Added

#### Remotes
- Guided remote wizard with first-class support for **Local**, **Google
  Drive**, **Dropbox**, **S3**, **SFTP**, and **WebDAV**, plus a **custom**
  rclone type with free-form key/value parameters.
- OAuth sign-in flow for OAuth-based providers: the app opens the consent URL
  and captures the token without touching `rclone.conf` by hand.
- Per-provider field forms (text, password, number, and select inputs) with
  sensible defaults and optional custom OAuth client credentials.
- Remote connection testing and remote deletion.

#### Sync jobs
- Create, edit, enable/disable, and delete sync jobs.
- Three transfer modes: **sync**, **copy**, and **move**.
- Source and destination selection with a built-in folder browser.
- Scheduling per job: **manual**, **interval** (every N minutes), or **daily**
  at a chosen time.
- Per-job options: dry run, allow deletes, bandwidth limit, and exclude
  patterns.

#### Runs and live progress
- Live transfer progress: bytes transferred, speed, ETA, current file, files
  transferred, and error count.
- Cancel a running job at any time.
- Per-run history with status, duration, bytes/files transferred, and the full
  list of captured errors (message, path, and timestamp).
- Activity page aggregating runs across all jobs, with status filters.
- Job detail page with current status and recent runs for that job.
- Desktop notifications on success and failure (individually configurable).

#### Scheduling
- In-process scheduler that persists job schedules and next/last run times.
- Pause and resume all schedules from the system tray.
- Optional catch-up of runs missed while the app was not running.

#### rclone engine
- Choice of engine source: **built-in** rclone, **rclone installed on this
  device** (from `PATH`), or a **custom binary** path.
- Engine probe showing the selected binary, `rclone version`, running version,
  shadow/system/app-bundled paths, and the last error.
- Update checks against the official rclone release feed and in-app updates of
  the built-in rclone, verified with the official `SHA256SUMS`.
- Roll back to the previous built-in binary, reset to the app-bundled copy, or
  restart the engine, all without reinstalling the app.
- rclone runs as a local sidecar (`rclone rcd`) bound to `127.0.0.1` with random
  per-run credentials.

#### App and platform
- Tray-resident app: closing the window can hide it to the tray while
  schedules keep running; tray menu with Show, Pause schedules, and Quit.
- Dashboard with app, sidecar, and rclone version status, jobs overview, and
  next scheduled runs.
- Settings for default bandwidth limit, log level, launch at startup,
  close-to-tray behavior, success/failure notifications, and missed-run
  catch-up.
- Graceful shutdown: active runs are stopped and recorded, and the sidecar is
  cleaned up on exit.
- Dark/light theme support.
- Cross-platform packaging: Linux **AppImage** and **deb**, Windows **NSIS**
  installer.
- Fully Dockerized build and check pipeline (Buildx/Bake), including
  cross-compilation of the Windows installer.
- Browser-based UI development mode with mocked Tauri IPC.
- Frontend unit tests (Vitest) and Rust unit tests for backend modules.

### Notes
- Jobs only run while the app is running (it is tray-resident, so this is
  usually only a concern after a full quit).
- rclone **v1.75.0 or newer** is recommended.
- macOS packaging is not included yet; it must be built on a Mac or in CI with
  `tauri-apps/tauri-action`.

[Unreleased]: https://github.com/techconsulnerd/desktop-sync/compare/v1.0.1...HEAD
[1.0.1]: https://github.com/techconsulnerd/desktop-sync/releases/tag/v1.0.1
[1.0.0]: https://github.com/techconsulnerd/desktop-sync/releases/tag/v1.0.0
