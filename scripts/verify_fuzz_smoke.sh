#!/usr/bin/env bash
# Task 5.9 verification gate:
# 1. Verifies `fuzz/` (`cargo-fuzz` targets `fuzz_parser_checker` & `fuzz_prpl_smith`) build cleanly.
# 2. Runs grammar-aware parser/checker/PIR/formatter fuzzing + `prpl-smith` differential testing
#    (`Python P0 VM == Rust prpl-vm`) for `PRPL_FUZZ_SECONDS` (default: 5s in deep gate, 1800s for 30-min soak).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

TMP_FUZZ="$(mktemp -d /tmp/prpl_fuzz_gate_XXXXXX)"
trap 'rm -rf "$TMP_FUZZ" "$ROOT/fuzz/Cargo.lock"' EXIT

echo "== Task 5.9 [1/2]: Verify cargo-fuzz targets compile cleanly =="
cargo check --quiet --manifest-path "$ROOT/fuzz/Cargo.toml" --target-dir "$TMP_FUZZ"

FUZZ_SECS="${PRPL_FUZZ_SECONDS:-5}"
echo "== Task 5.9 [2/2]: Run prpl-smith differential & grammar-aware fuzz smoke (${FUZZ_SECS}s) =="
PRPL_FUZZ_SECONDS="$FUZZ_SECS" cargo test --quiet -p prpl-vm --test prpl_smith_differential -- --nocapture

echo "Task 5.9 fuzz & prpl-smith differential gate passed."
