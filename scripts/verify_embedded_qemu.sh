#!/usr/bin/env bash
# Task 10.2 verification gate:
# 1. Compiles PRPL programs with `prpl build --profile embedded` for ARM Cortex-M4 & RISC-V 32
# 2. Audits `nm -u` confirming zero OS syscalls, libc heap, or thread references
# 3. Runs Linux user-mode ARM, RV32 and RV64 harnesses under QEMU (single batched container),
#    checking VM output and live static ring-buffer telemetry + fixed_slab bounds.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
toolchain_image="$(docker/toolchain-image)"
release_label="io.prpl.release=${PRPL_RELEASE_ID:-standalone}"

PRPL_BIN="${PRPL_BIN:-$ROOT_DIR/target/debug/prpl}"
if [[ ! -x "$PRPL_BIN" ]]; then
  cargo build -q -p prpl-cli
fi

TMP_DIR="$(mktemp -d)"
chmod 0755 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

cat > "$TMP_DIR/mcu_sensor.prpl" <<'PRPL'
fn fib(n: int): int {
    if n <= 1 {
        return n
    }
    let mut a = 0
    let mut b = 1
    for _ in 2..=n {
        let next = a + b
        a = b
        b = next
    }
    return b
}

let mut readings = [10, 20, 30]
readings = readings.push(40)
let mut total = 0
for r in readings {
    total += r
}
let f10 = fib(10)
assert(total == 100, `sensor sum is 100`)
assert(f10 == 55, `fib(10) is 55`)
print(`mcu_total={total} fib10={f10}`)
PRPL

cat > "$TMP_DIR/bad_embedded.prpl" <<'PRPL'
use `std/http`
let r = http.get(`https://example.invalid`) or exit `net`
PRPL

cat > "$TMP_DIR/bare_start.c" <<'C'
#include <stdint.h>
extern int32_t prpl_embedded_run(void);
void _start(void) {
    volatile int32_t rc = prpl_embedded_run();
    (void)rc;
    for (;;) {}
}
C

# Run backend unit/integration test concurrently with bare-metal + QEMU build/replay stages.
cargo test -q -p prpl-backend-c11 --test embedded_and_container >"$TMP_DIR/cargo_test.log" 2>&1 &
pid_cargo_test=$!

# 1. Build bare-metal ARM Cortex-M4 and RISC-V 32 IMAC objects + negative subset rejection in parallel.
"$PRPL_BIN" build --profile embedded --arch cortex-m4 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_arm_cm4.o" &
p_bm1=$!
"$PRPL_BIN" build --profile embedded --arch riscv32 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_rv32.o" &
p_bm2=$!
(
  if "$PRPL_BIN" build --profile embedded --arch cortex-m4 "$TMP_DIR/bad_embedded.prpl" -o "$TMP_DIR/bad.o" 2>/dev/null; then
    echo "FAIL: --profile embedded unexpectedly allowed std/http!" >&2
    exit 1
  fi
) &
p_bm_neg=$!
wait_all() {
  local rc=0
  local pid
  for pid in "$@"; do
    wait "$pid" || rc=1
  done
  return "$rc"
}

wait_all "$p_bm1" "$p_bm2" "$p_bm_neg"
test -f "$TMP_DIR/mcu_arm_cm4.h"
test -f "$TMP_DIR/mcu_rv32.h"

# Verify genuine -nostdlib bare-metal link on Cortex-M4 & RV32 (with minimal _start)
zig cc -target thumb-freestanding-eabi -mcpu=cortex_m4 -nostdlib -ffreestanding -Os -Wl,--entry=_start "$TMP_DIR/bare_start.c" "$TMP_DIR/mcu_arm_cm4.o" -o "$TMP_DIR/mcu_arm_cm4.elf" &
p_elf1=$!
zig cc -target riscv32-freestanding-none -mcpu=generic_rv32+m+a+c -nostdlib -ffreestanding -Os -Wl,--entry=_start "$TMP_DIR/bare_start.c" "$TMP_DIR/mcu_rv32.o" -o "$TMP_DIR/mcu_rv32.elf" &
p_elf2=$!
wait_all "$p_elf1" "$p_elf2"

# Verify ELF machine headers and zero forbidden undefined symbols independently
readelf -h "$TMP_DIR/mcu_arm_cm4.elf" | grep -q "Machine:.*ARM"
readelf -h "$TMP_DIR/mcu_rv32.elf" | grep -q "Machine:.*RISC-V"
for obj in "$TMP_DIR/mcu_arm_cm4.o" "$TMP_DIR/mcu_rv32.o"; do
  if nm -u "$obj" | grep -Eq '\b(malloc|calloc|realloc|free|open|read|write|socket|pthread_create|syscall|printf|fprintf|exit|abort|__errno_location)\b'; then
    echo "FAIL: forbidden OS/libc symbol found in $obj" >&2
    nm -u "$obj" >&2
    exit 1
  fi
done
echo "PASS [1/3]: Bare-metal ARM Cortex-M4 & RISC-V 32 -nostdlib ELF link + 0 OS syscalls + negative subset verified."

cat > "$TMP_DIR/qemu_harness.c" <<'C'
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
typedef struct { uint32_t span_id; uint32_t seq; uint32_t slab_used; } prpl_ring_event_t;
extern int32_t prpl_embedded_run(void);
extern const char *prpl_emb_stdout_ptr(void);
extern uint32_t prpl_emb_stdout_len(void);
extern uint32_t prpl_telemetry_count(void);
extern bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out);
extern size_t prpl_slab_used_bytes(void);
extern size_t prpl_slab_cap_bytes(void);

int main(void) {
    for (int iter = 0; iter < 2; ++iter) {
        int32_t rc = prpl_embedded_run();
        if (rc != 0) {
            fprintf(stderr, "prpl_embedded_run iter %d failed with rc=%d\n", iter, rc);
            return 1;
        }
        prpl_ring_event_t ev;
        uint32_t tcnt = prpl_telemetry_count();
        size_t used = prpl_slab_used_bytes();
        size_t cap = prpl_slab_cap_bytes();
        if (tcnt < 2u || !prpl_telemetry_read(0u, &ev) || ev.span_id != 1u || used > cap) {
            fprintf(stderr, "telemetry/slab invariant failed: tcnt=%u used=%zu cap=%zu\n", tcnt, used, cap);
            return 2;
        }
    }
    fwrite(prpl_emb_stdout_ptr(), 1, prpl_emb_stdout_len(), stdout);
    return 0;
}
C

# 3a. Emit freestanding C and VM oracle outputs for all 9 programs in parallel.
CASES_FILE="$TMP_DIR/cases.tsv"
cat > "$CASES_FILE" <<EOF
$TMP_DIR/mcu_sensor.prpl	16384	sensor	0
$ROOT_DIR/tests/wasm/nested_validation.prpl	131072	nested_validation	0
$ROOT_DIR/tests/wasm/reduction_fault.prpl	131072	reduction_fault	2
$ROOT_DIR/examples/embedded_mcu/peripheral_loop/main.prpl	32768	peripheral_loop	0
$ROOT_DIR/examples/embedded_mcu/register_probe/main.prpl	32768	register_probe	0
$ROOT_DIR/examples/embedded_mcu/signal_loop/main.prpl	32768	signal_loop	0
$ROOT_DIR/examples/embedded_mcu/hid_input/main.prpl	32768	hid_input	0
$ROOT_DIR/examples/embedded_mcu/serial_capture/main.prpl	16384	serial_capture	0
$ROOT_DIR/examples/embedded_mcu/usb_composite/main.prpl	16384	usb_composite	0
EOF

export PRPL_BIN TMP_DIR ROOT_DIR

xargs -P 6 -d '\n' -I {} bash -c '
  set -euo pipefail
  IFS=$'\''\t'\'' read -r program slab label expected <<< "$1"
  work="$TMP_DIR/$label"
  mkdir -p "$work"
  "$PRPL_BIN" build --profile embedded --emit-c --slab-bytes "$slab" "$program" > "$work/program.c"
  vm_rc=0
  "$PRPL_BIN" run --vm "$program" > "$work/vm.out" 2> "$work/vm.err" || vm_rc=$?
  if [[ "$vm_rc" != "$expected" ]]; then
    cat "$work/vm.err" >&2
    echo "$label: expected exit $expected, VM returned $vm_rc" >&2
    exit 1
  fi
  if [[ "$expected" == "0" ]]; then
    test -s "$work/vm.out"
  else
    sed -n "s|^// fault: ||p" "$program" > "$work/expected.err"
    test -s "$work/expected.err"
    cmp "$work/expected.err" "$work/vm.err"
  fi
' _ {} < "$CASES_FILE"

# 3b. Cross-compile all 27 (program x arch) user-mode binaries in parallel with zig cc (xargs -P 6).
BUILD_JOBS="$TMP_DIR/build_jobs.tsv"
: > "$BUILD_JOBS"
while IFS=$'\t' read -r _program _slab label expected; do
  harness="$TMP_DIR/qemu_harness.c"
  if [[ "$expected" != "0" ]]; then
    harness="$ROOT_DIR/tests/hooks/engine_embedded.c"
  fi
  for spec in "arm:arm-linux-musleabihf" "riscv32:riscv32-linux-musl" "riscv64:riscv64-linux-musl"; do
    arch="${spec%%:*}"
    target="${spec#*:}"
    printf '%s\t%s\t%s\t%s\t%s\n' "$label" "$arch" "$target" "$harness" "$expected" >> "$BUILD_JOBS"
  done
done < "$CASES_FILE"

xargs -P 6 -d '\n' -I {} bash -c '
  set -euo pipefail
  IFS=$'\''\t'\'' read -r label arch target harness _expected <<< "$1"
  work="$TMP_DIR/$label"
  zig cc -target "$target" -std=c11 -Os -ffreestanding -fno-builtin -Wall -Wextra \
    -Wno-unused-function -Werror -c "$work/program.c" -o "$work/$arch.o"
  zig cc -target "$target" -static -I "$ROOT_DIR/crates/prpl-backend-c11/c_src" \
    "$work/$arch.o" "$harness" -o "$work/$arch"
  chmod 0755 "$work/$arch"
' _ {} < "$BUILD_JOBS"

# 3c. Execute all 27 QEMU user-mode binaries inside 1 single Docker container in parallel.
cat > "$TMP_DIR/run_qemu.py" <<'PY'
import hashlib
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

jobs = []
for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    label, arch, target, _harness, expected = line.split("\t")
    jobs.append((label, arch, target, int(expected)))
assert len(jobs) == 27, f"Expected 27 QEMU jobs, got {len(jobs)}"


def run_one(job: tuple[str, str, str, int]) -> tuple[bool, str]:
    label, arch, target, expected = job
    work = Path("/replay") / label
    emulator = f"qemu-{arch}-static"
    proc = subprocess.run([emulator, str(work / arch)], capture_output=True, check=False)
    if proc.returncode != expected:
        err_text = proc.stderr.decode("utf-8", errors="replace")
        return False, f"{err_text}{label} on {target}: expected exit {expected}, received {proc.returncode}"
    vm_out = (work / "vm.out").read_bytes()
    vm_err = (work / "vm.err").read_bytes()
    if proc.stdout != vm_out:
        return False, f"{label} on {target}: stdout mismatch vs VM"
    if proc.stderr != vm_err:
        return False, f"{label} on {target}: stderr mismatch vs VM"
    h_out = hashlib.sha256(vm_out).hexdigest()
    h_err = hashlib.sha256(vm_err).hexdigest()
    lines = [
        f"PASS: {label}, QEMU user mode {target} matched VM bytes. No board boot.",
        f"{h_out}  {label}/vm.out",
        f"{h_out}  {label}/{arch}.out",
        f"{h_err}  {label}/vm.err",
        f"{h_err}  {label}/{arch}.err",
    ]
    return True, "\n".join(lines)


workers = min(8, os.cpu_count() or 1, len(jobs))
with ThreadPoolExecutor(max_workers=workers) as pool:
    results = list(pool.map(run_one, jobs))

failed = False
for ok, msg in results:
    if ok:
        print(msg)
    else:
        print(msg, file=sys.stderr)
        failed = True

if failed:
    sys.exit(1)
PY

docker run --rm --network none --pull never --label "$release_label" \
  -v "$TMP_DIR:/replay:ro" "$toolchain_image" \
  python3 /replay/run_qemu.py /replay/build_jobs.tsv

cargo_rc=0
wait "$pid_cargo_test" || cargo_rc=$?
cat "$TMP_DIR/cargo_test.log"
if (( cargo_rc != 0 )); then
  exit "$cargo_rc"
fi

echo "Task 10.2 bare ELF links and QEMU user-mode checks passed."
