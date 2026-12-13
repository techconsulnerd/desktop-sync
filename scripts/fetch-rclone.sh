#!/usr/bin/env bash
set -euo pipefail

# Downloads the official rclone release binaries used as the Tauri sidecar.
# The binaries are placed next to src-tauri/tauri.conf.json using Tauri's
# <name>-<target-triple> convention.
#
# Reference: https://downloads.rclone.org/

BASE="src-tauri/binaries"
LOCK="${TMPDIR:-/tmp}/.rclone-fetch.lock"

mkdir -p "$BASE"
exec 9>"$LOCK"
flock 9

cd "$BASE"

fetch_latest_version() {
  # downloads.rclone.org/version.txt returns e.g. "rclone v1.75.2"
  local tag
  tag=$(curl -fsSL https://downloads.rclone.org/version.txt | tr -d '[:space:]' | sed -n 's/^rclone \(v[0-9.]*\)$/\1/p')
  if [ -z "$tag" ]; then
    # Fallback to the GitHub releases API (rate limited, but a last resort).
    tag=$(curl -fsSL https://api.github.com/repos/rclone/rclone/releases/latest \
      | grep '"tag_name"' | cut -d'"' -f4)
  fi
  printf '%s' "$tag"
}
TAG=$(fetch_latest_version)
if [ -z "$TAG" ]; then
  echo "ERROR: could not determine the latest rclone version" >&2
  exit 1
fi
echo "Fetching rclone ${TAG}"

BASE_URL="https://downloads.rclone.org/${TAG}"

verify_checksum() {
  local asset="$1" file="$2" expected="$3" actual
  actual=$(sha256sum "$file" | cut -d' ' -f1)
  if [ "$actual" != "$expected" ]; then
    echo "ERROR: checksum mismatch for ${asset}" >&2
    echo "  expected ${expected}" >&2
    echo "  actual   ${actual}" >&2
    exit 1
  fi
}

fetch_zip() {
  local asset="$1" want="$2" target="$3"
  local url="${BASE_URL}/${asset}"

  if [ -f "$target" ]; then
    echo "  ${target} already present, skipping"
    return
  fi

  echo "  downloading ${url}"
  curl -fsSL -o "${asset}" "${url}"

  if [ -f "${BASE_URL}/SHA256SUMS" ]; then
    local expected
    expected=$(grep -F "  ${asset}" "${BASE_URL}/SHA256SUMS" | cut -d' ' -f1)
    if [ -n "$expected" ]; then
      verify_checksum "$asset" "$asset" "$expected"
    fi
  fi

  unzip -o -q "${asset}"
  cp "${want}" "${target}"
  chmod +x "${target}"
  rm -rf "${want%/*}" "${asset}"
}

fetch_zip \
  "rclone-${TAG}-linux-amd64.zip" \
  "rclone-${TAG}-linux-amd64/rclone" \
  "rclone-x86_64-unknown-linux-gnu"

fetch_zip \
  "rclone-${TAG}-windows-amd64.zip" \
  "rclone-${TAG}-windows-amd64/rclone.exe" \
  "rclone-x86_64-pc-windows-msvc.exe"

cd ../..
echo "Sidecar binaries:"
ls -la "$BASE"
