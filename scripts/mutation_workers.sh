#!/usr/bin/env bash
# Only the mutation driver sources this policy. Cargo targets stay worker-relative.
schedule_mutations() {
    local requested="$1" cpus="$2"
    [[ "$requested" =~ ^[1-9][0-9]*$ && "$cpus" =~ ^[1-9][0-9]*$ ]] || return 2
    jobs=$((requested < cpus ? requested : cpus))
    export CARGO_BUILD_JOBS=$((cpus / jobs))
    export NEXTEST_TEST_THREADS=$((cpus / 4 > 0 ? cpus / 4 : 1))
    export RAYON_NUM_THREADS="$CARGO_BUILD_JOBS"
    options+=("--jobserver=true" "--jobserver-tasks=$cpus")
}

configure_mutation_builds() {
    unset CARGO_BUILD_BUILD_DIR CARGO_INCREMENTAL RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
    export CARGO_TARGET_DIR=target CARGO_PROFILE_TEST_INCREMENTAL=true
    # Keep test semantics while reducing incremental cache writes and linker input.
    # Incremental compilation compiles mutated files in ~3-5s vs ~35s non-incremental.
    export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=true
    export CARGO_PROFILE_TEST_OVERFLOW_CHECKS=true CARGO_PROFILE_TEST_CODEGEN_UNITS=256
    # Standalone Cargo fixtures without PRPL's policy use the standard test harness.
    if [[ -f .cargo/mutants.toml ]]; then
        # Dependencies are compiled from cold in every worker. Keep the workspace's
        # test profile and its assertions, and omit third-party optimization here.
        options+=('--cargo-arg=--config=profile.test.package."*".opt-level=0')
        options+=("--test-tool=nextest" "--cargo-test-arg=--tool-config-file=prpl:$1/mutation_nextest.toml")
    fi
}
