#!/usr/bin/env bash
set -euo pipefail

# Bumps the app version everywhere it is recorded. src-tauri/Cargo.toml is the
# source of truth: src-tauri/tauri.conf.json intentionally has no version key,
# so Tauri (installer names, package metadata, app.package_info()) follows it.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

usage() {
  echo "usage: $0 <major.minor.patch>" >&2
  exit 1
}

[ "$#" -eq 1 ] || usage

version="$1"
case "${version}" in
  '' | .* | *. | *..* | *[!0-9.]*)
    echo "ERROR: '${version}' is not a semver version (expected e.g. 1.2.3)" >&2
    exit 1
    ;;
esac
if [ "$(printf '%s' "${version}" | awk -F. '{ print NF }')" -ne 3 ]; then
  echo "ERROR: '${version}' is not a semver version (expected e.g. 1.2.3)" >&2
  exit 1
fi

rewrite() {
  local file="$1" tmp
  tmp="$(mktemp)"
  sed -e '1s/^\xEF\xBB\xBF//' "${file}" | awk -v v="${version}" "$2" >"${tmp}"
  mv "${tmp}" "${file}"
}

# [package] version in Cargo.toml.
rewrite src-tauri/Cargo.toml '
  /^\[/ { section = $0; sub(/\r$/, "", section) }
  section == "[package]" && !done && /^version[[:space:]]*=/ {
    print "version = \"" v "\""
    done = 1
    next
  }
  { sub(/\r$/, ""); print }
'

# Top-level version in package.json.
rewrite package.json '
  !done && /^  "version": "/ {
    sub(/"version": "[^"]*"/, "\"version\": \"" v "\"")
    done = 1
  }
  { print }
'

# Both lockfiles are gitignored, but stale local copies leak into tooling.
if [ -f package-lock.json ]; then
  rewrite package-lock.json '
    !top && /^  "version": "/ {
      sub(/"version": "[^"]*"/, "\"version\": \"" v "\"")
      top = 1
    }
    /^    "": \{/ { root = 1 }
    root && !root_done && /^      "version": "/ {
      sub(/"version": "[^"]*"/, "\"version\": \"" v "\"")
      root_done = 1
    }
    { print }
  '
fi

if [ -f src-tauri/Cargo.lock ]; then
  rewrite src-tauri/Cargo.lock '
    $0 == "name = \"desktop-sync\"" { pkg = 1 }
    pkg && /^version = "/ {
      sub(/^version = "[^"]*"/, "version = \"" v "\"")
      pkg = 0
    }
    { print }
  '
fi

echo "Version set to ${version} in src-tauri/Cargo.toml, package.json, and lockfiles."
if ! grep -q "^## \[${version}\]" CHANGELOG.md 2>/dev/null; then
  echo "Next: add or rename a '## [${version}] - YYYY-MM-DD' section in CHANGELOG.md,"
  echo "then verify with: bash scripts/check-version.sh"
fi
