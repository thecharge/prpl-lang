#!/usr/bin/env bash
set -euo pipefail

echo "== PRPL Deep-Assurance Toolchain Manifest =="
echo "Pinned targets: zig=0.14.0 z3=4.13.4 cvc5=1.5.0 carcara=7043482e alive2=v19.0 wasmtime=29.0.1 mull=0.35.0 quint=0.22.4"

IN_CONTAINER=0
if [ -f /.dockerenv ]; then
  IN_CONTAINER=1
fi

MISSING_REQUIRED=0

check_tool() {
  local required="$1"
  local name="$2"
  shift 2
  if command -v "$name" >/dev/null 2>&1; then
    local ver
    ver=$("$name" "$@" 2>&1 | head -n 1 || true)
    printf "  [ok]      %-16s %s\n" "$name" "$ver"
  else
    if [ "$IN_CONTAINER" -eq 1 ] && [ "$required" = "req" ]; then
      printf "  [MISSING] %-16s REQUIRED inside ci-toolchain container!\n" "$name" >&2
      MISSING_REQUIRED=1
    else
      printf "  [absent]  %-16s (available inside docker/ci-toolchain.Dockerfile)\n" "$name"
    fi
  fi
}

check_tool opt rustc --version
check_tool opt cargo --version
check_tool req zig version
check_tool req clang --version
check_tool req python3 --version
check_tool opt vale --version
check_tool opt gitleaks version
check_tool req z3 --version
check_tool req cvc5 --version
check_tool req carcara --version
check_tool req cbmc --version
check_tool req mull-runner --version
check_tool req quint --version
check_tool req wasmtime --version
check_tool req qemu-aarch64 --version
check_tool req qemu-riscv64 --version
if command -v vulkaninfo >/dev/null 2>&1; then
  vk_ver=$(vulkaninfo --summary 2>&1 | grep -m 1 -E "deviceName|Vulkan Instance Version|llvmpipe" | xargs || true)
  if [ -z "$vk_ver" ]; then
    vk_ver="vulkaninfo + Lavapipe ICD installed"
  fi
  printf "  [ok]      %-16s %s\n" "vulkaninfo" "$vk_ver"
elif [ "$IN_CONTAINER" -eq 1 ]; then
  printf "  [MISSING] %-16s REQUIRED inside ci-toolchain container!\n" "vulkaninfo" >&2
  MISSING_REQUIRED=1
else
  printf "  [absent]  %-16s (available inside docker/ci-toolchain.Dockerfile)\n" "vulkaninfo"
fi
check_tool req alive --version

if [ "$IN_CONTAINER" -eq 1 ]; then
  if [ -d /var/lib/apt/lists ] && [ -n "$(ls -A /var/lib/apt/lists 2>/dev/null || true)" ]; then
    echo "ERROR: leftover apt cache layers found inside container." >&2
    exit 1
  fi
  if [ -n "$(ls -A /tmp 2>/dev/null || true)" ]; then
    echo "ERROR: leftover /tmp cache files found inside container." >&2
    exit 1
  fi
  if [ "$MISSING_REQUIRED" -ne 0 ]; then
    echo "ERROR: one or more required pinned toolchain binaries are missing." >&2
    exit 1
  fi
fi

echo "Toolchain verification complete."
