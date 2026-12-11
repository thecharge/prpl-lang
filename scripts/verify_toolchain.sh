#!/usr/bin/env bash
set -euo pipefail

echo "== PRPL Deep-Assurance Toolchain Manifest =="
echo "Pinned targets: zig=0.14.0 z3=4.13.4 cvc5=1.2.0 carcara=1.1.0 wasmtime=29.0.1 quint=0.22.4"

check_tool() {
  local name="$1"
  shift
  if command -v "$name" >/dev/null 2>&1; then
    local ver
    ver=$("$name" "$@" 2>&1 | head -n 1 || true)
    printf "  [ok]      %-14s %s\n" "$name" "$ver"
  else
    printf "  [absent]  %-14s (available inside docker/ci-toolchain.Dockerfile)\n" "$name"
  fi
}

check_tool rustc --version
check_tool cargo --version
check_tool zig version
check_tool clang --version
check_tool python3 --version
check_tool vale --version
check_tool gitleaks version
check_tool z3 --version
check_tool cvc5 --version
check_tool carcara --version
check_tool cbmc --version
check_tool mull-runner --version
check_tool alive-tv --version
check_tool quint --version
check_tool wasmtime --version
check_tool qemu-aarch64 --version

if [ -d /var/lib/apt/lists ] && [ -n "$(ls -A /var/lib/apt/lists 2>/dev/null || true)" ] && [ -f /.dockerenv ]; then
  echo "ERROR: leftover apt cache layers found inside container." >&2
  exit 1
fi
echo "Toolchain verification complete."
