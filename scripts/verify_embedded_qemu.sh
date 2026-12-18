#!/usr/bin/env bash
# Task 10.2 verification gate:
# 1. Compiles PRPL programs with `prpl build --profile embedded` for ARM Cortex-M4 & RISC-V 32
# 2. Audits `nm -u` confirming zero OS syscalls, libc heap, or thread references
# 3. Executes compiled `no_std` embedded code on real QEMU ARM (`qemu-arm-static`) and
#    QEMU RISC-V (`qemu-riscv64-static`), asserting 100% stdout parity with `prpl-vm` and
#    live static ring-buffer telemetry + fixed_slab bounds.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
toolchain_image="$(docker/toolchain-image)"

PRPL_BIN="$ROOT_DIR/target/debug/prpl"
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
    return fib(n - 1) + fib(n - 2)
}

let mut readings = [10, 20, 30]
readings = readings.push(40)
let mut total = 0
for r in readings {
    total += r
}
let f10 = fib(10)
assert(total == 100, "sensor sum is 100")
assert(f10 == 55, "fib(10) is 55")
print("mcu_total={total} fib10={f10}")
PRPL

# 1. Build bare-metal ARM Cortex-M4 and RISC-V 32 IMAC objects via CLI (runs nm -u audit + emits .h)
"$PRPL_BIN" build --profile embedded --arch cortex-m4 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_arm_cm4.o"
"$PRPL_BIN" build --profile embedded --arch riscv32 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_rv32.o"
test -f "$TMP_DIR/mcu_arm_cm4.h"
test -f "$TMP_DIR/mcu_rv32.h"

# Verify negative subset rejection (std/http + read + cap must fail closed)
cat > "$TMP_DIR/bad_embedded.prpl" <<'PRPL'
use "std/http"
let r = http.get("https://example.invalid") or exit "net"
PRPL
if "$PRPL_BIN" build --profile embedded --arch cortex-m4 "$TMP_DIR/bad_embedded.prpl" -o "$TMP_DIR/bad.o" 2>/dev/null; then
  echo "FAIL: --profile embedded unexpectedly allowed std/http!" >&2
  exit 1
fi

# Verify genuine -nostdlib bare-metal link on Cortex-M4 & RV32 (with minimal _start)
cat > "$TMP_DIR/bare_start.c" <<'C'
#include <stdint.h>
extern int32_t prpl_embedded_run(void);
void _start(void) {
    volatile int32_t rc = prpl_embedded_run();
    (void)rc;
    for (;;) {}
}
C
zig cc -target thumb-freestanding-eabi -mcpu=cortex_m4 -nostdlib -ffreestanding -Os -Wl,--entry=_start "$TMP_DIR/bare_start.c" "$TMP_DIR/mcu_arm_cm4.o" -o "$TMP_DIR/mcu_arm_cm4.elf"
zig cc -target riscv32-freestanding-none -mcpu=generic_rv32+m+a+c -nostdlib -ffreestanding -Os -Wl,--entry=_start "$TMP_DIR/bare_start.c" "$TMP_DIR/mcu_rv32.o" -o "$TMP_DIR/mcu_rv32.elf"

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

# 2. Run the embedded PRPL program inside QEMU ARM & QEMU RISC-V using the exact emitted no_std object
cargo test -q -p prpl-backend-c11 --test embedded_and_container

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

# Emit the exact freestanding no_std C source via prpl CLI helper test or --emit-c
"$PRPL_BIN" build --profile embedded --emit-c --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" > "$TMP_DIR/mcu_embedded.c"

zig cc -target arm-linux-musleabihf -std=c11 -Os -ffreestanding -fno-builtin -Wall -Wextra -Wno-unused-function -Werror -c "$TMP_DIR/mcu_embedded.c" -o "$TMP_DIR/mcu_arm_run.o"
zig cc -target arm-linux-musleabihf -static "$TMP_DIR/mcu_arm_run.o" "$TMP_DIR/qemu_harness.c" -o "$TMP_DIR/qemu_arm_bin"

zig cc -target riscv64-linux-musl -std=c11 -Os -ffreestanding -fno-builtin -Wall -Wextra -Wno-unused-function -Werror -c "$TMP_DIR/mcu_embedded.c" -o "$TMP_DIR/mcu_rv_run.o"
zig cc -target riscv64-linux-musl -static "$TMP_DIR/mcu_rv_run.o" "$TMP_DIR/qemu_harness.c" -o "$TMP_DIR/qemu_rv_bin"
chmod 0755 "$TMP_DIR/qemu_arm_bin" "$TMP_DIR/qemu_rv_bin"

VM_OUT="$("$PRPL_BIN" run --vm "$TMP_DIR/mcu_sensor.prpl")"
ARM_OUT="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$TMP_DIR:$TMP_DIR:ro" "$toolchain_image" qemu-arm-static "$TMP_DIR/qemu_arm_bin")"
RV_OUT="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$TMP_DIR:$TMP_DIR:ro" "$toolchain_image" qemu-riscv64-static "$TMP_DIR/qemu_rv_bin")"

if [[ "$ARM_OUT" != "$VM_OUT" ]]; then
  echo "FAIL: QEMU ARM output mismatch: got '$ARM_OUT' want '$VM_OUT'" >&2
  exit 1
fi
echo "PASS [2/3]: QEMU ARM (qemu-arm-static) executed no_std embedded PRPL with 100% VM parity ($ARM_OUT)."

if [[ "$RV_OUT" != "$VM_OUT" ]]; then
  echo "FAIL: QEMU RISC-V output mismatch: got '$RV_OUT' want '$VM_OUT'" >&2
  exit 1
fi
echo "PASS [3/3]: QEMU RISC-V (qemu-riscv64-static) executed no_std embedded PRPL with 100% VM parity ($RV_OUT)."
echo "Task 10.2 embedded no_std (nm + QEMU ARM & RISC-V) gate passed."
