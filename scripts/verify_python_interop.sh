#!/usr/bin/env bash
# Task 11.6 verification gate: builds the native PyO3 CPython extension (`prpl_native.so`)
# and runs the Python E2E suite verifying in-process PRPL execution, static checking,
# and zero-copy Apache Parquet/Arrow schema validation.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

cargo build -q -p prpl-interop --features python

TMP_DIR="$(mktemp -d /tmp/prpl_py_ext.XXXXXX)"
trap 'rm -rf "$TMP_DIR"' EXIT

cp "$ROOT_DIR/target/debug/libprpl_interop.so" "$TMP_DIR/prpl_native.so"
PYTHONPATH="$TMP_DIR:$ROOT_DIR/python" python3 "$ROOT_DIR/python/test_prpl_interop.py"
echo "Task 11.6 PyO3 + Apache Arrow/Parquet Python E2E gate passed."
