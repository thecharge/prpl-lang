#!/usr/bin/env bash
# Reproducible 9-language 360-degree benchmark runner (runs 100% inside Docker).
# Dynamically resolves the PRPL release binary (no hardcoded version pins).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
IMAGE_TAG="${BENCH_IMAGE_TAG:-prpl-lang-bench-360:latest}"

# Resolve PRPL binary dynamically (override via PRPL_BIN env var if desired)
if [[ -n "${PRPL_BIN:-}" ]]; then
  RESOLVED_PRPL="$PRPL_BIN"
elif [[ -x "$REPO_ROOT/target/release-candidate/release/prpl" ]]; then
  RESOLVED_PRPL="$REPO_ROOT/target/release-candidate/release/prpl"
elif [[ -x "$REPO_ROOT/target/release/prpl" ]]; then
  RESOLVED_PRPL="$REPO_ROOT/target/release/prpl"
else
  echo "ERROR: Could not find compiled PRPL binary. Set PRPL_BIN=/path/to/prpl." >&2
  exit 1
fi

echo "[reproduce.sh] Building Docker image $IMAGE_TAG (all toolchains resolved dynamically)..."
docker build --load -t "$IMAGE_TAG" "$SCRIPT_DIR"

echo "[reproduce.sh] Running full benchmark harness inside Docker using PRPL binary: $RESOLVED_PRPL"
docker run --rm \
  -v "$RESOLVED_PRPL:/usr/local/bin/prpl:ro" \
  -v "$SCRIPT_DIR:/bench" \
  "$IMAGE_TAG" \
  bash -c "python3 -u /bench/harness/bench_runner.py && python3 -u /bench/harness/gen_charts.py"

echo "[reproduce.sh] Complete! Artifacts written to $SCRIPT_DIR/results.json and $SCRIPT_DIR/VISUALIZATIONS/"
