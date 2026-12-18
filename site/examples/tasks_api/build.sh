#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PRPL="${PRPL:-$DIR/../../target/release/prpl}"
OUT="${OUT:-$DIR/../../target/tasks_api}"

if [ ! -x "$PRPL" ]; then
    PRPL="$(command -v prpl || true)"
fi
if [ -z "$PRPL" ]; then
    echo "prpl binary not found. Run 'cargo build --release -p prpl-cli' from the repo root." >&2
    exit 1
fi

echo "==> Checking types and compliance"
"$PRPL" check "$DIR/server.prpl"

echo "==> Running unit tests (tree + slab VM backends)"
"$PRPL" test --vm "$DIR/tasks_api_test.prpl"

echo "==> Building optimized native binary: $OUT"
"$PRPL" build --optimize "$DIR/server.prpl" -o "$OUT"
echo "Done: $OUT"
