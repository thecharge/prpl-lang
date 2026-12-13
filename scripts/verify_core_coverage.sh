#!/usr/bin/env bash
# Use a fresh profile set, including workspace integration and CLI subprocesses.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p target/delivery
profiles="$(mktemp -d "$ROOT/target/delivery/coverage.XXXXXXXX")"
cleanup() {
    if [[ -s "$profiles/files.json" ]]; then
        cp "$profiles/files.json" "target/delivery/${profiles##*/}.json"
    fi
    rm -rf "$profiles"
    # Restore the normal debug CLI even if coverage or a test failed.
    cargo build --locked -q -p prpl-cli
}
trap cleanup EXIT
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"
unset PRPL_BIN
export LLVM_PROFILE_FILE="$profiles/%m.profraw"
RUSTC_WORKSPACE_WRAPPER="$ROOT/scripts/coverage_rustc.sh" \
    cargo test --locked --workspace --message-format=json >"$profiles/log" || {
        tail -100 "$profiles/log" >&2
        exit 1
    }
# Workspace tests do not exercise all language levels, fault paths or security
# diagnostics. Replay the frozen cases with Cargo's instrumented CLI as well.
PRPL_BIN="$(python3 -B scripts/check_core_coverage.py "$profiles" --cli)"
PRPL_BIN="$PRPL_BIN" python3 -B scripts/run_conformance.py --differential
python3 -B scripts/check_core_coverage.py "$profiles"
