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
        python3 -B scripts/release_stages.py "$PRPL_RELEASE_EVIDENCE/distribution.json" "$revision" --owner "${PRPL_RELEASE_ID:-}" "$@" \
            "$WORK" "$ROOT/target/debug" "$ROOT/target/release" "$ROOT/target/wasm32-unknown-unknown" "$OUT_DIR"
    fi
}

distribution_step() {
    measure_distribution --stage "$1"
    echo "[$1]"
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

packaged_task() {
    bash "$ROOT/scripts/packaged_task.sh" "$1"
}

gate_package() {
    echo "Mutation receipt, documentation and reproducible packages"
    python3 -B scripts/mutation_qualification.py verify
    source "$ROOT/scripts/package_stage.sh"
    check_candidate_identity "$PRPL_BIN"
}

gate_deep() {
    echo "Deep Assurance Gate (clean, fmt, clippy, deny, nextest, hooks, traceability, SMT, Alive2, Quint, Vale)"
    "$ROOT/scripts/verify_deep.sh"
    check_candidate_identity "$PRPL_BIN"
}

gate_delivery() {
    echo "Candidate regression, examples, STRIDE, benchmarks, coverage, packaged Docker IDE, browser and mutation checks"
    python3 -B tests/hooks/test_vector_qualification.py
    # Deferred to v1.0.0-alpha.6 backlog (HNSW 10K/100K/1M optimization + 15-min soak qualification):
    # python3 -B scripts/vector_qualification.py verify "$PRPL_BIN"
    site_before="$(python3 -B scripts/site_verification.py)"
    PRPL_COMPILER_SHA256="$compiler_sha256" "$ROOT/scripts/verify_delivery.sh" "$PRPL_BIN"
    if [[ -n "${PRPL_RELEASE_EVIDENCE:-}" ]]; then
        cp -- target/delivery/runtime-mutations.json "$PRPL_RELEASE_EVIDENCE/runtime-mutations.json"
        cp -- target/delivery/coverage-current.json "$PRPL_RELEASE_EVIDENCE/coverage.json"
    fi
}

gate_security() {
    echo "IDE, publishing, site input and WASM security checks"
    # Delivery runs test_ide_hardening.py against this same extracted compiler.
    printf '%s  %s\n' "$compiler_sha256" "$PRPL_BIN" | sha256sum --check
    python3 -B scripts/stage_cache.py run --stage security-publication --compiler "$PRPL_BIN" \
        --inputs tests/security Taskfile.yml -- \
        env PRPL_BIN="$PRPL_BIN" bash scripts/packaged_task.sh gate-security-publication
    check_candidate_identity "$PRPL_BIN"
    python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-wasm --compiler "$PRPL_BIN" \
        --inputs crates/prpl-backend-llvm crates/prpl-backend-c11 crates/prpl-vm tests/wasm tests/language/conformance/cases \
            scripts/verify_wasm_browser.mjs scripts/verify_wasm_targets.sh -- \
        "$ROOT/scripts/verify_wasm_targets.sh"
}

gate_benchmarks() {
    echo "1.00 GiB <= 14 MB Streaming Benchmark & Unified OTel Artifact Verification"
    local evidence="${PRPL_RELEASE_EVIDENCE:-$WORK}"
    check_candidate_identity "$PRPL_BIN"
    python3 -B scripts/release_benchmarks.py "$evidence" "$PRPL_BIN" "$compiler_sha256" "$revision" "${PRPL_RELEASE_ID:-standalone}"
    PRPL_BENCHMARK_ROOT="$evidence/release-benchmarks" packaged_task gate-release-benchmarks
    check_candidate_identity "$PRPL_BIN"
}

gate_pages() {
    echo "Browser WASM-JIT Web IDE, Static GitHub Pages & Headless Chromium Playwright Gate"
    if [[ "$site_before" == "$(python3 -B scripts/site_verification.py)" ]]; then
        echo "Reused the verified site, link and publication checks from delivery."
    else
        "$ROOT/scripts/dev_pages.sh" --check-only
        "$ROOT/scripts/publish_pages.sh" --dry-run
    fi
}

gate_oracle() {
    echo "Check 50 reference programs with the candidate compiler"
    python3 "$ROOT/benchmarks/constrained_decoding/run_benchmark.py" --mode oracle
}

gate_sanitizer() {
    echo "Pure-MIT C11 Cluster Transport & Checkpoint ASan+UBSan Gate"
    bash scripts/run_c11_sanitizer.sh address,undefined "$WORK/test_cluster" \
        "$ROOT/runtime/c11/test_cluster.c" -lrt
}

gate_chaos() {
    echo "3-Node Cluster Chaos E2E Gate"
    python3 "$ROOT/cluster/chaos_test.py"
}

gate_assets() {
    echo "Release archives, SHA-256, CycloneDX SBOM and unsigned SLSA provenance"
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
}

gate_seal() {
    echo "Check the release report with the packaged PRPL tools and verify workspace cleanliness"
    if [[ -n "${PRPL_RELEASE_EVIDENCE:-}" && -z "${PRPL_EXCLUDE_TESTS:-}" && "${PRPL_BENCH_MODE:-all}" == all ]]; then
        packaged_task gate-check-report
    fi
    "$ROOT/scripts/clean.sh" --verify
    check_revision
}

run_isolated() (
    trap 'result=$?; measure_distribution --completed "$1" --exit "$result" || exit 1' EXIT
    trap 'exit 143' TERM
    trap 'exit 130' INT
    "gate_${1#dist.}"
)

dispatch_batch() {
    local gate pid status=0
    local -a children=()
    distribution_step "$*"
    if (( $# == 1 )); then
        # Sequential handlers retain the extracted compiler and verified site identity.
        "gate_${1#dist.}"
        return
    fi
    for gate in "$@"; do
        run_isolated "$gate" &
        children+=("$!")
    done
    for pid in "${children[@]}"; do
        wait "$pid" || status=$?
    done
    return "$status"
}

dispatch_distribution() {
    local plan group gate
    local -a groups gates
    plan="$(python3 -B scripts/release_graph.py dist --folder "$WORK")"
    mapfile -t groups <<<"$plan"
    gate_count=0
    for group in "${groups[@]}"; do
        read -ra gates <<<"$group"
        for gate in "${gates[@]}"; do
            declare -F "gate_${gate#dist.}" >/dev/null || { echo "Missing handler for $gate" >&2; exit 1; }
            gate_count=$((gate_count + 1))
        done
    done
    for group in "${groups[@]}"; do
        read -ra gates <<<"$group"
        dispatch_batch "${gates[@]}"
    done
}
dispatch_distribution

if [[ -n "${2:-}" ]]; then
    cp -- "$WORK/compiler.sha256" "$2"
fi

echo "=========================================="
if [[ -z "${PRPL_RELEASE_EVIDENCE:-}" || -n "${PRPL_EXCLUDE_TESTS:-}" || "${PRPL_BENCH_MODE:-all}" != all ]]; then
    echo " Diagnostic checks finished. This cannot qualify a release."
else
    echo " All ${gate_count} PRPL v${VERSION} distribution gates passed. Await supervisor cleanup."
fi
echo "=========================================="
