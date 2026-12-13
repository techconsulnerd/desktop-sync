#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

command -v docker >/dev/null 2>&1 || {
  echo "ERROR: docker is required" >&2
  exit 1
}
docker buildx version >/dev/null

docker buildx bake dev --load

echo "UI preview: http://localhost:8088"
echo "Source is baked into the image; rerun this script after editing files."
exec docker run --rm --init -it \
  -p 8088:1420 \
  desktop-sync-dev:latest
