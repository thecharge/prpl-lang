#!/usr/bin/env bash
# Single-build mutant schemata driver using cargo-mutastic (1.5.4+).
# Compiles all mutants for a crate in one build and runs only covering tests per site.
set -euo pipefail

# Use the same executable that the caller fingerprints for the receipt.
export PATH="$PATH:$HOME/.local/bin:$HOME/.cargo/bin"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

command -v mutastic >/dev/null 2>&1 || {
    echo "mutastic not found. Install with: cargo install cargo-mutastic --locked" >&2
    exit 2
}

WORKERS="${PRPL_MUTATION_WORKERS:-$(nproc 2>/dev/null || echo 8)}"
THRESHOLD="${PRPL_MUTATION_THRESHOLD:-100}"
CRATE_DIR="${1:?usage: verify_rust_mutations_schemata.sh <crate-dir> [extra mutastic args...]}"
shift

exec mutastic run "$CRATE_DIR" \
    --workers="$WORKERS" \
    --threshold="$THRESHOLD" \
    --no-suggestions \
    "$@"
