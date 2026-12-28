#!/usr/bin/env bash
# Automated CI verifier for PRPL capability examples (`Task 17.5`).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

if [[ -n "${PRPL_BIN:-}" && -x "${PRPL_BIN}" ]]; then
  PRPL="$PRPL_BIN"
elif [[ -x "$ROOT/target/release/prpl" && -x "$ROOT/target/debug/prpl" ]]; then
  if [[ "$ROOT/target/debug/prpl" -nt "$ROOT/target/release/prpl" ]]; then
    PRPL="$ROOT/target/debug/prpl"
  else
    PRPL="$ROOT/target/release/prpl"
  fi
elif [[ -x "$ROOT/target/debug/prpl" ]]; then
  PRPL="$ROOT/target/debug/prpl"
elif [[ -x "$ROOT/target/release/prpl" ]]; then
  PRPL="$ROOT/target/release/prpl"
else
  cargo build -q -p prpl-cli
  PRPL="$ROOT/target/debug/prpl"
fi

echo "==> Verifying PRPL capability examples using $PRPL"

# Resolve the compiler before entering an example with relative data paths.
PRPL="$(realpath "$PRPL")"
"$PRPL" fmt --check --max-depth 0 examples
(
  cd examples/typed_files/csv_rows
  for engine in vm native; do
    flags=()
    if [[ "$engine" == vm ]]; then flags=(--vm); fi
    actual="$("$PRPL" run "${flags[@]}" main.prpl)"
    if [[ "$actual" != "North: 42, online=true" ]]; then
      echo "Unexpected $engine CSV output: $actual" >&2
      exit 1
    fi
    "$PRPL" test "${flags[@]}" main.prpl
  done
)

verify_parity() {
  local level="$1" source="$2" vm_out native_out
  "$PRPL" check --level "$level" "$source"
  vm_out="$("$PRPL" run --level "$level" --vm "$source")"
  native_out="$("$PRPL" run --level "$level" "$source")"
  if [[ "$vm_out" != "$native_out" ]]; then
    echo "FAIL: VM != Native parity for $source" >&2
    return 1
  fi
  echo "  [OK] $source (L$level VM == Native)"
}

# 01-04: Level 1 native + VM parity
for f in \
  examples/01_hello.prpl \
  examples/02_types_strings_slices.prpl \
  examples/03_errors_enum_is.prpl \
  examples/04_validation_as.prpl
do
  verify_parity 1 "$f"
done

# 05-11: Level 2 native + VM parity
for f in \
  examples/account_types/main.prpl \
  examples/02b_custom_types.prpl \
  examples/05_mem_limit.prpl \
  examples/06_memory_backends/main.prpl \
  examples/07_ring_and_board.prpl \
  examples/08_cap_concurrency.prpl \
  examples/09_defer_cleanup.prpl \
  examples/10_streams_and_pipelines.prpl \
  examples/11_physical_units.prpl \
  examples/19_jq_streaming_json.prpl \
  examples/20_python_arrow_interop/schema.prpl
do
  verify_parity 2 "$f"
done

# Yesterday checks the packed rule and replays the recovered board with direct neighbor counts.
yesterday=examples/yesterday/main.prpl
verify_parity 2 "$yesterday"
"$PRPL" prove "$yesterday"
"$PRPL" test --vm "$yesterday"
"$PRPL" test "$yesterday"

loom=examples/hopf_loom/main.prpl
"$PRPL" check "$loom"
"$PRPL" prove "$loom"
"$PRPL" test --vm "$loom"
"$PRPL" test "$loom"
python3 -B scripts/verify_loom.py "$PRPL"

verify_scene() {
  verify_parity 2 "$1"
  "$PRPL" test --vm "$1"
  "$PRPL" test "$1"
}
verify_scene examples/bloody_good/main.prpl
verify_scene examples/event_horizon/main.prpl
verify_scene examples/echo_vault/main.prpl
verify_parity 2 examples/hypergraph_flow/main.prpl
"$PRPL" test --vm examples/hypergraph_flow/main_test.prpl
"$PRPL" test examples/hypergraph_flow/main_test.prpl

# 12: Formal SMT proof (vendored Z3)
"$PRPL" check --level 2 examples/12_prove_smt.prpl
"$PRPL" prove examples/12_prove_smt.prpl >/dev/null
"$PRPL" run --level 2 examples/12_prove_smt.prpl | grep -q "clamp_unit(150)=100"
echo "  [OK] examples/12_prove_smt.prpl (Z3 prove + Native)"

# 13: GPU SPIR-V + PTX + CPU execution
"$PRPL" check --level 3 examples/13_gpu_kernel.prpl
"$PRPL" build --level 3 --backend gpu --gpu-format spirv examples/13_gpu_kernel.prpl -o "$TMP_DIR/saxpy.spv" >/dev/null
"$PRPL" build --level 3 --backend gpu --gpu-format ptx examples/13_gpu_kernel.prpl -o "$TMP_DIR/saxpy.ptx" >/dev/null
test -s "$TMP_DIR/saxpy.spv" && test -s "$TMP_DIR/saxpy.ptx"
"$PRPL" run --level 3 --vm examples/13_gpu_kernel.prpl | grep -q "gpu_saxpy="
echo "  [OK] examples/13_gpu_kernel.prpl (SPIR-V + PTX + VM)"

# 14: Distributed @stage + @checkpoint
"$PRPL" check --level 3 examples/14_distributed_stage_checkpoint.prpl
"$PRPL" run --level 3 examples/14_distributed_stage_checkpoint.prpl | grep -q "stage_checkpoint_total=12"
echo "  [OK] examples/14_distributed_stage_checkpoint.prpl (L3 Native)"

# 15: End-to-end OTel spans export
"$PRPL" check --level 1 examples/15_otel_observability.prpl
"$PRPL" run --otel file --otel-out "$TMP_DIR/spans.jsonl" examples/15_otel_observability.prpl | grep -q "otel_traced_sum=6325"
grep -q "pipeline_root" "$TMP_DIR/spans.jsonl"
grep -q "compute_step" "$TMP_DIR/spans.jsonl"
echo "  [OK] examples/15_otel_observability.prpl (native JSON span capture)"

# 16: WebAssembly target
"$PRPL" check --level 1 examples/16_wasm_target.prpl
"$PRPL" build --target wasm32-wasip1 examples/16_wasm_target.prpl -o "$TMP_DIR/demo.wasm" >/dev/null
test -s "$TMP_DIR/demo.wasm"
echo "  [OK] examples/16_wasm_target.prpl (wasm32-wasip1)"

# 17: Bare-metal no_std embedded target
"$PRPL" check --level 1 examples/17_embedded_no_std.prpl
"$PRPL" build --profile embedded --arch cortex-m4 examples/17_embedded_no_std.prpl -o "$TMP_DIR/sensor.o" >/dev/null
test -s "$TMP_DIR/sensor.o"
echo "  [OK] examples/17_embedded_no_std.prpl (embedded cortex-m4 no_std)"

# 18: Rootless OCI container bundle
"$PRPL" check --level 1 examples/18_rootless_container/main.prpl
"$PRPL" build --container examples/18_rootless_container/main.prpl -o "$TMP_DIR/oci" >/dev/null
test -s "$TMP_DIR/oci/Dockerfile"
grep -q "USER 10001:10001" "$TMP_DIR/oci/Dockerfile"
echo "  [OK] examples/18_rootless_container/main.prpl (rootless OCI bundle)"

# 20: Python/Arrow/Parquet interop
python3 examples/20_python_arrow_interop/demo_interop.py >/dev/null
echo "  [OK] examples/20_python_arrow_interop/ (PyO3 + Arrow/Parquet)"

python3 -B benchmarks/http_ping/verify_example.py "$PRPL"
bash benchmarks/vector_db/verify.sh "$PRPL"
echo "PRPL capability example checks passed."
