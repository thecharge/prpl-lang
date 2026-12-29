#!/usr/bin/env bash
# Task 10.2 verification gate:
# 1. Compiles PRPL programs with `prpl build --profile embedded` for ARM Cortex-M4 & RISC-V 32
# 2. Audits `nm -u` confirming zero OS syscalls, libc heap, or thread references
# 3. Runs Linux user-mode ARM, RV32 and RV64 harnesses under QEMU, checking VM output and
#    live static ring-buffer telemetry + fixed_slab bounds.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
toolchain_image="$(docker/toolchain-image)"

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

# 1. Build bare-metal ARM Cortex-M4 and RISC-V 32 IMAC objects via CLI (runs nm -u audit + emits .h)
"$PRPL_BIN" build --profile embedded --arch cortex-m4 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_arm_cm4.o"
"$PRPL_BIN" build --profile embedded --arch riscv32 --slab-bytes 16384 "$TMP_DIR/mcu_sensor.prpl" -o "$TMP_DIR/mcu_rv32.o"
test -f "$TMP_DIR/mcu_arm_cm4.h"
test -f "$TMP_DIR/mcu_rv32.h"

# Verify negative subset rejection (std/http + read + cap must fail closed)
cat > "$TMP_DIR/bad_embedded.prpl" <<'PRPL'
use `std/http`
let r = http.get(`https://example.invalid`) or exit `net`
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

# 2. Check the backend, then run Linux user-mode builds of the freestanding C.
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

# User-mode QEMU runs the generated C with Linux harnesses, separately from the bare ELF links.
check_user_mode() {
    local program="$1" slab="$2" label="$3" expected="${4:-0}" arch target emulator
    local work="$TMP_DIR/$label"
    local harness="$TMP_DIR/qemu_harness.c" vm_rc=0 target_rc=0
    mkdir "$work"
    "$PRPL_BIN" build --profile embedded --emit-c --slab-bytes "$slab" "$program" > "$work/program.c"
    "$PRPL_BIN" run --vm "$program" > "$work/vm.out" 2> "$work/vm.err" || vm_rc=$?
    if [[ $vm_rc != "$expected" ]]; then
        cat "$work/vm.err" >&2
        echo "$label: expected exit $expected, VM returned $vm_rc" >&2
        exit 1
    fi
    if [[ $expected == 0 ]]; then
        test -s "$work/vm.out"
    else
        harness="$ROOT_DIR/tests/hooks/engine_embedded.c"
        sed -n 's|^// fault: ||p' "$program" > "$work/expected.err"
        test -s "$work/expected.err"
        cmp "$work/expected.err" "$work/vm.err"
    fi
    for arch in arm riscv32 riscv64; do
        case "$arch" in
            arm) target=arm-linux-musleabihf ;;
            riscv32) target=riscv32-linux-musl ;;
            riscv64) target=riscv64-linux-musl ;;
        esac
        emulator="qemu-$arch-static"
        zig cc -target "$target" -std=c11 -Os -ffreestanding -fno-builtin -Wall -Wextra \
            -Wno-unused-function -Werror -c "$work/program.c" -o "$work/$arch.o"
        zig cc -target "$target" -static -I "$ROOT_DIR/crates/prpl-backend-c11/c_src" \
            "$work/$arch.o" "$harness" -o "$work/$arch"
        chmod 0755 "$work/$arch"
        target_rc=0
        docker run --rm --network none --pull never --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" \
            -v "$work:/replay:ro" "$toolchain_image" "$emulator" "/replay/$arch" \
            > "$work/$arch.out" 2> "$work/$arch.err" || target_rc=$?
        if [[ $target_rc != "$expected" ]]; then
            cat "$work/$arch.err" >&2
            echo "$label on $target: expected exit $expected, received $target_rc" >&2
            exit 1
        fi
        cmp "$work/vm.out" "$work/$arch.out"
        cmp "$work/vm.err" "$work/$arch.err"
        echo "PASS: $label, QEMU user mode $target matched VM bytes. No board boot."
        sha256sum "$work/vm.out" "$work/$arch.out" "$work/vm.err" "$work/$arch.err"
    done
}

check_user_mode "$TMP_DIR/mcu_sensor.prpl" 16384 sensor
check_user_mode "$ROOT_DIR/tests/wasm/nested_validation.prpl" 131072 nested_validation
check_user_mode "$ROOT_DIR/tests/wasm/reduction_fault.prpl" 131072 reduction_fault 2
check_user_mode "$ROOT_DIR/examples/embedded_mcu/peripheral_loop/main.prpl" 32768 peripheral_loop
check_user_mode "$ROOT_DIR/examples/embedded_mcu/register_probe/main.prpl" 32768 register_probe
check_user_mode "$ROOT_DIR/examples/embedded_mcu/signal_loop/main.prpl" 32768 signal_loop
check_user_mode "$ROOT_DIR/examples/embedded_mcu/hid_input/main.prpl" 32768 hid_input
check_user_mode "$ROOT_DIR/examples/embedded_mcu/serial_capture/main.prpl" 16384 serial_capture
check_user_mode "$ROOT_DIR/examples/embedded_mcu/usb_composite/main.prpl" 16384 usb_composite
echo "Task 10.2 bare ELF links and QEMU user-mode checks passed."
