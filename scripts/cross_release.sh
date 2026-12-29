#!/usr/bin/env bash
# Zero-cost local cross-compilation and release packaging helper for PRPL.
# Builds cross-compiled PRPL programs, optional host CLI cross-targets, and
# multi-arch OCI container images from a Linux host using zig cc.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-0}"

if [[ -d "$HOME/.local/bin" ]]; then
  export PATH="$HOME/.local/bin:$PATH"
fi

PRPL_BIN="${PRPL_BIN:-$ROOT_DIR/target/debug/prpl}"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/dist/cross}"
VERSION="$(tr -d ' \t\r\n' < "$ROOT_DIR/VERSION")"
TAG="${TAG:-v${VERSION}}"

ZERO_SDK_TARGETS=(
  "x86_64-linux-musl"
  "aarch64-linux-musl"
  "armv7-linux-musleabihf"
  "riscv64-linux-musl"
  "x86_64-windows-gnu"
  "aarch64-windows-gnu"
  "aarch64-macos"
  "x86_64-macos"
)

RUST_HOST_TARGETS=(
  "x86_64-unknown-linux-musl"
  "aarch64-unknown-linux-musl"
  "x86_64-unknown-linux-gnu"
)

usage() {
  cat <<'EOF'
Usage:
  scripts/cross_release.sh prpl-app <file.prpl> [--out DIR] [--tag TAG]
  scripts/cross_release.sh host-cli [--out DIR] [--tag TAG]
  scripts/cross_release.sh manifests --tag TAG --checksums FILE [--out-dir DIR]
  scripts/cross_release.sh oci [--image NAME] [--platforms LIST] [--push] [--dry-run]

Modes:
  prpl-app   Cross-compile a PRPL program for all 8 zero-SDK zig cc targets
             (Linux x86_64/ARM64/ARMv7/RISC-V64, Windows x64/ARM64, macOS ARM64/x64),
             package archives, and emit SHA256SUMS.txt.
  host-cli   Build prpl-cli release archives for installed rustup targets and
             print rustup commands for any missing targets.
  manifests  Render Homebrew, Scoop, Winget, Windows install.ps1, and Snapcraft
             manifests from a release tag and SHA256SUMS.txt.
  oci        Build a multi-arch OCI container image (default: linux/amd64,linux/arm64)
             via docker buildx.
EOF
}

require_tool() {
  local tool="$1"
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: required tool '$tool' not found in PATH" >&2
    exit 1
  fi
}

package_artifact() {
  local stage_dir="$1"
  local archive_base="$2"
  local target="$3"
  if [[ "$target" == *windows* ]]; then
    if command -v zip >/dev/null 2>&1; then
      (cd "$(dirname "$stage_dir")" && zip -q -r "${archive_base}.zip" "$(basename "$stage_dir")")
    else
      tar -czf "${archive_base}.tar.gz" -C "$(dirname "$stage_dir")" "$(basename "$stage_dir")"
    fi
  else
    tar -czf "${archive_base}.tar.gz" -C "$(dirname "$stage_dir")" "$(basename "$stage_dir")"
  fi
}

mode_prpl_app() {
  local src="${1:-}"
  if [[ -z "$src" || ! -f "$src" ]]; then
    echo "error: prpl-app requires an existing .prpl file" >&2
    usage
    exit 2
  fi
  require_tool zig
  if [[ ! -x "$PRPL_BIN" ]]; then
    echo "error: PRPL_BIN not executable at $PRPL_BIN (run: cargo build --locked -p prpl-cli)" >&2
    exit 1
  fi

  local app_name
  app_name="$(basename "$src" .prpl)"
  mkdir -p "$OUT_DIR"
  local stage_root
  stage_root="$(mktemp -d)"
  trap "rm -rf '$stage_root'" EXIT

  echo "Cross-compiling '$src' for ${#ZERO_SDK_TARGETS[@]} targets (zig $(zig version))..."
  for target in "${ZERO_SDK_TARGETS[@]}"; do
    local ext=""
    [[ "$target" == *windows* ]] && ext=".exe"
    local pkg_name="${app_name}-${TAG}-${target}"
    local stage="${stage_root}/${pkg_name}"
    mkdir -p "$stage"
    "$PRPL_BIN" build --target "$target" -o "${stage}/${app_name}${ext}" "$src"
    cp "$ROOT_DIR/LICENSE" "$stage/" 2>/dev/null || true
    package_artifact "$stage" "${OUT_DIR}/${pkg_name}" "$target"
  done

  (cd "$OUT_DIR" && sha256sum "${app_name}-${TAG}-"*.{tar.gz,zip} 2>/dev/null > SHA256SUMS.txt || true)
  echo "Wrote release artifacts and checksums to ${OUT_DIR}:"
  cat "${OUT_DIR}/SHA256SUMS.txt"
}

mode_host_cli() {
  require_tool cargo
  require_tool rustup
  mkdir -p "$OUT_DIR"
  local installed
  installed="$(rustup target list --installed)"
  local built=0
  local missing=()

  for target in "${RUST_HOST_TARGETS[@]}"; do
    if ! grep -qx "$target" <<<"$installed"; then
      missing+=("$target")
      continue
    fi
    echo "Building prpl-cli for installed rustup target ${target}..."
    cargo build --release --locked --target "$target" -p prpl-cli
    local stage_root
    stage_root="$(mktemp -d)"
    local pkg_name="prpl-${TAG}-${target}"
    mkdir -p "${stage_root}/${pkg_name}/man"
    local prpl_bin="$ROOT_DIR/target/${target}/release/prpl"
    cp "$prpl_bin" "${stage_root}/${pkg_name}/"
    if [[ -f "$ROOT_DIR/man/prpl.1" ]]; then
      cp "$ROOT_DIR/man/prpl.1" "${stage_root}/${pkg_name}/man/prpl.1"
    fi
    cp "$ROOT_DIR/LICENSE" "${stage_root}/${pkg_name}/"
    tar -czf "${OUT_DIR}/${pkg_name}.tar.gz" -C "$stage_root" "$pkg_name"
    rm -rf "$stage_root"
    built=$((built + 1))
  done

  if (( built > 0 )); then
    (cd "$OUT_DIR" && sha256sum "prpl-${TAG}-"*.tar.gz > SHA256SUMS.txt)
    echo "Wrote ${built} host CLI archive(s) to ${OUT_DIR}/SHA256SUMS.txt"
  fi
  if (( ${#missing[@]} > 0 )); then
    echo "Missing optional rustup targets (install to cross-build host prpl-cli):"
    for t in "${missing[@]}"; do
      echo "  rustup target add ${t}"
    done
  fi
}

mode_oci() {
  local image="ghcr.io/prpl-lang/prpl:${TAG}"
  local platforms="linux/amd64,linux/arm64"
  local push_flag="--load"
  local dry_run=0

  while [[ $# -gt 0 ]]; do
    case "$1" in
      --image) image="$2"; shift 2 ;;
      --platforms) platforms="$2"; shift 2 ;;
      --push) push_flag="--push"; shift ;;
      --dry-run) dry_run=1; shift ;;
      *) echo "error: unknown oci option '$1'" >&2; exit 2 ;;
    esac
  done

  local cmd=(docker buildx build --platform "$platforms" -t "$image" "$push_flag" "$ROOT_DIR")
  if (( dry_run == 1 )); then
    echo "DRY RUN: ${cmd[*]}"
    return 0
  fi
  require_tool docker
  "${cmd[@]}"
}

mode_manifests() {
  require_tool python3
  python3 "$ROOT_DIR/scripts/render_package_manifests.py" "$@"
}

parse_output_flags() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --out) OUT_DIR="$2"; shift 2 ;;
      --tag) TAG="$2"; shift 2 ;;
      *) echo "error: unknown option '$1'" >&2; exit 2 ;;
    esac
  done
}

main() {
  local mode="${1:-}"
  if [[ -z "$mode" || "$mode" == "-h" || "$mode" == "--help" ]]; then
    usage
    exit 0
  fi
  shift

  case "$mode" in
    prpl-app)
      local src="${1:-}"
      [[ -n "$src" ]] && shift
      parse_output_flags "$@"
      mode_prpl_app "$src"
      ;;
    host-cli)
      parse_output_flags "$@"
      mode_host_cli
      ;;
    manifests)
      mode_manifests "$@"
      ;;
    oci)
      mode_oci "$@"
      ;;
    *)
      echo "error: unknown mode '$mode'" >&2
      usage
      exit 2
      ;;
  esac
}

main "$@"
