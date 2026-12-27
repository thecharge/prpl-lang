#!/usr/bin/env bash
# Build all hosted runtime objects once, then run all LLVM mutants from that binary.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
toolchain_image="$(docker/toolchain-image)"
MULL_OUT="$(docker run --rm --network none --pull never --tmpfs /tmp:rw,exec,nosuid,nodev,size=512m --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -e PRPL_SKIP_SANDBOX_TEST=1 -e PRPL_SKIP_TIMING_ASSERT=1 -v "$ROOT:/workspace:ro" "$toolchain_image" bash -c '
    set -euo pipefail
    cd "$(mktemp -d)"
    mkdir mull_rt
    for f in prpl_owner prpl_tree prpl_slab prpl_mem prpl_sched prpl_otel; do
        clang-16 -std=c11 -O1 -g -grecord-command-line -fsanitize=bounds -fsanitize-trap=bounds -fpass-plugin=/usr/lib/mull-ir-frontend-16 -I /workspace/runtime/c11 -c "/workspace/runtime/c11/${f}.c" -o "./mull_rt/${f}.o"
    done
    clang-16 -std=c11 -O1 -g -I /workspace/runtime/c11 -c /workspace/runtime/c11/prpl_sandbox_linux.c -o ./mull_rt/prpl_sandbox_linux.o
    clang-16 -std=c11 -O1 -g -I /workspace/runtime/c11 -c /workspace/runtime/c11/test_runtime.c -o ./mull_rt/test_runtime.o
    clang-16 ./mull_rt/*.o -lm -lpthread -o ./mull_rt/test_rt_mull
    mull-runner --workers=4 --mutation-score-threshold 80 ./mull_rt/test_rt_mull 2>&1
')" || { printf '%s\n' "$MULL_OUT" >&2; exit 1; }
SCORE="$(printf '%s\n' "$MULL_OUT" | sed -n 's/.*Mutation score: \([0-9]*\)%.*/\1/p')"
echo "Mull-16 mutation score on libprpl_rt: ${SCORE:-0}%"
if [[ ! "$SCORE" =~ ^(100|[89][0-9])$ ]]; then
    echo "ERROR: Mull-16 mutation score (${SCORE:-0}%) must be a single result between 80% and 100%." >&2
    exit 1
fi
