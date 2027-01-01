#!/usr/bin/env bash
# Verified clean-host PRPL installer (`Tasks 12.5 & 17.7`):
# supports BOTH local verified archives AND remote GitHub releases, portable sha256sum/shasum,
# and dynamic version extraction with zero Rust, Python, or system Z3 required.
set -euo pipefail

REPO="${PRPL_REPO:-thecharge/prpl-lang}"
VERSION="${PRPL_VERSION:-v1.0.0-alpha.8.9}"
PREFIX="${PRPL_INSTALL_PREFIX:-$HOME/.local}"
ARCHIVE=""
CHECKSUMS=""
TMP_DL=""
REQUESTED="${PRPL_VERSION:-}"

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
  expected="$(awk -v f="$file" '$2 == f || $2 == ("*" f) { print $1 }' "$sums")"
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
      --version) [[ $# -ge 2 ]] || { echo "ERROR: --version requires a value" >&2; exit 2; }; VERSION="$2"; REQUESTED="$VERSION"; shift 2 ;;
      --prefix) [[ $# -ge 2 ]] || { echo "ERROR: --prefix requires a value" >&2; exit 2; }; PREFIX="$2"; shift 2 ;;
      --archive) [[ $# -ge 2 ]] || { echo "ERROR: --archive requires a value" >&2; exit 2; }; ARCHIVE="$2"; shift 2 ;;
      --checksums) [[ $# -ge 2 ]] || { echo "ERROR: --checksums requires a value" >&2; exit 2; }; CHECKSUMS="$2"; shift 2 ;;
      --print-target) detect_target; exit 0 ;;
      --help|-h)
        echo "Usage: install.sh [--print-target] [--version v1.0.0-alpha.8.9] [--prefix DIR] [--archive <tar.gz>] [--checksums <SHA256SUMS.txt>]"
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
    REQUESTED="$VERSION"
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

mkdir -p "$PREFIX/bin"
STAGE="$(mktemp -d "$PREFIX/bin/.prpl-stage.XXXXXXXX")"
trap 'rm -rf "$STAGE"; cleanup' EXIT
mkdir "$STAGE/package" "$STAGE/new" "$STAGE/old"
tar -xzf "$ARCHIVE" -C "$STAGE/package"

find_package() {
  local entries
  shopt -s dotglob nullglob
  entries=("$STAGE/package"/*)
  shopt -u dotglob nullglob
  if [[ ${#entries[@]} -ne 1 || ! -d "${entries[0]}" ]] ||
      [[ -n "$(find "$STAGE/package" ! -type d ! -type f -print -quit)" ]]; then
    echo "ERROR: expected one package directory containing regular files" >&2
    exit 1
  fi
  TOP_DIR="${entries[0]}"
  local folder="${TOP_DIR##*/}"
  local version_part="$folder"
  if [[ "$version_part" =~ ^(.+)-(linux|macos|windows)-(x86_64|aarch64|riscv64)$ ]]; then
    version_part="${BASH_REMATCH[1]}"
  fi
  [[ "$version_part" =~ ^prpl-v([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?)$ ]] ||
    { echo "ERROR: expected a versioned PRPL package" >&2; exit 1; }
  PACKAGE_VERSION="${BASH_REMATCH[1]}"
  [[ -z "$REQUESTED" || "${REQUESTED#v}" == "$PACKAGE_VERSION" ]] ||
    { echo "ERROR: requested version differs from package" >&2; exit 1; }
  if [[ -s "$TOP_DIR/prpl" && ! -e "$TOP_DIR/prpl.exe" ]]; then
    PRPL_BIN_NAME=prpl
  elif [[ -s "$TOP_DIR/prpl.exe" && ! -e "$TOP_DIR/prpl" ]]; then
    PRPL_BIN_NAME=prpl.exe
  else
    echo "ERROR: archive does not contain expected prpl binary" >&2
    exit 1
  fi
}

FILES=()
stage_file() {
  local source="$1" path="$2" mode="$3"
  if [[ ! -f "$source" || ! -s "$source" || -L "$PREFIX/$path" ||
        ( -e "$PREFIX/$path" && ! -f "$PREFIX/$path" ) ]]; then
    echo "ERROR: cannot install $path" >&2
    exit 1
  fi
  mkdir -p "$STAGE/new/${path%/*}" "$STAGE/old/${path%/*}"
  cp "$source" "$STAGE/new/$path"
  chmod "$mode" "$STAGE/new/$path"
  if [[ -f "$PREFIX/$path" ]]; then
    cp -p "$PREFIX/$path" "$STAGE/old/$path"
  fi
  FILES+=("$path")
}

stage_package() {
  local tool suffix="${PRPL_BIN_NAME#prpl}"
  for tool in "prpl-grep$suffix" "prpl-jq$suffix" "prpl-task$suffix"; do
    stage_file "$TOP_DIR/$tool" "bin/$tool" 0755
    local output name="${tool%$suffix}"
    output="$("$STAGE/new/bin/$tool" -V)"
    [[ "$output" == "$name $PACKAGE_VERSION" || "$output" == "$name $PACKAGE_VERSION ("*")" ]] ||
      { echo "ERROR: wrong version or identity for $tool" >&2; exit 1; }
  done
  if [[ -e "$TOP_DIR/vector_db.zip" ]]; then
    stage_file "$TOP_DIR/vector_db.zip" share/prpl/examples/vector_db.zip 0644
  fi
  if [[ -e "$TOP_DIR/gateway.zip" ]]; then
    stage_file "$TOP_DIR/gateway.zip" share/prpl/examples/gateway.zip 0644
  fi
  if [[ -e "$TOP_DIR/peripherals.zip" ]]; then
    stage_file "$TOP_DIR/peripherals.zip" share/prpl/examples/peripherals.zip 0644
  fi
  if [[ -e "$TOP_DIR/man/prpl.1" ]]; then
    stage_file "$TOP_DIR/man/prpl.1" share/man/man1/prpl.1 0644
  fi
  stage_file "$TOP_DIR/$PRPL_BIN_NAME" "bin/$PRPL_BIN_NAME" 0755
  PROBE="$("$STAGE/new/bin/$PRPL_BIN_NAME" --version)"
  [[ "$PROBE" == "prpl $PACKAGE_VERSION" || "$PROBE" == "prpl $PACKAGE_VERSION ("*")" ]] ||
    { echo "ERROR: invalid version response" >&2; exit 1; }
}

install_package() {
  local path prior
  for path in "${FILES[@]}"; do
    if ! mkdir -p "$PREFIX/${path%/*}" || ! mv -f "$STAGE/new/$path" "$PREFIX/$path"; then
      for prior in "${FILES[@]}"; do
        [[ "$prior" != "$path" ]] || break
        if [[ -f "$STAGE/old/$prior" ]]; then
          mv -f "$STAGE/old/$prior" "$PREFIX/$prior"
        else
          rm -f "$PREFIX/$prior"
        fi
      done
      exit 1
    fi
  done
}

find_package
stage_package
install_package
echo "Installed verified PRPL binary to $PREFIX/bin/$PRPL_BIN_NAME"
case ":$PATH:" in
  *":$PREFIX/bin:"*) ;;
  *) echo "Note: add $PREFIX/bin to your PATH to invoke 'prpl' directly." ;;
esac
echo "$PROBE"
