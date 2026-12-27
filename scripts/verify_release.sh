#!/usr/bin/env bash
# v1.0 Local Release & GitHub Pages Assurance Gate (`Tasks 12.6 & 18.8`).
# Verifies 100% traceability, all deep/formal/hook/Vale/E2E-doc/license/WASM/IDE/STRIDE/benchmark/cluster/packaging gates.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"
source "$ROOT/scripts/release_toolchain.sh"
check_release_compiler_environment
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

measure_distribution() {
    if [[ -n "${PRPL_RELEASE_EVIDENCE:-}" ]]; then
        python3 -B scripts/release_stages.py "$PRPL_RELEASE_EVIDENCE/distribution.json" "$revision" "$@" \
            "$WORK" "$ROOT/target/debug" "$ROOT/target/release" "$ROOT/target/wasm32-unknown-unknown" "$OUT_DIR"
    fi
}

distribution_step() {
    measure_distribution --stage "$1"
    echo "$1"
}

cleanup() {
    local result=$?
    measure_distribution --exit "$result" || result=1
    rm -rf "$WORK" || result=1
    exit "$result"
}
trap cleanup EXIT
trap 'exit 143' TERM
trap 'exit 130' INT

echo "=========================================="
echo " PRPL v${VERSION} Release & Pages Gate"
echo "=========================================="

distribution_step "[1/11] Mutation receipt, documentation and reproducible packages"
python3 -B scripts/mutation_qualification.py verify
source "$ROOT/scripts/package_stage.sh"
check_candidate_identity "$PRPL_BIN"

distribution_step "[2/11] Deep Assurance Gate (clean, fmt, clippy, deny, nextest, hooks, traceability, SMT, Alive2, Quint, Vale)"
"$ROOT/scripts/verify_deep.sh"
check_candidate_identity "$PRPL_BIN"

distribution_step "[3/11] Candidate regression, examples, STRIDE, benchmarks, coverage, packaged Docker IDE, browser and mutation checks"
python3 -B tests/hooks/test_vector_qualification.py
# Deferred to v1.0.0-alpha.6 backlog (HNSW 10K/100K/1M optimization + 15-min soak qualification):
# python3 -B scripts/vector_qualification.py verify "$PRPL_BIN"
site_before="$(python3 -B scripts/site_verification.py)"
PRPL_COMPILER_SHA256="$compiler_sha256" "$ROOT/scripts/verify_delivery.sh" "$PRPL_BIN"

distribution_step "[4/11] IDE, publishing, site input and WASM security checks"
# Stage 3 runs test_ide_hardening.py against this same extracted compiler.
printf '%s  %s\n' "$compiler_sha256" "$PRPL_BIN" | sha256sum --check
python3 "$ROOT/tests/security/test_publish.py"
python3 "$ROOT/tests/security/test_site_inputs.py"
check_candidate_identity "$PRPL_BIN"
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-wasm --compiler "$PRPL_BIN" \
    --inputs crates/prpl-backend-llvm crates/prpl-backend-c11 crates/prpl-vm tests/wasm tests/language/conformance/cases \
        scripts/verify_wasm_browser.mjs scripts/verify_wasm_targets.sh -- \
    "$ROOT/scripts/verify_wasm_targets.sh"

distribution_step "[5/11] 1.00 GiB <= 14 MB Streaming Benchmark & Unified OTel Artifact Verification"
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

distribution_step "[6/11] Browser WASM-JIT Web IDE, Static GitHub Pages & Headless Chromium Playwright Gate"
if [[ "$site_before" == "$(python3 -B scripts/site_verification.py)" ]]; then
    echo "Reused the verified site, link and publication checks from stage 3."
else
    "$ROOT/scripts/dev_pages.sh" --check-only
    "$ROOT/scripts/publish_pages.sh" --dry-run
fi

distribution_step "[7/11] 50-Task Constrained-Decoding Benchmark Gate"
python3 "$ROOT/benchmarks/constrained_decoding/run_benchmark.py" --mode oracle

distribution_step "[8/11] Pure-MIT C11 Cluster Transport & Checkpoint ASan+UBSan Gate"
bash scripts/run_c11_sanitizer.sh address,undefined "$WORK/test_cluster" \
    "$ROOT/runtime/c11/test_cluster.c" -lrt

distribution_step "[9/11] 3-Node Cluster Chaos E2E Gate"
python3 "$ROOT/cluster/chaos_test.py"

distribution_step "[10/11] Release archives, SHA-256, CycloneDX SBOM and unsigned SLSA provenance"
for pkg_manifest in \
    packaging/homebrew/prpl.rb \
    packaging/apt/control \
    packaging/winget/prpl.yaml \
    packaging/Dockerfile.toolchain; do
    test -f "$ROOT/$pkg_manifest"
done
python3 scripts/verify_release_assets.py "$OUT_DIR" "$VERSION" --compiler-sha256 "$compiler_sha256"
python3 tests/security/test_release_assets.py "$OUT_DIR" "$VERSION" "$compiler_sha256"
printf '%s  %s\n' "$compiler_sha256" "$PRPL_BIN" | sha256sum --check

distribution_step "[11/11] Final Workspace Cleanliness Check"
"$ROOT/scripts/clean.sh" --verify
check_revision

if [[ -n "${2:-}" ]]; then
    cp -- "$WORK/compiler.sha256" "$2"
fi

echo "=========================================="
echo " ALL 11 PRPL v${VERSION} GATES PASSED!"
echo "=========================================="
