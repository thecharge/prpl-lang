#!/usr/bin/env bash
# Use a fresh profile set, including workspace integration and CLI subprocesses.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p target/delivery
if [[ "${PRPL_NO_CACHE:-0}" != "1" && -s target/delivery/coverage-cache.json && -s target/delivery/coverage-current.json ]]; then
    if python3 -B scripts/check_core_coverage.py --verify-cache \
        target/delivery/coverage-cache.json target/delivery/coverage-current.json; then
        exit 0
    fi
fi
rm -f target/delivery/coverage-cache.json
select_scratch_base() {
    local base="${TMPDIR:-$ROOT/target/delivery}"
    if [[ "$base" == "/dev/shm" ]]; then
        local avail_kb
        avail_kb="$(df -Pk /dev/shm 2>/dev/null | awk 'NR==2 {print $4}')"
        if [[ -z "$avail_kb" || "$avail_kb" -lt 2097152 ]]; then
            base="$ROOT/target/delivery"
        fi
    fi
    printf '%s\n' "$base"
}

configure_sqlite3_env() {
    if [[ -f "$1/libsqlite3.a" ]]; then
        export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
        export SQLITE3_LIB_DIR="$1"
        export SQLITE3_STATIC=1
    fi
}

# Reclaim any orphaned coverage tmpfs dirs left behind by SIGKILLed prior runs.
scratch_base="$(select_scratch_base)"
rm -rf "$scratch_base"/coverage.* 2>/dev/null || true
profiles="$(mktemp -d "$scratch_base/coverage.XXXXXXXX")"
cleanup() {
    local status=$?
    if [[ $status != 0 && -s "$profiles/files.json" ]]; then
        cp "$profiles/files.json" "target/delivery/${profiles##*/}.json"
    fi
    rm -rf "$profiles"
    return "$status"
}
trap cleanup EXIT INT TERM
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"
unset PRPL_BIN PRPL_COMPILER_SHA256
# Reuse only the verified native archives (libz3.a + libsqlite3.a). Keep instrumented objects private.
native="$(python3 -B scripts/native_dependency.py verify)"
host="$(rustc -vV | sed -n 's/^host: //p')"
config="target.$host.z3"
configure_sqlite3_env "$native"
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
# nextest does not run doctests. Run doctests and instrumented CLI replays concurrently.
PRPL_BIN="$(python3 -B scripts/check_core_coverage.py "$profiles" --cli)"
cargo test "${workspace[@]}" --doc >"$profiles/doctests" 2>&1 &
pid_doc=$!
(
    unset RUSTC_WORKSPACE_WRAPPER
    PRPL_BIN="$PRPL_BIN" python3 -B scripts/run_conformance.py --differential
) &
pid_conf=$!
(
    unset RUSTC_WORKSPACE_WRAPPER
    python3 -B tests/hooks/test_candidate_cli.py "$PRPL_BIN"
    python3 -B tests/hooks/test_language_book.py "$PRPL_BIN"
) &
pid_cli=$!
cov_status=0
wait "$pid_doc" || cov_status=$?
cat "$profiles/doctests"
wait "$pid_conf" || cov_status=$?
wait "$pid_cli" || cov_status=$?
if (( cov_status != 0 )); then exit "$cov_status"; fi
unset RUSTC_WORKSPACE_WRAPPER
test "$(python3 -B scripts/native_dependency.py verify)" = "$native"
python3 -B scripts/check_core_coverage.py "$profiles"
cp --remove-destination "$profiles/files.json" target/delivery/coverage-current.json
python3 -B scripts/check_core_coverage.py --write-cache \
    target/delivery/coverage-cache.json target/delivery/coverage-current.json
