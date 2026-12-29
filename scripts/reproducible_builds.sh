#!/usr/bin/env bash
# The caller owns PACKAGE_WORK and removes it only after both workers exit.
build_release_pair() {
    local left="$1" right="$2" first second result=0
    mkdir -m 700 -- "$left" "$right" || return 1
    if ! python3 -B "$ROOT/scripts/native_dependency.py" verify >/dev/null 2>&1; then
        python3 -B "$ROOT/scripts/native_dependency.py" prepare >/dev/null || return 1
    fi
    echo "==> Starting independent release builds 1 and 2 concurrently"
    local cpus total jobs
    cpus="$(nproc 2>/dev/null || echo 4)"
    total="${CARGO_BUILD_JOBS:-$cpus}"
    jobs=$(( (total + 1) / 2 ))
    CARGO_BUILD_JOBS="$jobs" build_clean_release "$left" &
    first=$!
    CARGO_BUILD_JOBS="$jobs" build_clean_release "$right" &
    second=$!
    wait "$first" || result=$?
    wait "$second" || result=$?
    return "$result"
}

compare_release_pair() {
    local first second
    if [[ ! -f "$1" || ! -f "$2" || -L "$1" || -L "$2" || "$1" -ef "$2" ]]; then
        echo "Expected two distinct regular release outputs" >&2
        return 1
    fi
    first="$(sha256sum -- "$1")" || return 1
    second="$(sha256sum -- "$2")" || return 1
    printf 'Release build 1: %s\nRelease build 2: %s\n' "$first" "$second"
    if [[ "${first%% *}" != "${second%% *}" ]] || ! cmp -s -- "$1" "$2"; then
        echo "Independent release builds produced different binaries" >&2
        return 1
    fi
}
