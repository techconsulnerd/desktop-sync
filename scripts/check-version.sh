#!/usr/bin/env bash
set -euo pipefail

# Fails when the app version metadata disagrees with itself. Tauri derives the
# installer/package names (e.g. "Desktop Sync_1.0.0_x64-setup.exe") from the
# version recorded in src-tauri/Cargo.toml, so that file is the source of truth.
# src-tauri/tauri.conf.json must not pin a version of its own: Tauri falls back
# to the Cargo version when the key is absent.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

fail() {
  echo "ERROR: $*" >&2
  exit 1
}

cargo_version="$(
  sed -e '1s/^\xEF\xBB\xBF//' src-tauri/Cargo.toml | awk '
    /^\[/ { section = $0; sub(/\r$/, "", section) }
    section == "[package]" && /^version[[:space:]]*=/ {
      sub(/\r$/, "")
      gsub(/^version[[:space:]]*=[[:space:]]*"|"[[:space:]]*$/, "")
      print
      exit
    }
  '
)"
[ -n "${cargo_version}" ] || fail "could not read the [package] version from src-tauri/Cargo.toml"

package_version="$(
  awk '
    /^  "version": "/ {
      gsub(/^  "version": "|",$/, "")
      print
      exit
    }
  ' package.json
)"
[ -n "${package_version}" ] || fail "could not read the version from package.json"

[ "${cargo_version}" = "${package_version}" ] || fail \
  "version drift: src-tauri/Cargo.toml has ${cargo_version} but package.json has ${package_version}"

if grep -Eq '"version"[[:space:]]*:' src-tauri/tauri.conf.json; then
  fail "src-tauri/tauri.conf.json pins a version; remove it so Tauri uses the src-tauri/Cargo.toml version"
fi

# CHANGELOG.md can be absent outside a full checkout, so only enforce it when
# present. It is explicitly re-included in the Docker build context via
# .dockerignore, so CI and release builds do check it.
checked="Cargo.toml, package.json"
if [ -f CHANGELOG.md ]; then
  changelog_version="$(
    grep -m1 -E '^## \[[0-9]+\.[0-9]+\.[0-9]+\]' CHANGELOG.md \
      | sed -E 's/^## \[([^]]+)\].*/\1/'
  )"
  [ -n "${changelog_version}" ] || fail "could not find a released version heading in CHANGELOG.md"
  [ "${changelog_version}" = "${cargo_version}" ] || fail \
    "CHANGELOG.md's newest release is ${changelog_version} but the app version is ${cargo_version}"
  checked="${checked}, CHANGELOG.md"
fi

echo "version ${cargo_version} is consistent (${checked})"
