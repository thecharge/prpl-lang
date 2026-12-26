#!/usr/bin/env bash
# Execute the coverage-guided fuzzers and the candidate differential suites.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/review_native.sh
host="$(rustc -vV | sed -n 's/^host: //p')"
mkdir -p target/delivery
work="$(mktemp -d "${TMPDIR:-$root/target/delivery}/fuzz.XXXXXXXX")"
trap 'rm -rf "$work/corpus"' EXIT
build="${CARGO_TARGET_DIR:-$root/target}/compiler-fuzz"
coverage="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3"
coverage+=" -Cllvm-args=-sanitizer-coverage-inline-8bit-counters"
coverage+=" -Cllvm-args=-sanitizer-coverage-pc-table -Cllvm-args=-sanitizer-coverage-trace-compares"
RUSTFLAGS="$coverage" cargo build --locked --manifest-path fuzz/Cargo.toml \
    --target "$host" --target-dir "$build" -j 4
echo "Fuzz logs and failure inputs: $work"
for target in fuzz_parser_checker fuzz_prpl_smith; do
    corpus="$work/corpus/$target"
    mkdir -p "$corpus"
    cp tests/language/builtins/*.prpl "$corpus/"
    log="$work/$target.log"
    timeout 180s "$build/$host/debug/$target" "$corpus" -seed=151 -runs=1000 \
        -timeout=5 -max_len=512 -artifact_prefix="$work/$target-" 2>&1 | tee "$log" | tail -6
    grep -Eq '^#1000[[:space:]]+DONE[[:space:]]+cov: [1-9]' "$log"
done
export PRPL_BIN="${PRPL_BIN:?Select a compiler before running the differential fuzzer}"
target=fuzz_prpl_parity
corpus="$work/corpus/$target"
mkdir -p "$corpus"
for family in {0..9} a b c d; do
    printf '%b' "\\x0$family\\x07\\x02\\x01\\x00" > "$corpus/$family"
done
log="$work/$target.log"
timeout 300s "$build/$host/debug/$target" "$corpus" -seed=151 -runs=64 \
    -timeout=40 -max_len=5 -artifact_prefix="$work/$target-" 2>&1 | tee "$log" | tail -6
grep -Eq '^#64[[:space:]]+DONE[[:space:]]+cov: [1-9]' "$log"
export PRPL_FUZZ_SECONDS="${PRPL_FUZZ_SECONDS:-5}"
run_case() {
    cargo nextest run --locked -p prpl-cli --test "$1" "${native_args[@]}" --no-tests=fail -E "test(=$2)"
}
run_case prpl_smith_differential grammar_aware_parser_checker_fuzz_smoke_never_panics
run_case prpl_smith_differential prpl_smith_differential_parity_native_vs_rust_vm
run_case generated_c11 generated_trees_match_the_vm_native_and_instrumented_c
