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

NAME="desktop-sync-tool-$$"
set +e
docker run --init -it --name "$NAME" desktop-sync-dev:latest sh
status=$?
set -e

cat <<EOF
Container '${NAME}' is still available.

Copy changed files back with:
  docker cp "${NAME}:/app/src/." "${ROOT}/src/"
  docker cp "${NAME}:/app/src-tauri/src/." "${ROOT}/src-tauri/src/"
  docker cp "${NAME}:/app/package.json" "${ROOT}/package.json"
  docker cp "${NAME}:/app/components.json" "${ROOT}/components.json"
  docker cp "${NAME}:/app/src-tauri/Cargo.toml" "${ROOT}/src-tauri/Cargo.toml"
  docker cp "${NAME}:/app/vite.config.ts" "${ROOT}/vite.config.ts"
  docker cp "${NAME}:/app/tsconfig.json" "${ROOT}/tsconfig.json"
  docker cp "${NAME}:/app/svelte.config.js" "${ROOT}/svelte.config.js"
  docker cp "${NAME}:/app/src/app.css" "${ROOT}/src/app.css"

Remove the container with:
  docker rm "${NAME}"
EOF

exit "$status"
