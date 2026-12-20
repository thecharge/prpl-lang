#!/usr/bin/env bash
# Verified clean-host PRPL installer (`Tasks 12.5 & 17.7`):
# supports BOTH local verified archives AND remote GitHub releases, portable sha256sum/shasum,
# and dynamic version extraction with zero Rust, Python, or system Z3 required.
set -euo pipefail

REPO="${PRPL_REPO:-thecharge/prpl-lang}"
VERSION="${PRPL_VERSION:-v1.0.0-alpha.6}"
PREFIX="${PRPL_INSTALL_PREFIX:-$HOME/.local}"
ARCHIVE=""
CHECKSUMS=""
TMP_DL=""

cleanup() {
  if [[ -n "$TMP_DL" && -d "$TMP_DL" ]]; then
    rm -rf "$TMP_DL"
  fi
}
trap cleanup EXIT

verify_sha256() {
  local dir="$1"
  local file="$2"
  local sums="$3"
  local expected actual
  expected="$(awk -v f="$file" '$2 == f || $2 == ("*" f) { print $1; exit }' "$sums")"
  if [[ -z "$expected" ]]; then
    echo "ERROR: checksum entry for $file not found in $sums" >&2
    exit 1
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(cd "$dir" && sha256sum "$file" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(cd "$dir" && shasum -a 256 "$file" | awk '{print $1}')"
  else
    echo "ERROR: neither sha256sum nor shasum found" >&2
    exit 1
  fi
  if [[ "$actual" != "$expected" ]]; then
    echo "ERROR: SHA-256 mismatch for $file (expected $expected, got $actual)" >&2
    exit 1
  fi
}

detect_target() {
  local os arch
  os="$(uname -s | tr '[:upper:]' '[:lower:]')"
  arch="$(uname -m)"
  case "$os" in
    linux) os="linux" ;;
    darwin) os="macos" ;;
    mingw*|msys*|cygwin*) os="windows" ;;
    *) echo "ERROR: unsupported OS '$os'" >&2; exit 1 ;;
  esac
  case "$arch" in
    x86_64|amd64) arch="x86_64" ;;
    aarch64|arm64) arch="aarch64" ;;
    riscv64) arch="riscv64" ;;
    *) echo "ERROR: unsupported architecture '$arch'" >&2; exit 1 ;;
  esac
  echo "${os}-${arch}"
}

parse_options() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --version) [[ $# -ge 2 ]] || { echo "ERROR: --version requires a value" >&2; exit 2; }; VERSION="$2"; shift 2 ;;
      --prefix) [[ $# -ge 2 ]] || { echo "ERROR: --prefix requires a value" >&2; exit 2; }; PREFIX="$2"; shift 2 ;;
      --archive) [[ $# -ge 2 ]] || { echo "ERROR: --archive requires a value" >&2; exit 2; }; ARCHIVE="$2"; shift 2 ;;
      --checksums) [[ $# -ge 2 ]] || { echo "ERROR: --checksums requires a value" >&2; exit 2; }; CHECKSUMS="$2"; shift 2 ;;
      --help|-h)
        echo "Usage: install.sh [--version v1.0.0-alpha.6] [--prefix DIR] [--archive <tar.gz>] [--checksums <SHA256SUMS.txt>]"
        exit 0
        ;;
      *)
        if [[ -z "$ARCHIVE" ]]; then
          ARCHIVE="$1"
        elif [[ -z "$CHECKSUMS" ]]; then
          CHECKSUMS="$1"
        else
          echo "ERROR: unexpected argument '$1'" >&2
          exit 2
        fi
        shift
        ;;
    esac
  done
}

parse_options "$@"

resolve_archive() {
  if [[ -n "$ARCHIVE" && -z "$CHECKSUMS" ]]; then
    SIBLING_SUMS="$(dirname "$ARCHIVE")/SHA256SUMS.txt"
    if [[ -f "$SIBLING_SUMS" ]]; then
      CHECKSUMS="$SIBLING_SUMS"
    fi
  fi

  if [[ -z "$ARCHIVE" ]]; then
    command -v curl >/dev/null 2>&1 || { echo "ERROR: curl is required for remote downloads" >&2; exit 1; }
    TARGET="$(detect_target)"
    TMP_DL="$(mktemp -d)"
    BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
    ARCHIVE_NAME="prpl-${VERSION}-${TARGET}.tar.gz"
    ARCHIVE="$TMP_DL/$ARCHIVE_NAME"
    CHECKSUMS="$TMP_DL/SHA256SUMS.txt"
    echo "Downloading PRPL ${VERSION} (${TARGET}) from ${BASE_URL}..."
    curl -fsSL "${BASE_URL}/${ARCHIVE_NAME}" -o "$ARCHIVE"
    curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "$CHECKSUMS"
  elif [[ -z "$CHECKSUMS" ]]; then
    echo "ERROR: local archive install requires <SHA256SUMS.txt> as second argument" >&2
    exit 2
  fi
}

resolve_archive

verify_sha256 "$(dirname "$ARCHIVE")" "$(basename "$ARCHIVE")" "$CHECKSUMS"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"; cleanup' EXIT
tar -xzf "$ARCHIVE" -C "$STAGE"

TOP_DIR="$(find "$STAGE" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
PRPL_BIN_SRC=""
if [[ -n "$TOP_DIR" && -f "$TOP_DIR/prpl" ]]; then
  PRPL_BIN_SRC="$TOP_DIR/prpl"
  PRPL_BIN_NAME="prpl"
elif [[ -n "$TOP_DIR" && -f "$TOP_DIR/prpl.exe" ]]; then
  PRPL_BIN_SRC="$TOP_DIR/prpl.exe"
  PRPL_BIN_NAME="prpl.exe"
else
  echo "ERROR: archive does not contain expected prpl binary" >&2
  exit 1
fi

mkdir -p "$PREFIX/bin" "$PREFIX/share/man/man1"
cp "$PRPL_BIN_SRC" "$PREFIX/bin/$PRPL_BIN_NAME"
chmod 0755 "$PREFIX/bin/$PRPL_BIN_NAME"
for tool in prpl-grep prpl-jq; do
  if [[ -f "$TOP_DIR/$tool" ]]; then
    cp "$TOP_DIR/$tool" "$PREFIX/bin/$tool"
    chmod 0755 "$PREFIX/bin/$tool"
  fi
done
if [[ -f "$TOP_DIR/vector_db.zip" ]]; then
  mkdir -p "$PREFIX/share/prpl/examples"
  cp "$TOP_DIR/vector_db.zip" "$PREFIX/share/prpl/examples/vector_db.zip"
  chmod 0644 "$PREFIX/share/prpl/examples/vector_db.zip"
fi
if [[ -f "$TOP_DIR/man/prpl.1" ]]; then
  cp "$TOP_DIR/man/prpl.1" "$PREFIX/share/man/man1/prpl.1"
fi

echo "Installed verified PRPL binary to $PREFIX/bin/$PRPL_BIN_NAME"
case ":$PATH:" in
  *":$PREFIX/bin:"*) ;;
  *) echo "Note: add $PREFIX/bin to your PATH to invoke 'prpl' directly." ;;
esac
"$PREFIX/bin/$PRPL_BIN_NAME" --version
