#!/usr/bin/env bash
# Shared by packaging and local delivery checks. ROOT is the repository root.
export SOURCE_DATE_EPOCH=1704067200 TZ=UTC
export CMAKE_BUILD_PARALLEL_LEVEL="$(nproc 2>/dev/null || echo 4)"
export ARFLAGS=crD

build_clean_release() {
  local tdir="$1"
  CARGO_TARGET_DIR="$tdir" \
  RUSTFLAGS="--remap-path-prefix=${HOME}=/home --remap-path-prefix=${ROOT}=/src --remap-path-prefix=${tdir}=/target -C codegen-units=1 -C link-arg=-Wl,--build-id=none" \
  CXXFLAGS="-ffile-prefix-map=${tdir}=/target -ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -frandom-seed=prpl" \
  CFLAGS="-ffile-prefix-map=${tdir}=/target -ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -frandom-seed=prpl" \
    cargo build --release --locked -q -p prpl-cli
}
