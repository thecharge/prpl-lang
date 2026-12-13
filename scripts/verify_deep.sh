#!/usr/bin/env bash
# Local deep-assurance runner (mutation, formal checks, sanitizers, cleanup).
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# Keep passing inline snapshots from appending run IDs to tracked pending files.
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"

cleanup() {
    "$ROOT/scripts/clean.sh" --transient >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "== Deep Gate: cleanliness, lint, deny, tests =="
"$ROOT/scripts/clean.sh" --verify
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
if command -v cargo-nextest >/dev/null 2>&1; then
    cargo nextest run --workspace --no-tests=fail
else
    cargo test --workspace
fi

echo "== Deep Gate: hook E2E suite =="
if [[ -f "$ROOT/tests/hooks/test_hooks.py" ]]; then
    python3 "$ROOT/tests/hooks/test_hooks.py"
fi

echo "== Deep Gate: baseline grammar & traceability =="
"$ROOT/scripts/verify_baseline.sh"

echo "== Deep Gate: SMT-LIB2 / Alethe formal proof suite =="
if [[ -f "$ROOT/formal/smt-alethe/verify.py" ]]; then
    if command -v z3 >/dev/null 2>&1 && command -v cvc5 >/dev/null 2>&1 && command -v carcara >/dev/null 2>&1; then
        python3 "$ROOT/formal/smt-alethe/verify.py" --require-solvers --max-seconds 5.0
    elif command -v docker >/dev/null 2>&1 && docker image inspect prpl-ci-toolchain:local >/dev/null 2>&1; then
        docker run --rm -v "$ROOT:/workspace:ro" prpl-ci-toolchain:local \
            python3 /workspace/formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
    else
        echo "ERROR: z3/cvc5/carcara not found on PATH and prpl-ci-toolchain:local image not built." >&2
        echo "Build it with: docker build --load -f docker/ci-toolchain.Dockerfile -t prpl-ci-toolchain:local ." >&2
        exit 1
    fi
fi

echo "== Deep Gate: Alive2 / Z3 IR translation validation =="
if [[ -f "$ROOT/formal/ir-val/validate_refinement.py" ]]; then
    python3 "$ROOT/formal/ir-val/validate_refinement.py"
fi

echo "== Deep Gate: Quint formal distributed specs =="
if [[ -f "$ROOT/formal/quint/verify_quint.py" ]]; then
    python3 "$ROOT/formal/quint/verify_quint.py"
fi

echo "== Deep Gate: Pure-C11 libprpl_rt (CBMC + Mull-16 + Sanitizers + NEON) =="
if [[ -x "$ROOT/scripts/verify_runtime_c11.sh" ]]; then
    "$ROOT/scripts/verify_runtime_c11.sh"
fi

echo "== Deep Gate: LLVM WebAssembly targets (wasmtime + Chromium Playwright) =="
if [[ -x "$ROOT/scripts/verify_wasm_targets.sh" ]]; then
    "$ROOT/scripts/verify_wasm_targets.sh"
fi

echo "== Deep Gate: Embedded no_std targets (nm + QEMU ARM & RISC-V) =="
if [[ -x "$ROOT/scripts/verify_embedded_qemu.sh" ]]; then
    "$ROOT/scripts/verify_embedded_qemu.sh"
fi

echo "== Deep Gate: Rootless MIT OCI containers (security scan + conformance + Landlock) =="
if [[ -x "$ROOT/scripts/verify_container_oci.sh" ]]; then
    "$ROOT/scripts/verify_container_oci.sh"
fi

echo "== Deep Gate: LLVM Tier-2 -O3 + LTO + PGO + SIMD (NEON QEMU + Criterion) =="
if [[ -x "$ROOT/scripts/verify_tier2_simd.sh" ]]; then
    "$ROOT/scripts/verify_tier2_simd.sh"
fi

echo "== Deep Gate: PyO3 native Python bindings & Apache Arrow/Parquet E2E =="
if [[ -x "$ROOT/scripts/verify_python_interop.sh" ]]; then
    "$ROOT/scripts/verify_python_interop.sh"
fi

echo "== Deep Gate: cargo-fuzz targets & prpl-smith differential fuzz smoke =="
if [[ -x "$ROOT/scripts/verify_fuzz_smoke.sh" ]]; then
    "$ROOT/scripts/verify_fuzz_smoke.sh"
fi

echo "== Deep Gate: prose checks =="
python3 "$ROOT/scripts/check_prose.py" \
    SECURITY.md CONTRIBUTING.md GOVERNANCE.md CODE_OF_CONDUCT.md \
    docs/guidelines/CODING_GUIDELINES.md docs/guidelines/THREAT_MODEL.md \
    docs/dev/LOCAL_SETUP.md docs/dev/WORKFLOW.md

echo "Local deep assurance gate passed."
