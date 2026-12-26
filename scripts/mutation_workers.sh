#!/usr/bin/env bash
# Only the mutation driver sources this policy. Cargo targets stay worker-relative.
schedule_mutations() {
    local requested="$1" cpus="$2"
    [[ "$requested" =~ ^[1-9][0-9]*$ && "$cpus" =~ ^[1-9][0-9]*$ ]] || return 2
    jobs=$((requested < cpus ? requested : cpus))
    export CARGO_BUILD_JOBS=$((cpus / jobs))
    export NEXTEST_TEST_THREADS=$((cpus / 2 > 0 ? cpus / 2 : 1))
    export RAYON_NUM_THREADS="$CARGO_BUILD_JOBS"
    options+=("--jobserver=true" "--jobserver-tasks=$cpus")
}

configure_mutation_builds() {
    unset CARGO_BUILD_BUILD_DIR CARGO_INCREMENTAL RUSTC_WORKSPACE_WRAPPER
    export CARGO_TARGET_DIR=target
    # Keep test semantics while reducing debug info and linker input.
    export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=true
    export CARGO_PROFILE_TEST_OVERFLOW_CHECKS=true
    # When sccache is available, disable incremental compilation so every unmutated
    # crate hits the content-addressed compiler cache across workers and commits.
    export PATH="$HOME/.local/bin:$PATH"
    if command -v sccache >/dev/null 2>&1; then
        export RUSTC_WRAPPER="$(command -v sccache)"
        export CARGO_PROFILE_TEST_INCREMENTAL=false
        export SCCACHE_DIR="${SCCACHE_DIR:-$PWD/target/qualification/sccache}"
        export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
        TMPDIR=/tmp "$RUSTC_WRAPPER" --start-server >/dev/null 2>&1 || true
    else
        unset RUSTC_WRAPPER
        export CARGO_PROFILE_TEST_INCREMENTAL=true
    fi
    # Standalone Cargo fixtures without PRPL's policy use the standard test harness.
    if [[ -f .cargo/mutants.toml ]]; then
        options+=("--test-tool=nextest" "--cargo-test-arg=--tool-config-file=prpl:$1/mutation_nextest.toml")
    fi
}
