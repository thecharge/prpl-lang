#!/usr/bin/env bash
# Verified clean-host PRPL installer (`Task 12.5`): requires zero Rust, Python, or system Z3.
set -euo pipefail

ARCHIVE="${1:-}"
CHECKSUMS="${2:-}"
PREFIX="${PRPL_INSTALL_PREFIX:-$HOME/.local}"

if [[ -z "$ARCHIVE" || -z "$CHECKSUMS" ]]; then
  echo "Usage: install.sh <prpl-archive.tar.gz> <SHA256SUMS.txt>" >&2
  exit 2
fi

(cd "$(dirname "$ARCHIVE")" && sha256sum -c "$(basename "$CHECKSUMS")" >/dev/null)
mkdir -p "$PREFIX/bin" "$PREFIX/share/man/man1"
tar -xzf "$ARCHIVE" -C "$PREFIX/bin" --strip-components=1 prpl-v1.0.0/prpl
tar -xzf "$ARCHIVE" -C "$PREFIX/share/man/man1" --strip-components=2 prpl-v1.0.0/man/prpl.1
chmod +x "$PREFIX/bin/prpl"
echo "Installed verified PRPL binary to $PREFIX/bin/prpl"
