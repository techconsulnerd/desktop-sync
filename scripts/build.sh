#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

command -v docker >/dev/null 2>&1 || {
  echo "ERROR: docker is required" >&2
  exit 1
}
docker buildx version >/dev/null

target="${1:-release}"
case "$target" in
  check)
    docker buildx bake check
    ;;
  release|artifacts)
    rm -rf "${ROOT}/release"
    docker buildx bake release
    echo "Artifacts in ${ROOT}/release:"
    ls -la "${ROOT}/release"
    ;;
  dev)
    docker buildx bake dev --load
    ;;
  *)
    echo "usage: $0 [check|release|dev]" >&2
    exit 1
    ;;
esac
