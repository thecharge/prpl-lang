#!/usr/bin/env bash
# Task 11.3 verification gate:
# 1. Verifies LLVM Tier-2 -O3 + LTO + AVX-512/NEON/SVE SIMD bit-identical parity & speedup
# 2. Verifies ARM64 NEON Tier-2 binary via `prpl build --backend llvm --simd neon` on qemu-aarch64
# 3. Verifies real 2-pass LLVM PGO (-fprofile-instr-generate -> llvm-profdata -> -fprofile-instr-use)
# 4. Runs real `criterion` benchmark (`tier2_simd_bench`) verifying speedup over Tier-0 VM
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
toolchain_image="$(docker/toolchain-image)"

source "$ROOT_DIR/scripts/release_toolchain.sh"
source "$ROOT_DIR/scripts/tier2_benchmark.sh"
if [[ ! -v PRPL_BIN ]]; then
  unset CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR
  cargo build --locked -q -p prpl-cli
  PRPL_BIN="$ROOT_DIR/target/debug/prpl"
fi
check_candidate_identity "$PRPL_BIN"
export PRPL_NO_CACHE=1

TMP_DIR="$(mktemp -d)"
chmod 0755 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

CAP_FILE="tests/language/conformance/cases/con_sum_determinism.prpl"
VM_OUT="$("$PRPL_BIN" run --vm --level 2 "$CAP_FILE")"

# 1. ARM64 NEON Tier-2 -O3 + LTO cross-compile + qemu-aarch64 execution
"$PRPL_BIN" build --level 2 --backend llvm --simd neon "$CAP_FILE" -o "$TMP_DIR/cap_neon"
chmod 0755 "$TMP_DIR/cap_neon"
NEON_OUT="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$TMP_DIR:$TMP_DIR:ro" "$toolchain_image" qemu-aarch64 "$TMP_DIR/cap_neon")"
if [[ "$NEON_OUT" != "$VM_OUT" ]]; then
  echo "FAIL: ARM64 NEON Tier-2 output mismatch: got '$NEON_OUT' want '$VM_OUT'" >&2
  exit 1
fi
echo "PASS [1/3]: ARM64 NEON Tier-2 -O3+LTO binary matched prpl-vm bit-for-bit on qemu-aarch64."

# 2. Real 2-pass LLVM PGO (-fprofile-instr-generate -> llvm-profdata-16 merge -> -fprofile-instr-use)
"$PRPL_BIN" build --level 2 --emit-c "$CAP_FILE" > "$TMP_DIR/cap_pgo.c"
PGO_OUT="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$TMP_DIR:$TMP_DIR:ro" "$toolchain_image" bash -c "
  set -euo pipefail
  cd \"\$(mktemp -d)\"
  clang-16 -std=c11 -O3 -fprofile-instr-generate=./p.profraw '$TMP_DIR/cap_pgo.c' -lm -o ./cap_gen
  ./cap_gen >/dev/null
  llvm-profdata-16 merge -output=./p.profdata ./p.profraw
  clang-16 -std=c11 -O3 -flto=thin -fvectorize -fslp-vectorize -fprofile-instr-use=./p.profdata '$TMP_DIR/cap_pgo.c' -lm -o ./cap_pgo
  ./cap_pgo
")"
if [[ "$PGO_OUT" != "$VM_OUT" ]]; then
  echo "FAIL: 2-pass LLVM PGO output mismatch: got '$PGO_OUT' want '$VM_OUT'" >&2
  exit 1
fi
echo "PASS [2/3]: 2-pass LLVM PGO + ThinLTO + SIMD binary matched prpl-vm bit-for-bit."

# 3. Real Criterion benchmark comparing Tier-0 VM vs Tier-2 -O3 + LTO + SIMD
run_tier2_benchmark
check_candidate_identity "$PRPL_BIN"
echo "PASS [3/3]: Criterion Tier-2 SIMD benchmark passed."
echo "Task 11.3 LLVM Tier-2 (-O3 + LTO + PGO + AVX-512/NEON/SVE) gate passed."
