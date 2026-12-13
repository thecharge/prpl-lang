#!/usr/bin/env bash
# v1.0 Local Release & GitHub Pages Assurance Gate (`Tasks 12.6 & 18.8`).
# Verifies 100% traceability, all deep/formal/hook/Vale/E2E-doc/license/WASM/IDE/STRIDE/benchmark/cluster/packaging gates.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
revision="$(git rev-parse HEAD)"
check_revision() {
    local status
    status="$(git status --porcelain)"
    [[ "$(git rev-parse HEAD)" == "$revision" && -z "$status" ]] || {
        echo "Release verification requires a clean checkout of the exact candidate." >&2
        exit 1
    }
}
check_revision

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
WORK="$(mktemp -d)"
OUT_DIR="${1:-$WORK/dist}"

cleanup() {
    rm -rf "$WORK"
    "$ROOT/scripts/clean.sh" --transient >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "=========================================="
echo " PRPL v1.0.0-alpha.3 Release & Pages Gate"
echo "=========================================="

echo "[1/12] Deep Assurance Gate (clean, fmt, clippy, deny, nextest, hooks, traceability, SMT, Alive2, Quint, Vale)"
"$ROOT/scripts/verify_deep.sh"

echo "[2/12] E2E Documentation & Books Drift Gate + Automated Doc Standards (STE/Mermaid/Links)"
"$ROOT/scripts/package_release.sh" --verify "$OUT_DIR"
tar -xzf "$OUT_DIR/prpl-v${VERSION}-linux-x86_64.tar.gz" -C "$WORK" "prpl-v${VERSION}/"{prpl,prpl-jq,prpl-grep}
export PRPL_BIN="$WORK/prpl-v${VERSION}/prpl"
cmp "$PRPL_BIN" "$ROOT/target/release/prpl"
sha256sum "$PRPL_BIN"
python3 "$ROOT/scripts/check_prose.py" \
    README.md docs/PRPL-Syntax.md docs/guides/*.md docs/language/*.md docs/internals/*.md \
    docs/studies/USABILITY_STUDY_PROTOCOL.md examples/README.md

echo "[3/12] Candidate regression, examples, STRIDE, benchmarks, coverage, browser and mutation checks"
"$ROOT/scripts/verify_delivery.sh" "$PRPL_BIN"

echo "[4/12] IDE, publishing, site input and WASM security checks"
python3 "$ROOT/tests/security/test_ide_hardening.py"
python3 "$ROOT/tests/security/test_publish.py"
python3 "$ROOT/tests/security/test_site_inputs.py"
"$ROOT/scripts/verify_wasm_targets.sh"

echo "[5/12] 1.00 GiB <= 14 MB Streaming Benchmark & Unified OTel Artifact Verification"
python3 - <<'PY'
import json, pathlib, sys
p = pathlib.Path("benchmarks/jq_1gb/results/benchmark_report.json")
assert p.is_file(), "missing benchmark_report.json"
d = json.loads(p.read_text(encoding="utf-8"))
assert d["dataset"]["bytes"] >= 1073741824, "dataset must be >= 1.00 GiB"
assert d["dataset"]["parity_verified"] is True, "benchmark parity not verified"
runs = {r["id"]: r for r in d["runs"]}
assert runs["jq_dom_14m"]["oom_killed"] is True, "jq -s DOM slurp must OOM under 14 MB cap"
assert runs["prpl_local_14m"]["peak_rss_mb"] <= 14.0, "PRPL local exceeded 14 MB cap"
assert runs["prpl_distributed_2c_14m"]["peak_rss_mb"] <= 14.0, "PRPL 2-container exceeded 14 MB/node cap"
assert len(d["otel_trace"]["unified_trace_id"]) == 32, "missing unified 32-hex W3C trace_id"
assert len(d["otel_trace"]["sampled_waterfall"]) >= 20, "missing sampled OTel waterfall spans"
print(
    f"Verified 1.00 GiB benchmark artifact: PRPL local {runs['prpl_local_14m']['peak_rss_mb']} MB RSS "
    f"({runs['prpl_local_14m']['throughput_mb_s']} MB/s), 2-container {runs['prpl_distributed_2c_14m']['peak_rss_mb']} MB/node, "
    f"trace_id={d['otel_trace']['unified_trace_id']}."
)
gp = pathlib.Path("benchmarks/grep_rg/grep_report.json")
assert gp.is_file(), "missing grep_report.json"
gd = json.loads(gp.read_text(encoding="utf-8"))
assert gd["binary_size_bytes"]["prpl_vs_rg_ratio"] >= 10.0, "prpl-grep must be >=10x smaller than ripgrep"
assert all(w["parity_ok"] is True for w in gd["workloads"]), "prpl-grep workload parity failed"
assert gd["distributed"]["parity_ok"] is True, "prpl-grep distributed parity failed"
assert len(gd["otel_spans"]) >= 3 and gd["distributed"]["spans_count"] >= 20
print(
    f"Verified prpl-grep vs ripgrep artifact: {gd['binary_size_bytes']['prpl_grep']} B "
    f"({gd['binary_size_bytes']['prpl_vs_rg_ratio']}x smaller), distributed spans={gd['distributed']['spans_count']}."
)
PY

echo "[6/12] Browser WASM-JIT Web IDE, Static GitHub Pages & Headless Chromium Playwright Gate"
"$ROOT/scripts/dev_pages.sh" --check-only
"$ROOT/scripts/publish_pages.sh" --dry-run

echo "[7/12] Hardened Docker Compose Web IDE Gate"
"$ROOT/scripts/dev_ide.sh" --check-only

echo "[8/12] 50-Task Constrained-Decoding Benchmark Gate"
python3 "$ROOT/benchmarks/constrained_decoding/run_benchmark.py" --mode oracle

echo "[9/12] Pure-MIT C11 Cluster Transport & Checkpoint ASan+UBSan Gate"
TMP_CLUSTER_BIN="$(mktemp)"
zig cc -std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined \
    "$ROOT/runtime/c11/test_cluster.c" -lpthread -lrt -o "$TMP_CLUSTER_BIN"
"$TMP_CLUSTER_BIN"
rm -f "$TMP_CLUSTER_BIN"

echo "[10/12] 3-Node Cluster Chaos E2E Gate"
python3 "$ROOT/cluster/chaos_test.py"

echo "[11/12] Release archives, SHA-256, CycloneDX SBOM and unsigned SLSA provenance"
for pkg_manifest in \
    packaging/homebrew/prpl.rb \
    packaging/apt/control \
    packaging/winget/prpl.yaml \
    packaging/Dockerfile.toolchain; do
    test -f "$ROOT/$pkg_manifest"
done
python3 scripts/verify_release_assets.py "$OUT_DIR" "$VERSION"
python3 tests/security/test_release_assets.py "$OUT_DIR" "$VERSION"
cmp "$PRPL_BIN" "$ROOT/target/release/prpl"

echo "[12/12] Final Workspace Cleanliness Check"
"$ROOT/scripts/clean.sh" --verify
check_revision

echo "=========================================="
echo " ALL 12 PRPL v1.0.0-alpha.3 GATES PASSED!"
echo "=========================================="
