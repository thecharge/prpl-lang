#!/usr/bin/env bash
# Purge or verify absence of transient caches, mutation artifacts, and junk files.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MODE="clean"
if [[ "${1:-}" == "--verify" ]]; then
    MODE="verify"
elif [[ "${1:-}" == "--transient" ]]; then
    MODE="transient"
fi

TRANSIENT_PATTERNS=(
    "mutants.out"
    "mutants.out.old"
    ".prpl-tmp"
    ".prpl-cache"
    ".coverage"
    "coverage.xml"
    "lcov.info"
    "spans.jsonl"
)

if [[ "$MODE" == "verify" ]]; then
    found=0
    for p in "${TRANSIENT_PATTERNS[@]}"; do
        if [[ -e "$p" ]]; then
            echo "JUNK: found transient artifact '$p'"
            found=1
        fi
    done
    while IFS= read -r -d '' f; do
        echo "JUNK: found temp file '$f'"
        found=1
    done < <(find . -maxdepth 4 \
        -not -path './.git/*' \
        -not -path './target/*' \
        \( -name '*.tmp' -o -name '*.temp' -o -name '*.bak' -o -name '.coverage.*' -o -name '*.profraw' \) \
        -print0)
    if [[ "$found" -ne 0 ]]; then
        echo "Run ./scripts/clean.sh to remove junk artifacts."
        exit 1
    fi
    echo "Workspace is clean."
    exit 0
fi

for p in "${TRANSIENT_PATTERNS[@]}"; do
    rm -rf "$p"
done

find . -maxdepth 4 \
    -not -path './.git/*' \
    -not -path './target/*' \
    \( -name '*.tmp' -o -name '*.temp' -o -name '*.bak' -o -name '.coverage.*' -o -name '*.profraw' \) \
    -exec rm -rf {} +

if [[ "$MODE" == "clean" ]]; then
    rm -rf runtime/c11/build site/.preview target/*.* target/delivery/fuzz.* target/delivery/run.* \
        target/.prpl-package.* target/hip-tools.* /dev/shm/prpl-*
fi

echo "Cleaned transient artifacts."
