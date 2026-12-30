#!/usr/bin/env bash
# Run a complete matrix in a disposable container. Only export finished results.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
: "${PRPL_BIN:?Set PRPL_BIN to the release compiler}"
: "${PRPL_COMPILER_SHA256:?Set PRPL_COMPILER_SHA256 to the clean build digest}"
PRPL_BIN="$(realpath "$PRPL_BIN")"
[[ -x "$PRPL_BIN" && "$PRPL_COMPILER_SHA256" =~ ^[0-9a-f]{64}$ ]]
verify_candidate() {
  printf '%s  %s\n' "$PRPL_COMPILER_SHA256" "$PRPL_BIN" | sha256sum --check
}
verify_candidate
PRPL_VERSION="$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["workspace"]["package"]["version"])' "$REPO_ROOT/Cargo.toml")"
if [[ -z "${BENCH_IMAGE_TAG:-}" ]]; then
  BENCH_IMAGE_TAG=prpl-lang-bench-360:latest
  REFRESH_KEY="${REFRESH_KEY:-$(date -u +%Y%m%d%H%M%S)}"
  docker build --load --build-arg REFRESH_KEY="$REFRESH_KEY" -t "$BENCH_IMAGE_TAG" "$SCRIPT_DIR"
fi
BENCH_IMAGE_ID="$(docker image inspect -f '{{.Id}}' "$BENCH_IMAGE_TAG")"
CACHE_DIR="$REPO_ROOT/target/qualification/lang-bench-360-cache"
mkdir -p "$CACHE_DIR"
LANG_BENCH_NO_CACHE="${LANG_BENCH_NO_CACHE:-0}"
export PRPL_COMPILER_SHA256 PRPL_VERSION BENCH_IMAGE_ID LANG_BENCH_NO_CACHE
tmp="$(mktemp -d "${TMPDIR:-/dev/shm}/lang-bench-360.XXXXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
docker run --rm --network none --memory=6g --memory-swap=6g \
  --tmpfs /tmp:rw,exec,nosuid,nodev,size=4g \
  --tmpfs /bench:rw,exec,nosuid,nodev,size=1g \
  --tmpfs /root/.cache:rw,exec,nosuid,nodev,size=1g \
  -e XDG_CACHE_HOME=/tmp/cache -e ZIG_GLOBAL_CACHE_DIR=/tmp/zig-cache \
  -v "$PRPL_BIN:/usr/local/bin/prpl:ro" \
  -v "$SCRIPT_DIR:/inputs:ro" \
  -v "$CACHE_DIR:/bench-cache:rw" \
  -v "$REPO_ROOT/.agents/skills/lang-bench-360/languages.toml:/languages.toml:ro" \
  -e PRPL_COMPILER_SHA256 -e PRPL_VERSION -e BENCH_IMAGE_ID -e LANG_BENCH_NO_CACHE \
  "$BENCH_IMAGE_ID" bash -euc '
    cd /bench
    cp -R /inputs/workloads /inputs/harness .
    python3 -u harness/bench_runner.py >&2
    python3 -u harness/gen_charts.py >&2
    tar -cf - results.json RESULTS_TABLE.md VISUALIZATIONS
  ' > "$tmp/results.tar"
verify_candidate
tar -xf "$tmp/results.tar" -C "$tmp"
cp -R "$tmp/RESULTS_TABLE.md" "$tmp/VISUALIZATIONS" "$SCRIPT_DIR/"
cp "$tmp/results.json" "$SCRIPT_DIR/"
echo "Complete matrix and report written to $SCRIPT_DIR"
