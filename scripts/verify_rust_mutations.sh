#!/usr/bin/env bash
# The caller owns a fresh work directory and keeps the reports separately.
set -euo pipefail
work="${1:?missing work directory}"
output="${2:?missing report directory}"
# Shared artifacts can leave integration tests linked to an earlier library.
# Refuse a reused build directory even when the caller supplied a stale path.
unset PRPL_BIN CARGO_BUILD_BUILD_DIR
export CARGO_TARGET_DIR="$work/mutation-build"
mkdir "$CARGO_TARGET_DIR"
cargo mutants --in-diff "$work/changes.diff" --in-place --output "$output"
