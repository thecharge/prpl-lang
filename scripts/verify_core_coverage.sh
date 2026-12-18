#!/usr/bin/env bash
# Use a fresh profile set, including workspace integration and CLI subprocesses.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p target/delivery
profiles="$(mktemp -d "$ROOT/target/delivery/coverage.XXXXXXXX")"
cleanup() {
    local status=$?
    if [[ -s "$profiles/files.json" ]]; then
        cp "$profiles/files.json" "target/delivery/${profiles##*/}.json"
    fi
    if [[ -d "$ROOT/crates" ]]; then
        find "$ROOT/crates" -maxdepth 2 -name 'default_*.profraw' -delete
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
export LLVM_PROFILE_FILE="$profiles/%m.profraw"
PRPL_COVERAGE_CRATES="$(python3 -B scripts/check_core_coverage.py --rustc-crates)"
export PRPL_COVERAGE_CRATES
RUSTC_WORKSPACE_WRAPPER="$ROOT/scripts/coverage_rustc.sh" \
    cargo test --locked --workspace --message-format=json \
    --config "$config.rustc-link-search=[\"native=$native\"]" \
    --config "$config.rustc-link-lib=[\"static=z3\",\"stdc++\"]" >"$profiles/log" || {
        tail -100 "$profiles/log" >&2
        exit 1
    }
# Workspace tests do not exercise all language levels, fault paths or security
# diagnostics. Replay the language cases with Cargo's instrumented CLI as well.
PRPL_BIN="$(python3 -B scripts/check_core_coverage.py "$profiles" --cli)"
PRPL_BIN="$PRPL_BIN" python3 -B scripts/run_conformance.py --differential
python3 -B tests/hooks/test_candidate_cli.py "$PRPL_BIN"
python3 -B tests/hooks/test_language_book.py "$PRPL_BIN"
test "$(python3 -B scripts/native_dependency.py verify)" = "$native"
python3 -B scripts/check_core_coverage.py "$profiles"
