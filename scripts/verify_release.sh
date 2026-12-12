#!/usr/bin/env bash
# v1.0 Local Release & GitHub Pages Assurance Gate (`Task 12.6`).
# Verifies 100% traceability, all deep/formal/hook/Vale/E2E-doc/license/WASM/IDE/cluster/packaging gates.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

cleanup() {
    "$ROOT/scripts/clean.sh" --transient >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "=========================================="
echo " PRPL v1.0 Local Release & Pages Gate"
echo "=========================================="

echo "[1/9] Deep Assurance Gate (clean, fmt, clippy, deny, nextest, hooks, traceability, SMT, Alive2, Quint, Vale)"
"$ROOT/scripts/verify_deep.sh"

echo "[2/9] E2E Documentation & Books Drift Gate + Vale ASD-STE100"
cargo build -q -p prpl-cli
"$ROOT/target/debug/prpl" doc --readme --check
"$ROOT/target/debug/prpl" doc --check "$ROOT/docs/books_doc_test.prpl"
python3 "$ROOT/scripts/check_prose.py" \
    README.md docs/language/*.md docs/internals/*.md docs/studies/USABILITY_STUDY_PROTOCOL.md

echo "[3/9] Browser WASM-JIT Web IDE & Static GitHub Pages Gate"
node --test "$ROOT/web/test_web.mjs"
"$ROOT/scripts/dev_pages.sh" --check-only

echo "[4/9] Hardened Docker Compose Web IDE Gate"
"$ROOT/scripts/dev_ide.sh" --check-only

echo "[5/9] 50-Task Constrained-Decoding Benchmark Gate"
python3 "$ROOT/benchmarks/constrained_decoding/run_benchmark.py" --mode oracle

echo "[6/9] Pure-MIT C11 Cluster Transport & Checkpoint ASan+UBSan Gate"
TMP_CLUSTER_BIN="$(mktemp)"
zig cc -std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined \
    "$ROOT/runtime/c11/test_cluster.c" -lpthread -lrt -o "$TMP_CLUSTER_BIN"
"$TMP_CLUSTER_BIN"
rm -f "$TMP_CLUSTER_BIN"

echo "[7/9] 3-Node Cluster Chaos E2E Gate"
python3 "$ROOT/cluster/chaos_test.py"

echo "[8/9] MIT v1.0 Multi-Platform Packaging, SHA-256, CycloneDX SBOM & SLSA L3 Gate"
for pkg_manifest in \
    packaging/homebrew/prpl.rb \
    packaging/apt/control \
    packaging/winget/prpl.yaml \
    packaging/Dockerfile.toolchain; do
    test -f "$ROOT/$pkg_manifest"
done
"$ROOT/scripts/package_release.sh" --verify

echo "[9/9] Final Workspace Cleanliness Check"
"$ROOT/scripts/clean.sh" --verify

echo "=========================================="
echo " ALL PRPL v1.0 RELEASE GATES PASSED!"
echo "=========================================="
