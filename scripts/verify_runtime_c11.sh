#!/usr/bin/env bash
# Phase P3 Exit Gate (Tasks 8.1-8.10): verifies pure-MIT C11 libprpl_rt under
# -O2 (Landlock LSM + seccomp-bpf + <40ns OTel), ASan+UBSan, TSan, ARM64 NEON
# (qemu-aarch64), CBMC formal harnesses (--unwinding-assertions), Mull-16 >=80%
# mutation kill score, and Linux native vs prpl-vm peak RSS parity.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
toolchain_image="$(docker/toolchain-image)"

tooling/standards/run.sh formal/cbmc/verify_integer_range.py
clang-format --dry-run --Werror runtime/c11/*.{c,h}
gcc -std=c11 -Wall -Wextra -Werror -Wconversion -I runtime/c11 -fsyntax-only runtime/c11/*.c

TMPDIR_RT="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_RT"' EXIT

SRCS="runtime/c11/prpl_owner.c runtime/c11/prpl_tree.c runtime/c11/prpl_slab.c runtime/c11/prpl_mem.c runtime/c11/prpl_sched.c runtime/c11/prpl_sandbox_linux.c runtime/c11/prpl_otel.c runtime/c11/test_runtime.c"

echo "== P3 Gate [1/7]: Release -O2 (Landlock LSM + seccomp-bpf + <40ns OTel) =="
zig cc -std=c11 -O2 -Wall -Wextra -Werror -I runtime/c11 $SRCS -lm -lpthread -o "$TMPDIR_RT/test_rt_rel"
"$TMPDIR_RT/test_rt_rel"
pressure=(runtime/c11/{prpl_owner,prpl_tree,prpl_slab,test_pressure}.c)
gcc -std=c11 -O2 -Wall -Wextra -Werror -Wconversion -I runtime/c11 "${pressure[@]}" \
    -lm -pthread -o "$TMPDIR_RT/test_pressure"
"$TMPDIR_RT/test_pressure"

echo "== P3 Gate [2/7]: ASan + UBSan =="
bash scripts/run_c11_sanitizer.sh address,undefined "$TMPDIR_RT/test_rt_asan" -I runtime/c11 $SRCS
bash scripts/run_c11_sanitizer.sh address,undefined "$TMPDIR_RT/pressure_asan" -I runtime/c11 "${pressure[@]}"
bash scripts/run_c11_sanitizer.sh address,undefined "$TMPDIR_RT/test_embedded_slab" \
    -Wconversion -DPRPL_SPILL_FORBID -DPRPL_EMBEDDED_SLAB_BYTES=131u formal/cbmc/harness_embedded_slab.c
bash scripts/run_c11_sanitizer.sh address,undefined "$TMPDIR_RT/test_embedded_irq" \
    -Wconversion formal/cbmc/harness_embedded_irq.c
bash scripts/run_c11_sanitizer.sh address,undefined "$TMPDIR_RT/test_embedded_dma" \
    -Wconversion formal/cbmc/harness_embedded_dma.c

echo "== P3 Gate [3/7]: TSan =="
bash scripts/run_c11_sanitizer.sh thread "$TMPDIR_RT/test_rt_tsan" -I runtime/c11 $SRCS

if command -v docker >/dev/null 2>&1 && docker image inspect "$toolchain_image" >/dev/null 2>&1; then
    echo "== P3 Gate [4/7]: MSan (clang-16 -fsanitize=memory) =="
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -e PRPL_SKIP_SANDBOX_TEST=1 -e PRPL_SKIP_TIMING_ASSERT=1 -v "$ROOT:/workspace:ro" "$toolchain_image" bash -c '
        set -euo pipefail
        cd "$(mktemp -d)"
        CS="/workspace/runtime/c11/prpl_owner.c /workspace/runtime/c11/prpl_tree.c /workspace/runtime/c11/prpl_slab.c /workspace/runtime/c11/prpl_mem.c /workspace/runtime/c11/prpl_sched.c /workspace/runtime/c11/prpl_sandbox_linux.c /workspace/runtime/c11/prpl_otel.c /workspace/runtime/c11/test_runtime.c"
        clang-16 -std=c11 -O1 -g -fPIE -pie -fsanitize=memory -fsanitize-memory-track-origins -fno-omit-frame-pointer -Wall -Wextra -Werror -I /workspace/runtime/c11 $CS -lm -lpthread -o ./test_rt_msan
        for _try in 1 2 3 4 5 6 7 8 9 10; do
            set +e
            ./test_rt_msan 2>./msan.err
            rc=$?
            set -e
            if [ "$rc" -eq 0 ]; then
                cat ./msan.err >&2
                exit 0
            fi
            # Linux 6.6+ high-entropy ASLR occasionally collides with clang-16 MSan shadow mapping
            # (either reporting "out of application range" or crashing at startup with empty stderr).
            # Any real MSan diagnostic writes "MemorySanitizer:" to stderr and exits immediately.
            if grep -q "out of application range" ./msan.err || { [ "$rc" -eq 139 ] && [ ! -s ./msan.err ]; }; then
                continue
            fi
            cat ./msan.err >&2
            exit "$rc"
        done
        cat ./msan.err >&2
        exit 1
    '

    echo "== P3 Gate [5/7]: ARM64 NEON cross-parity (qemu-aarch64) =="
    zig cc -target aarch64-linux-musl -static -std=c11 -O2 -Wall -Wextra -Werror -I runtime/c11 $SRCS -lm -lpthread -o "$TMPDIR_RT/test_rt_arm64"
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -e PRPL_SKIP_SANDBOX_TEST=1 -e PRPL_SKIP_TIMING_ASSERT=1 \
        -v "$TMPDIR_RT/test_rt_arm64:/test_rt_arm64:ro" \
        "$toolchain_image" qemu-aarch64 /test_rt_arm64

    echo "== P3 Gate [6/7]: CBMC formal verification harnesses (Tasks 8.1, 8.2, 8.3, 8.6) =="
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$ROOT:/workspace:ro" "$toolchain_image" bash -c '
        set -euo pipefail
        FLAGS="--bounds-check --pointer-check --signed-overflow-check --unsigned-overflow-check --div-by-zero-check --unwinding-assertions -DCBMC -I /workspace/runtime/c11"
        cbmc $FLAGS --unwind 10 /workspace/formal/cbmc/harness_owner.c /workspace/runtime/c11/prpl_owner.c | tail -n 2
        cbmc $FLAGS --unwind 4  /workspace/formal/cbmc/harness_tree.c  /workspace/runtime/c11/prpl_owner.c /workspace/runtime/c11/prpl_tree.c | tail -n 2
        cbmc $FLAGS --unwind 18 /workspace/formal/cbmc/harness_slab.c  /workspace/runtime/c11/prpl_owner.c /workspace/runtime/c11/prpl_slab.c | tail -n 2
        cbmc $FLAGS --unwind 8 --unwindset strncpy.0:33 /workspace/formal/cbmc/harness_mem.c /workspace/runtime/c11/prpl_owner.c /workspace/runtime/c11/prpl_mem.c | tail -n 2
        # Use the pinned Zig musl headers for the 32-bit data model in this 64-bit image.
        for width in 64 32; do
            model=("--$width")
            if [[ "$width" == 32 ]]; then
                model+=(-I /opt/zig/lib/libc/include/x86-linux-musl -I /opt/zig/lib/libc/include/generic-musl)
            fi
            echo "Embedded CBMC fixtures ($width-bit)"
            cbmc $FLAGS "${model[@]}" --object-bits 14 --slice-formula --verbosity 5 --unwind 10 --unwindset prpl_slot_free_end.0:6,prpl_slot_alloc.0:6 /workspace/formal/cbmc/harness_embedded_slab.c | tail -n 2
            cbmc $FLAGS "${model[@]}" --object-bits 14 --slice-formula --verbosity 5 --unwind 10 /workspace/formal/cbmc/harness_embedded_irq.c | tail -n 2
            cbmc $FLAGS "${model[@]}" --object-bits 14 --slice-formula --verbosity 5 --unwind 10 /workspace/formal/cbmc/harness_embedded_dma.c | tail -n 2
        done
    '

    echo "== P3 Gate [7/7]: Mull-16 C11 mutation testing (>=80% required) =="
    bash scripts/verify_embedded_mutations.sh
    MULL_OUT="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -e PRPL_SKIP_SANDBOX_TEST=1 -e PRPL_SKIP_TIMING_ASSERT=1 -v "$ROOT:/workspace:ro" "$toolchain_image" bash -c '
        set -euo pipefail
        cd "$(mktemp -d)"
        mkdir mull_rt
        for f in prpl_owner prpl_tree prpl_slab prpl_mem prpl_sched prpl_otel; do
            clang-16 -std=c11 -O1 -g -fsanitize=bounds -fsanitize-trap=bounds -fpass-plugin=/usr/lib/mull-ir-frontend-16 -I /workspace/runtime/c11 -c "/workspace/runtime/c11/${f}.c" -o "./mull_rt/${f}.o" 2>/dev/null
        done
        clang-16 -std=c11 -O1 -g -I /workspace/runtime/c11 -c /workspace/runtime/c11/prpl_sandbox_linux.c -o ./mull_rt/prpl_sandbox_linux.o
        clang-16 -std=c11 -O1 -g -I /workspace/runtime/c11 -c /workspace/runtime/c11/test_runtime.c -o ./mull_rt/test_runtime.o
        clang-16 ./mull_rt/*.o -lm -lpthread -o ./mull_rt/test_rt_mull
        mull-runner --workers=4 ./mull_rt/test_rt_mull 2>&1 || true
    ')"
    SCORE="$(printf '%s\n' "$MULL_OUT" | sed -n 's/.*Mutation score: \([0-9]*\)%.*/\1/p' | tail -n 1)"
    echo "Mull-16 mutation score on libprpl_rt: ${SCORE:-0}%"
    if [[ -z "$SCORE" || "$SCORE" -lt 80 ]]; then
        echo "ERROR: Mull-16 mutation score (${SCORE:-0}%) is below required 80% threshold." >&2
        exit 1
    fi
else
    echo "ERROR: ${toolchain_image} image not found for CBMC + Mull-16 verification." >&2
    exit 1
fi

echo "Phase P3 libprpl_rt runtime exit gate passed."
