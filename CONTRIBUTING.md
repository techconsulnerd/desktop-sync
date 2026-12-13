# Contributing

Thanks for taking the time to contribute! This guide covers the workflow and
conventions used in this repository.

By participating, you agree to follow the [Code of Conduct](#code-of-conduct)
and to license your contributions under the project's
[Apache 2.0 license](LICENSE).

## Ways to contribute

- Report bugs with clear reproduction steps.
- Suggest features or UX improvements.
- Improve documentation.
- Submit pull requests for fixes, tests, or features.

For security issues, **do not open a public issue**; follow
[SECURITY.md](SECURITY.md) instead.

## Development setup

The toolchain is fully containerized. You only need:

- Docker with Buildx.
- Bash (Git Bash or WSL on Windows).

No local Node, Rust, or Tauri installation is required (or expected).

```bash
# UI dev preview in a browser with mocked Tauri IPC → http://localhost:8088
bash scripts/dev-ui.sh

# Lint + typecheck + tests
bash scripts/build.sh check

# Build all release artifacts into ./release/
bash scripts/build.sh release

# One-off shell for npm/shadcn/cargo commands
bash scripts/tool.sh
```

Notes:

- Source is baked into the images; rerun the dev script after editing files.
- The first build is slow (npm/Cargo downloads); later builds are incremental
  thanks to BuildKit cache mounts.
- On arm64 hosts, create an emulating builder first:
  `docker buildx create --use --name rclone-builder --driver docker-container --platform linux/amd64`.

### Toolchain discipline

- Never run `npm`, `npx`, `cargo`, or `tauri` on the host. Everything goes
  through Docker.
- Verify with `bash scripts/build.sh check` before every commit.
- One-off interactive work (adding shadcn components, debugging) uses
  `bash scripts/tool.sh`.

## Project layout

```text
src/                 Svelte 5 frontend
  lib/pages/         Top-level pages (Dashboard, Remotes, Jobs, Activity, Settings)
  lib/components/    App components and shadcn-svelte UI primitives
  lib/api.ts         Typed wrappers around Tauri IPC commands
src-tauri/           Rust backend (Tauri 2)
  src/commands/      Tauri command modules
  src/rclone/        rclone sidecar supervision, RC API, OAuth
  src/jobs/          Job store, runner, scheduler
scripts/             Docker-driven build and dev helpers
docker/              Dockerfile and build configuration
```

## Frontend conventions

- TypeScript strict mode; Svelte 5 runes syntax (`$state`, `$derived`,
  `$effect`) instead of legacy `export let` reactivity.
- Tailwind classes only: no inline `style=` attributes, no raw CSS outside
  `src/app.css` design tokens.
- Use shadcn-svelte primitives from `src/lib/components/ui/*`; page-specific
  components live in `src/lib/pages/*` or `src/lib/components/*`.
- All backend calls go through `src/lib/tauri.ts` wrappers; never import
  `@tauri-apps/api/core` directly in pages, so the browser-mock fallback keeps
  working.
- File naming is kebab-case (`.svelte.ts` for stores). Stores live in
  `src/lib/stores/`.

## Backend conventions

- Every Tauri command returns `Result<T, AppError>`; no `.unwrap()` or
  `.expect()` in command paths.
- Async via tokio; use the shared `rclone::api` client for RC calls. No ad-hoc
  HTTP elsewhere.
- `rclone.conf` is the single source of truth for remotes and is modified
  **only** through rclone RC `config/*` endpoints.
- Never log tokens, passwords, or full URLs containing credentials.
- Add a unit test for each new command or module. Integration behavior is
  verified by the packaged build.

## Tests and checks

- Frontend: Vitest (`npm test` through the Docker check target).
- Backend: Rust unit tests (`cargo test` through the Docker check target).
- Run everything with `bash scripts/build.sh check` before opening a pull
  request.

## Commits and pull requests

- Use [Conventional Commits](https://www.conventionalcommits.org/)
  (`feat:`, `fix:`, `chore:`, `docs:`, ...).
- Keep commits focused; no empty commits and no force pushes to shared
  branches.
- Describe the motivation and the user-visible effect in the PR description.
- Link related issues and include screenshots for UI changes where possible.
- Make sure `bash scripts/build.sh check` passes.

## Releasing

The app version is defined once, in `src-tauri/Cargo.toml`.
`src-tauri/tauri.conf.json` deliberately omits `version`, so Tauri falls back to
the Cargo version for installer names, package metadata, and
`app.package_info()`.

1. Move the `[Unreleased]` entries in `CHANGELOG.md` into a
   `## [x.y.z] - YYYY-MM-DD` section.
2. Bump the version everywhere it is recorded:
   `bash scripts/set-version.sh x.y.z`.
3. Build: `bash scripts/build.sh release`. `release/` must contain artifacts
   named with the new version (e.g. `Desktop Sync_1.0.0_x64-setup.exe`).

`bash scripts/check-version.sh` fails when `Cargo.toml`, `package.json`, or the
newest `CHANGELOG.md` release disagree; it runs as part of
`bash scripts/build.sh check` and before any release build, so a version bump
that misses the changelog (or vice versa) cannot ship.

## Assets and generated files

- Icons, sidecars, and release artifacts are generated by scripts; do not
  hand-edit outputs.
- Never commit generated directories (`.home/`, `.appdata/`, `node_modules/`,
  `release/`, `src-tauri/target/`, sidecar binaries). They are gitignored.
- Lockfiles (`package-lock.json`, `src-tauri/Cargo.lock`) are not committed;
  they are gitignored and excluded from the Docker build context.
- Host-written JSON files must be BOM-free. A UTF-8 BOM breaks some JSON
  parsers.

## Code of conduct

Be respectful, constructive, and considerate. Harassment, discrimination, and
hostile behavior are not tolerated in issues, pull requests, or discussions.
Maintainers may remove content or ban participants who violate this
expectation.
