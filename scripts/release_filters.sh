#!/usr/bin/env bash
# Shared selective test exclusion and benchmark execution filter helpers.

prpl_csv_contains() {
    local csv="$1" needle="$2" item
    [[ -n "$csv" ]] || return 1
    IFS=',' read -r -a _items <<< "$csv"
    for item in "${_items[@]}"; do
        item="${item//[[:space:]]/}"
        if [[ "$item" == "$needle" ]]; then
            return 0
        fi
    done
    return 1
}

prpl_should_run_test() {
    local name="$1"
    if prpl_csv_contains "${PRPL_EXCLUDE_TESTS:-}" "$name"; then
        echo "[release-filter SKIP test] $name (excluded via --exclude-tests)"
        return 1
    fi
    return 0
}

prpl_should_run_bench() {
    local name="$1"
    local mode="${PRPL_BENCH_MODE:-all}"
    case "$mode" in
        all|"") return 0 ;;
        none)
            echo "[release-filter SKIP bench] $name (--bench=none)"
            return 1
            ;;
        *)
            if prpl_csv_contains "$mode" "$name"; then
                return 0
            fi
            echo "[release-filter SKIP bench] $name (--bench=$mode)"
            return 1
            ;;
    esac
}
