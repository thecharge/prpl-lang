#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PRPL="${PRPL_BIN:-$ROOT/target/debug/prpl}"
BIN="/tmp/prpl_x_algorithm_bench"
"$PRPL" test "$ROOT/examples/x_algorithm/feed_test.prpl"
"$PRPL" prove "$ROOT/examples/x_algorithm/store.prpl"
"$PRPL" build --release --no-cache "$ROOT/examples/x_algorithm/main.prpl" -o "$BIN"
echo "== 1T =="
"$BIN" 1000000 1000 1798440416 0 1
echo "== 8T (cap 8) =="
"$BIN" 1000000 1000 1798440416 0 8
rm -f "$BIN"
