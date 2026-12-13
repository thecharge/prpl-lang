#!/usr/bin/env bash
# Cargo invokes this wrapper only for workspace crates in the coverage pass.
set -euo pipefail
case "${3:-}" in
    prpl_syntax|prpl_check|prpl_pir)
        # Enable only rustc's experimental branch counters in these crates.
        # Release, lint, test and mutation builds never use this wrapper.
        export RUSTC_BOOTSTRAP="$3"
        exec "$@" -C instrument-coverage -Z coverage-options=branch ;;
    *) exec "$@" -C instrument-coverage ;;
esac
