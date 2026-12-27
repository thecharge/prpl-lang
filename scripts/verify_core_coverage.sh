#!/usr/bin/env bash
# Use a fresh profile set, including workspace integration and CLI subprocesses.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p target/delivery
profiles="$(mktemp -d "${TMPDIR:-$ROOT/target/delivery}/coverage.XXXXXXXX")"
cleanup() {
    local status=$?
    if [[ $status != 0 && -s "$profiles/files.json" ]]; then
        cp "$profiles/files.json" "target/delivery/${profiles##*/}.json"
    fi
    rm -rf "$profiles"
    return "$status"
}
trap cleanup EXIT
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"
unset PRPL_BIN PRPL_COMPILER_SHA256
# Reuse only the verified native archive. Keep every instrumented object private.
native="$(python3 -B scripts/native_dependency.py verify)"
host="$(rustc -vV | sed -n 's/^host: //p')"
config="target.$host.z3"
export CARGO_TARGET_DIR="$profiles/build" CARGO_BUILD_BUILD_DIR="$profiles/build"
export LLVM_PROFILE_FILE="$profiles/%4m.profraw"
PRPL_COVERAGE_CRATES="$(python3 -B scripts/check_core_coverage.py --rustc-crates)"
export PRPL_COVERAGE_CRATES
workspace=(--locked --workspace
    --config "$config.rustc-link-search=[\"native=$native\"]"
    --config "$config.rustc-link-lib=[\"static=z3\",\"stdc++\"]")
export RUSTC_WORKSPACE_WRAPPER="$ROOT/scripts/coverage_rustc.sh"
# Keep Cargo's own manifest of test objects, including integration harnesses and the CLI.
cargo test "${workspace[@]}" --no-run --message-format=json >"$profiles/log" || {
        tail -100 "$profiles/log" >&2
        exit 1
    }
workers="$(python3 -B scripts/check_core_coverage.py "$profiles" --configure)"
options=("${workspace[@]}" --profile coverage --config-file "$profiles/nextest.toml")
# Listing a harness is not test execution. Keep those counters out of the merge.
LLVM_PROFILE_FILE="$profiles/list/%m.profraw" cargo nextest list "${options[@]}" \
    --message-format json >"$profiles/suites.json"
cargo nextest run "${options[@]}" --test-threads "$workers" --no-tests=fail --retries 0
python3 -B scripts/check_core_coverage.py "$profiles" --verify-tests
# nextest does not run doctests. Keep Cargo's doctests and the same instrumentation.
cargo test "${workspace[@]}" --doc | tee "$profiles/doctests"
unset RUSTC_WORKSPACE_WRAPPER
# Workspace tests do not exercise all language levels, fault paths or security
# diagnostics. Replay the language cases with Cargo's instrumented CLI as well.
PRPL_BIN="$(python3 -B scripts/check_core_coverage.py "$profiles" --cli)"
PRPL_BIN="$PRPL_BIN" python3 -B scripts/run_conformance.py --differential
python3 -B tests/hooks/test_candidate_cli.py "$PRPL_BIN"
python3 -B tests/hooks/test_language_book.py "$PRPL_BIN"
test "$(python3 -B scripts/native_dependency.py verify)" = "$native"
python3 -B scripts/check_core_coverage.py "$profiles"
cp --remove-destination "$profiles/files.json" target/delivery/coverage-current.json
