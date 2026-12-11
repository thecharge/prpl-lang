#!/usr/bin/env bash
# Launch or verify the hardened Docker Compose PRPL Web IDE backed by native `prpl` & `prpl lsp`.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ "${1:-}" == "--check-only" ]]; then
  python3 ide/test_ide_api.py
  exit 0
fi

python3 scripts/build_pages.py --check-links
exec docker compose -f ide/compose.yaml up --build
