#!/usr/bin/env bash
# Shared by packaging and local delivery checks. ROOT is the repository root.
source "$ROOT/scripts/release_toolchain.sh"
export SOURCE_DATE_EPOCH=1704067200 TZ=UTC

build_cargo_target() (
  local tdir="$1"
  shift
  check_release_compiler_environment || return 1
  export PATH="$(release_tool_path)"
  local ld_flags="-C link-arg=-Wl,--build-id=none"
  if [[ -x "$HOME/.local/bin/mold" ]]; then
    ld_flags="-C link-arg=-fuse-ld=$HOME/.local/bin/mold -C link-arg=-Wl,--build-id=none"
  fi
  # cc-rs supplies the operation (cq or s). Only pass the deterministic modifier.
  run_release_compiler ARFLAGS=-D CMAKE_BUILD_PARALLEL_LEVEL="$(nproc 2>/dev/null || echo 4)" \
  RUSTC="$(type -P rustc)" RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER="" \
  CARGO_TARGET_DIR="$tdir" \
  RUSTFLAGS="--remap-path-prefix=${HOME}=/home --remap-path-prefix=${ROOT}=/src --remap-path-prefix=${tdir}=/target -C codegen-units=1 ${ld_flags}" \
  CXXFLAGS="-ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -frandom-seed=prpl" \
  CFLAGS="-frandom-seed=prpl" \
    cargo build --release --locked -q "$@"
)

build_native_dependency() {
  build_cargo_target "$1" -p z3-sys
}

build_clean_release() (
  local native host config
  native="$(python3 -B "$ROOT/scripts/native_dependency.py" verify)" || return 1
  host="$(rustc -vV | sed -n 's/^host: //p')"
  config="target.$host.z3"
  build_cargo_target "$1" -p prpl-cli --config "$config.rustc-link-search=[\"native=$native\"]" \
    --config "$config.rustc-link-lib=[\"static=z3\",\"stdc++\"]" || return 1
  python3 -B "$ROOT/scripts/native_dependency.py" verify >/dev/null
)
