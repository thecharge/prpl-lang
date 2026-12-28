#!/usr/bin/env bash
# Keep the benchmark independent of Cargo artifacts from earlier revisions.
run_tier2_benchmark() (
    set -euo pipefail
    local build base="/tmp"
    if [[ -w /dev/shm && -x /dev/shm ]]; then base="/dev/shm"; fi
    build="$(mktemp -d "$base/prpl-tier2-bench.XXXXXXXX")"
    trap 'rm -rf -- "$build"' EXIT
    export CARGO_TARGET_DIR="$build" CARGO_BUILD_BUILD_DIR="$build"
    export PRPL_NO_CACHE=1
    cargo bench --locked -q -p prpl-backend-llvm --bench tier2_simd_bench -- --quick
)
