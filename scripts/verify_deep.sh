#!/usr/bin/env bash
# Local deep-assurance runner (mutation, formal checks, sanitizers, cleanup).
set -euo pipefail

if [[ -z "${PRPL_RELEASE_ID:-}" ]]; then
    export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
fi
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/release_filters.sh"
source "$ROOT/scripts/release_toolchain.sh"

# Keep passing inline snapshots from appending run IDs to tracked pending files.
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"


echo "== Deep Gate: cleanliness, lint, deny, tests =="
"$ROOT/scripts/clean.sh" --verify
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
if prpl_should_run_test nextest; then
    python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-nextest \
        --inputs Cargo.toml Cargo.lock crates tests examples docs/data -- \
        bash -euo pipefail -c '
            if command -v cargo-nextest >/dev/null 2>&1; then
                cargo nextest run --workspace --no-tests=fail
            else
                cargo test --workspace
            fi
        '
fi

echo "== Deep Gate: hook E2E suite =="
if prpl_should_run_test hooks; then
    python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-hooks \
        --inputs .githooks tests/hooks tooling/standards scripts/clean.sh scripts/check_prose.py -- \
        python3 -B "$ROOT/tests/hooks/test_hooks.py"
fi

echo "== Deep Gate: baseline grammar & traceability =="
"$ROOT/scripts/verify_baseline.sh"

echo "== Deep Gate: SMT certificates, IR refinement, and Quint specifications =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-formal \
    --inputs crates/prpl-backend-smt crates/prpl-check crates/prpl-opt crates/prpl-pir specs scripts/verify_formal.sh -- \
    bash scripts/verify_formal.sh

echo "== Deep Gate: Pure-C11 libprpl_rt (CBMC + Mull-16 + Sanitizers + NEON) =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-runtime-c11 \
    --inputs runtime crates/prpl-backend-c11/c_src crates/prpl-constants formal/cbmc \
        scripts/run_c11_sanitizer.sh scripts/verify_embedded_mutations.sh scripts/verify_runtime_mutations.sh scripts/verify_runtime_c11.sh -- \
    "$ROOT/scripts/verify_runtime_c11.sh"

if [[ ! -v PRPL_BIN ]]; then
    unset CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR
    cargo build --locked -p prpl-cli
    PRPL_BIN="$ROOT/target/debug/prpl"
fi
export PRPL_BIN
check_candidate_identity "$PRPL_BIN"
echo "== Deep Gate: LLVM WebAssembly targets (wasmtime + Chromium Playwright) =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-wasm --compiler "$PRPL_BIN" \
    --inputs crates/prpl-backend-llvm crates/prpl-backend-c11 crates/prpl-vm tests/wasm tests/language/conformance/cases \
        scripts/verify_wasm_browser.mjs scripts/verify_wasm_targets.sh -- \
    "$ROOT/scripts/verify_wasm_targets.sh"

echo "== Deep Gate: Embedded no_std targets (nm + QEMU ARM & RISC-V) =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-embedded \
    --inputs crates/prpl-backend-c11 crates/prpl-cli crates/prpl-config crates/prpl-constants crates/prpl-vm \
        runtime examples/embedded_mcu tests/wasm/nested_validation.prpl tests/wasm/reduction_fault.prpl \
        tests/hooks/engine_embedded.c scripts/verify_embedded_qemu.sh -- \
    "$ROOT/scripts/verify_embedded_qemu.sh"

echo "== Deep Gate: Rootless MIT OCI containers (security scan + conformance + Landlock) =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-oci \
    --inputs crates/prpl-backend-c11 runtime packaging scripts/verify_container_oci.sh -- \
    "$ROOT/scripts/verify_container_oci.sh"

echo "== Deep Gate: LLVM Tier-2 -O3 + LTO + PGO + SIMD (NEON QEMU + Criterion) =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-tier2-simd \
    --inputs crates/prpl-backend-llvm crates/prpl-opt crates/prpl-pir scripts/verify_tier2_simd.sh -- \
    "$ROOT/scripts/verify_tier2_simd.sh"

echo "== Deep Gate: PyO3 native Python bindings & Apache Arrow/Parquet E2E =="
python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-python-interop \
    --inputs crates/prpl-interop scripts/verify_python_interop.sh -- \
    "$ROOT/scripts/verify_python_interop.sh"

echo "== Deep Gate: cargo-fuzz targets & prpl-smith differential fuzz smoke =="
if prpl_should_run_test fuzz; then
    python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-fuzz-smoke --compiler "$PRPL_BIN" \
        --inputs crates tests/language/builtins fuzz scripts/verify_fuzz_smoke.sh scripts/review_native.sh -- \
        env PRPL_BIN="$PRPL_BIN" scripts/verify_fuzz_smoke.sh
    check_candidate_identity "$PRPL_BIN"
fi

echo "== Deep Gate: prose checks =="
python3 "$ROOT/scripts/check_prose.py" \
    SECURITY.md CONTRIBUTING.md GOVERNANCE.md CODE_OF_CONDUCT.md \
    docs/guidelines/CODING_GUIDELINES.md docs/guidelines/THREAT_MODEL.md \
    docs/dev/LOCAL_SETUP.md docs/dev/WORKFLOW.md

echo "Local deep assurance gate passed."
