#!/usr/bin/env bash
set -euo pipefail

ROOT="$(dirname "$0")/.."
RELEASE_DIR="${ROOT}/release"
mkdir -p "${RELEASE_DIR}"

copy_bundles() {
  local bundle_dir="$1"
  if [ -d "${bundle_dir}" ]; then
    find "${bundle_dir}/appimage" -name '*.AppImage' -exec cp -f {} "${RELEASE_DIR}/" \; 2>/dev/null || true
    find "${bundle_dir}/deb" -name '*.deb' -exec cp -f {} "${RELEASE_DIR}/" \; 2>/dev/null || true
    find "${bundle_dir}/nsis" -name '*.exe' -exec cp -f {} "${RELEASE_DIR}/" \; 2>/dev/null || true
    find "${bundle_dir}/msi" -name '*.msi' -exec cp -f {} "${RELEASE_DIR}/" \; 2>/dev/null || true
  fi
}

case "${1:-all}" in
  linux)
    copy_bundles "${ROOT}/src-tauri/target/release/bundle"
    ;;
  windows)
    copy_bundles "${ROOT}/src-tauri/target/x86_64-pc-windows-msvc/release/bundle"
    ;;
  all)
    copy_bundles "${ROOT}/src-tauri/target/release/bundle"
    copy_bundles "${ROOT}/src-tauri/target/x86_64-pc-windows-msvc/release/bundle"
    ;;
  *)
    echo "usage: $0 [linux|windows|all]" >&2
    exit 1
    ;;
esac

echo "Artifacts in ./release:"
ls -la "${RELEASE_DIR}"
