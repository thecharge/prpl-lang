#!/usr/bin/env bash
# Build and serve the static GitHub Pages bundle (PRPL Books + Client-Side Browser WASM-JIT Web IDE).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

python3 scripts/build_pages.py --check-links

if [[ "${1:-}" == "--check-only" ]]; then
  python3 scripts/build_pages.py --check-drift
  exit 0
fi

PORT="${PORT:-8080}"
echo "Serving PRPL Docs & Browser WASM-JIT Web IDE at http://127.0.0.1:${PORT}/"
echo "  - Home:         http://127.0.0.1:${PORT}/index.html"
echo "  - Web WASM IDE: http://127.0.0.1:${PORT}/ide/index.html"
echo "  - Language Book:http://127.0.0.1:${PORT}/language/index.html"
exec python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$ROOT_DIR/site"
