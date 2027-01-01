#!/usr/bin/env bash
# Build the real Rust WebAssembly PRPL engine + Monaco Browser IDE + static GitHub Pages site/.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building prpl-wasm-web for wasm32-unknown-unknown (wasm-release)"
RUSTFLAGS="--cfg getrandom_backend=\"wasm_js\" --remap-path-prefix=$HOME=/home --remap-path-prefix=$ROOT_DIR=/src" cargo build --locked --profile wasm-release --target wasm32-unknown-unknown -p prpl-wasm-web

echo "==> Running wasm-bindgen into web/pkg/"
rm -rf web/pkg
wasm-bindgen --target web --out-dir web/pkg --no-typescript \
  target/wasm32-unknown-unknown/wasm-release/prpl_wasm_web.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  echo "==> Optimizing web/pkg/prpl_wasm_web_bg.wasm with wasm-opt -Oz"
  wasm-opt -Oz web/pkg/prpl_wasm_web_bg.wasm -o web/pkg/prpl_wasm_web_bg.wasm
fi

echo "==> Checking vendored Monaco + Marked + Mermaid assets"
python3 scripts/vendor_web.py

echo "==> Bundling projects and docs data"
python3 scripts/generate_web_bundle_data.py

echo "==> Building static GitHub Pages bundle in site/"
python3 scripts/build_pages.py --check-links
