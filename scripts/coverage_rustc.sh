#!/usr/bin/env bash
# Cargo invokes this wrapper only for workspace crates in the coverage pass.
set -euo pipefail
case " ${PRPL_COVERAGE_CRATES:?missing coverage policy} " in
    *" ${3:-} "*)
        # Enable only rustc's experimental branch counters in these crates.
        # Release, lint, test and mutation builds never use this wrapper.
        export RUSTC_BOOTSTRAP="$3"
        exec "$@" -C instrument-coverage -Z coverage-options=branch ;;
    *) exec "$@" -C instrument-coverage ;;
esac
