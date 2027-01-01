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
export PRPL_BIN="${PRPL_BIN:?Select a compiler before running the differential fuzzer}"
run_fuzzer() {
    local target="$1" runs="$2" tmo="$3" maxlen="$4" seed_mode="$5"
    local corpus="$work/corpus/$target" log="$work/$target.log"
    mkdir -p "$corpus"
    if [[ "$seed_mode" == "builtins" ]]; then
        cp tests/language/builtins/*.prpl "$corpus/"
    else
        for family in {0..9} a b c d; do
            printf '%b' "\\x0$family\\x07\\x02\\x01\\x00" > "$corpus/$family"
        done
    fi
    timeout 300s "$build/$host/debug/$target" "$corpus" -seed=151 -runs="$runs" \
        -timeout="$tmo" -max_len="$maxlen" -artifact_prefix="$work/$target-" >"$log" 2>&1
    tail -6 "$log"
    grep -Eq "^#${runs}[[:space:]]+DONE[[:space:]]+cov: [1-9]" "$log"
}
run_fuzzer fuzz_parser_checker 1000 5 512 builtins & p1=$!
run_fuzzer fuzz_prpl_smith 1000 5 512 builtins & p2=$!
run_fuzzer fuzz_prpl_parity 64 40 5 bytes & p3=$!
fuzz_rc=0
for pid in "$p1" "$p2" "$p3"; do
    wait "$pid" || fuzz_rc=1
done
if (( fuzz_rc != 0 )); then
    exit "$fuzz_rc"
fi
export PRPL_FUZZ_SECONDS="${PRPL_FUZZ_SECONDS:-5}"
cargo nextest run --locked -p prpl-cli --test prpl_smith_differential --test generated_c11 \
    "${native_args[@]}" --no-tests=fail \
    -E 'test(=grammar_aware_parser_checker_fuzz_smoke_never_panics) | test(=prpl_smith_differential_parity_across_backends) | test(=fuzz_corpus_regression_seeds_match_across_backends) | test(=generated_trees_match_the_vm_native_and_instrumented_c)'
