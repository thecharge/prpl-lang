#!/usr/bin/env bash
# Shared by packaging and local delivery checks. ROOT is the repository root.
source "$ROOT/scripts/release_toolchain.sh"
export SOURCE_DATE_EPOCH=1704067200 TZ=UTC

build_cargo_target() (
  local tdir="$1"
  shift
  check_release_compiler_environment || return 1
  export PATH="$(release_tool_path)"
  # cc-rs supplies the operation (cq or s). Only pass the deterministic modifier.
  local jobs="${CARGO_BUILD_JOBS:-$(nproc 2>/dev/null || echo 4)}"
  local lld_flag=""
  if command -v ld.lld >/dev/null 2>&1 || command -v lld >/dev/null 2>&1; then
    lld_flag=" -C link-arg=-fuse-ld=lld"
  fi
  local sqlite_env=()
  if [[ "${LIBSQLITE3_SYS_USE_PKG_CONFIG:-0}" == "1" && -n "${SQLITE3_LIB_DIR:-}" ]]; then
    sqlite_env=(
      LIBSQLITE3_SYS_USE_PKG_CONFIG=1
      SQLITE3_LIB_DIR="$SQLITE3_LIB_DIR"
      SQLITE3_STATIC="${SQLITE3_STATIC:-1}"
    )
  fi
  run_release_compiler ARFLAGS=-D CMAKE_BUILD_PARALLEL_LEVEL="$jobs" CARGO_BUILD_JOBS="$jobs" \
  RUSTC="$(type -P rustc)" RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER="" \
  CARGO_TARGET_DIR="$tdir" \
  "${sqlite_env[@]}" \
  RUSTFLAGS="--remap-path-prefix=${HOME}=/home --remap-path-prefix=${ROOT}=/src --remap-path-prefix=${tdir}=/target -C codegen-units=4${lld_flag} -C link-arg=-Wl,--build-id=none" \
  CXXFLAGS="-ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -frandom-seed=prpl" \
  CFLAGS="-frandom-seed=prpl" \
    cargo build --release --locked -q "$@"
)

build_native_dependency() {
  LIBSQLITE3_SYS_USE_PKG_CONFIG=0 build_cargo_target "$1" -p z3-sys -p libsqlite3-sys
}

build_clean_release() (
  local native host config
  native="$(python3 -B "$ROOT/scripts/native_dependency.py" verify)" || return 1
  host="$(rustc -vV | sed -n 's/^host: //p')"
  config="target.$host.z3"
  if [[ -f "$native/libsqlite3.a" ]]; then
    export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
    export SQLITE3_LIB_DIR="$native"
    export SQLITE3_STATIC=1
  fi
  build_cargo_target "$1" -p prpl-cli --config "$config.rustc-link-search=[\"native=$native\"]" \
    --config "$config.rustc-link-lib=[\"static=z3\",\"stdc++\"]" || return 1
  python3 -B "$ROOT/scripts/native_dependency.py" verify >/dev/null
)
