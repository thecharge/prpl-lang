#!/usr/bin/env bash
# One fail-closed chain for the pre-push hook and extracted release archives.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/release_toolchain.sh"
source "$ROOT/scripts/release_filters.sh"
check_release_compiler_environment
# The host checkpoint gate injects failures at each native persistence barrier.
command -v strace >/dev/null
source "$ROOT/scripts/delivery_evidence.sh"
delivery_head="$(delivery_revision)"
python3 -B tests/hooks/test_fuzz_gate.py
python3 -B tests/hooks/test_pipeline.py
python3 -B tests/hooks/test_release_base.py
python3 -B tests/hooks/test_release_oracle.py
python3 -B tests/hooks/test_release_graph.py
python3 -B tests/hooks/test_mutation_scheduling.py
python3 -B tests/hooks/test_mutation_packages.py
python3 -B tests/hooks/test_mutation_bundles.py
python3 -B tests/hooks/test_mutation_schemata.py
python3 -B tests/hooks/test_mutation_build.py
python3 -B tests/hooks/test_mutation_build_restart.py
python3 -B tests/hooks/test_hypergraph_db.py
python3 -B tests/hooks/test_mutation_replay.py
python3 -B tests/hooks/test_mutation_bundle_controls.py
python3 -B tests/hooks/test_mutation_bundle_replay.py
python3 -B tests/hooks/test_mutation_cargo_graph.py
python3 -B tests/hooks/test_mutation_cargo_cache.py
python3 -B tests/hooks/test_cargo_mutation_gate.py
python3 -B tests/hooks/test_mutation_history.py
python3 -B tests/hooks/test_qualification.py
python3 -B tests/hooks/test_distribution_reuse.py
python3 -B tests/hooks/test_stage_cache.py
python3 -B tests/hooks/test_live_pages.py
python3 -B tests/hooks/test_release_filters.py
python3 -B tests/hooks/test_mutation_unit_cache.py
tooling/standards/run.sh tooling/standards/test_ownership.py
tooling/standards/run.sh tooling/standards/test_complexity.py
tooling/standards/run.sh tooling/standards/check.py
tooling/standards/run.sh tooling/standards/readers.py
python3 -B tests/hooks/test_service_settings.py
tooling/standards/run.sh tooling/standards/complexity.py
tooling/standards/run.sh tooling/standards/backend_parity.py
tooling/standards/run.sh tooling/standards/test_native_format.py
tooling/standards/run.sh tooling/standards/native_format.py
python3 -B scripts/verify_source_secrets.py
make_delivery_work() {
    mkdir -p "$ROOT/target/delivery"
    if [[ -d /dev/shm && -w /dev/shm ]] && (( $(df -Pk /dev/shm | awk 'NR==2 {print $4}') >= 4194304 )); then
        mktemp -d /dev/shm/prpl-delivery.XXXXXXXX
    else
        mktemp -d "$ROOT/target/delivery/run.XXXXXXXX"
    fi
}
work="$(make_delivery_work)"
trap 'rm -rf "$work"' EXIT
[[ -z "${PYTHONOPTIMIZE:-}" ]] || { echo "Python assertions must be enabled." >&2; exit 1; }
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"

if [[ $# == 0 ]]; then
    compat_options=(--preview)
    source "$ROOT/scripts/build_release_cli.sh"
    build_clean_release "$work/candidate-build"
    cp "$work/candidate-build/release/prpl" "$work/prpl"
    "$work/prpl" build --level 3 examples/prpl_jq/main.prpl -o "$work/prpl-jq"
    "$work/prpl" build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o "$work/prpl-grep"
    "$work/prpl" build --level 3 examples/prpl_task/main.prpl -o "$work/prpl-task"
    candidate="$work/prpl"
else
    compat_options=()
    candidate="$1"
fi
check_candidate_identity "$candidate"
candidate="$(realpath "$candidate")"
python3 -B scripts/stage_cache.py run --stage runtime-mutations --compiler "$candidate" \
    --inputs scripts/c_runtime_mutations.py scripts/arm_runtime_mutations.py scripts/toolchain_cache.py scripts/runtime_mutations.prpl crates/prpl-backend-c11 \
    --outputs target/delivery/runtime-mutations.json -- env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 \
    bash scripts/packaged_task.sh gate-runtime-bundles
command -v vale >/dev/null
openspec validate --all --strict
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_alpha8_baseline.py
python3 -B tests/hooks/test_alpha8_scope.py
env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_proof_trust.py
env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_runner_trust.py
python3 -B tests/hooks/test_runner_inventory.py
python3 -B scripts/stage_cache.py run --stage language-inventory --compiler "$candidate" --inputs tests/language examples scripts/test_inventory.py scripts/verify_test_inventory.py -- \
    env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B scripts/verify_test_inventory.py
python3 -B tests/hooks/test_collection_growth.py
python3 -B tests/hooks/test_engine_contracts.py "$candidate" Collections
python3 -B benchmarks/collection_growth/verify.py "$candidate"
env PRPL_BIN="$candidate" bash scripts/verify_policy.sh
cargo test --locked -p prpl-check --lib provider_matrix_matches_reviewed_operations
python3 -B tests/hooks/test_type_contract.py
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_indexed_records.py "$candidate"
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_word_or.py "$candidate"
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_integer_ops.py "$candidate"
python3 -B tests/hooks/test_module_aliases.py "$candidate"
python3 -B tests/hooks/test_iso_registry.py "$candidate"
python3 -B tests/hooks/test_clock.py "$candidate"
python3 -B tests/hooks/test_host_outputs.py "$candidate"
python3 -B tests/hooks/test_host_install.py
python3 -B tests/hooks/test_release_prerequisites.py "$(dirname "$candidate")/prpl-task"
python3 -B tests/hooks/test_task_delivery.py "$(dirname "$candidate")/prpl-task"
bash scripts/verify_buffers.sh "$candidate"
bash scripts/verify_agent_workspace.sh "$candidate"
python3 -B tests/hooks/test_workspace_results.py
node web/test_workspace_results.mjs
bash scripts/verify_bpe.sh "$candidate"
bash scripts/verify_scalar_math.sh "$candidate"
python3 -B tests/hooks/test_numeric_contracts.py
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_science_providers.py "$candidate"
python3 -B tests/hooks/test_array_shapes.py "$candidate"
python3 -B tests/hooks/test_array_simd.py "$candidate"
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_product_lanes.py "$candidate"
PRPL_NO_CACHE=1 node web/test_compiled_arrays.mjs "$candidate"
cargo test --locked -p prpl-backend-c11 --test wasm_digits
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_product_host.py "$candidate"
python3 -B benchmarks/products/test_paired.py
PRPL_NO_CACHE=1 python3 -B benchmarks/products/paired.py "$candidate" "$work/product-pairs.json"
python3 -B scripts/execution_capture.py "$candidate"
python3 -B scripts/request_capture.py "$candidate" "$work/requests.json"
python3 -B scripts/stage_capture.py "$candidate" "$work/stages.json"
python3 -B tests/hooks/test_execution_capture.py
node web/test_replay.mjs
node web/test_stage_reports.mjs
node web/test_guide_figures.mjs
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 python3 -B tests/hooks/test_household.py "$candidate"
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_fft.py "$candidate"
PRPL_NO_CACHE=1 uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_household_signal.py "$candidate"
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_signal.py "$candidate"
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_inference.py "$candidate"
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py "$candidate"
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_linalg.py "$candidate"
uv run --no-project --with pandas==2.2.3 --with numpy==2.2.6 python -B tests/hooks/test_frame.py "$candidate"
uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_array_npy.py "$candidate"
cargo build --locked -p prpl-interop --example station_archive
cargo test --locked -p prpl-interop --test frame
"$candidate" test --level 3 --tier unit examples/etl_1brc/analysis/main.prpl
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_station_windows.py "$candidate"
uv run --no-project --with pyarrow==19.0.1 python -B tests/hooks/test_station_analysis.py "$candidate" target/debug/examples/station_archive
uv run --no-project --with nvidia-cuda-nvcc-cu12==12.6.85 python -B tests/hooks/test_gpu_artifacts.py "$candidate"
bash scripts/verify_hip.sh "$candidate"
python3 -B tests/hooks/test_cuda_loader.py "$candidate" -v
python3 -B tests/hooks/test_vulkan_dispatch.py "$candidate" -v
cargo test --locked -p prpl-backend-gpu --test group_failures --test transfer --test gpu_spirv_ptx
cargo test --locked -p prpl-backend-c11 --test device_groups
cargo run --quiet --locked -p prpl-backend-gpu --example group > "$work/host-group.txt"
python3 -B scripts/verify_group_trace.py "$work/host-group.txt"
python3 -B tests/hooks/test_memory_contracts.py "$candidate"
python3 -B tests/hooks/test_http_admission.py "$candidate"
python3 -B tests/hooks/test_http_errors.py "$candidate"
python3 -B tests/hooks/test_http_flow.py "$candidate"
PRPL_FLOW_SAN=1 python3 -B tests/hooks/test_http_flow.py "$candidate"
python3 -B tests/hooks/test_http_pool.py "$candidate"
python3 -B tests/hooks/test_http_binary.py "$candidate"
python3 -B tests/hooks/test_https_pool.py "$candidate"
python3 -B tests/hooks/test_gateway_lifecycle.py "$candidate"
python3 -B tests/hooks/test_gateway_monitor.py "$candidate"
uv run --no-project --with openapi-spec-validator==0.7.2 python -B tests/hooks/test_gateway_contract.py "$candidate"
PRPL_NO_CACHE=1 python3 -B benchmarks/gateway/body_cost.py "$candidate"
python3 -B tests/hooks/test_http_fields.py "$candidate"
python3 -B tests/hooks/test_nested_validation.py "$candidate"
python3 -B tests/hooks/test_engine_contracts.py "$candidate"
python3 -B tests/hooks/test_list_operators.py "$candidate"
python3 -B tests/hooks/test_value_parity.py "$candidate"
python3 -B tests/hooks/test_range_writes.py "$candidate"
python3 -B tests/hooks/test_regex_parity.py "$candidate"
python3 -B tests/hooks/test_json_text.py "$candidate"
env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_diff_fuzz.py
env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_alpha86_regressions.py
"$candidate" test --level 3 examples/prpl_task/main.prpl
"$candidate" spell --check lang-bench-360/
python3 -B lang-bench-360/harness/test_bench.py
python3 -B tests/hooks/test_language_comparison.py "$candidate"
python3 -B tests/hooks/test_compiler_cycles.py "$candidate" FunctionOrder
cargo test --locked -p prpl-backend-cranelift --test direct_pir --test jit_and_repl
python3 -B tests/hooks/test_types_review.py "$candidate" Collectors ValueRules.test_elementwise ValueRules.test_present Operands ReturnValues MapReads Totals Callbacks CallableValues Parameters ValueRules.test_marker Mutable TextParameters DataRules.test_shadow_initializers
python3 -B tests/hooks/test_trace_lesson.py "$candidate"
bash scripts/verify_otlp.sh "$candidate"
python3 -B tests/hooks/test_task_report.py "$(dirname "$candidate")/prpl-task" "$candidate"
python3 -B tests/hooks/test_packaged_report.py "$candidate"
python3 -B tests/hooks/test_gateway_chart.py
python3 -B benchmarks/gateway/pressure/receipt.py
python3 -B benchmarks/gateway/pressure/test_pressure.py
node --test benchmarks/gateway/traffic.test.mjs
python3 -B tests/hooks/test_chunk_records.py "$candidate"
python3 -B scripts/verify_alpha7_stderr.py "$candidate"
python3 -B tests/hooks/test_candidate_cli.py "$candidate"
python3 -B tests/hooks/test_embedded_uart.py "$candidate"
python3 -B tests/hooks/test_c61_sdk.py "$candidate"
python3 -B tests/hooks/test_c61_panel.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_c61_filter.py "$candidate"
python3 -B runtime/esp32c61/build.py "$candidate" "${PRPL_C61_SDK:-$ROOT/target/c61-sdk}" "$work/c61"
python3 -B runtime/esp32c61/build.py "$candidate" "${PRPL_C61_SDK:-$ROOT/target/c61-sdk}" "$work/c61-panel" --panel
python3 -B tests/hooks/test_embedded_restart.py "$candidate"
python3 -B tests/hooks/test_embedded_media.py "$candidate"
python3 -B tests/hooks/test_embedded_streams.py "$candidate"
python3 -B tests/hooks/test_embedded_camera.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_embedded_results.py "$candidate" --emulate
python3 -B tests/hooks/test_mcu_presets.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_pwm_firmware.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_cortex_firmware.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with esptool==5.1.0 --with unicorn==2.1.4 python -B tests/hooks/test_esp_firmware.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_mcu_math.py "$candidate"
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_embedded_cleanup.py "$candidate"
PRPL_NO_CACHE=1 python3 -B scripts/verify_peripheral_faults.py "$candidate"
python3 -B tests/hooks/test_serial_bridges.py
"$candidate" fmt --check runtime/embedded
for suite in runtime/embedded/*_test.prpl; do
    "$candidate" test --vm "$suite"
    "$candidate" test "$suite"
done
env -u PRPL_WRITE_DOCS PRPL_BIN="$candidate" cargo test --locked -p prpl-cli --test integer_ranges --test module_bindings --test runtime_parity --test runtime_environment --test delivery_e2e --test cli_options
record_gate checkpoint env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 cargo test --locked -p prpl-cli --test cli_p7_checkpoint_resume
record_gate catalog env -u PRPL_WRITE_DOCS PRPL_BIN="$candidate" cargo test --locked -p prpl-cli --test builtin_reference
python3 -B scripts/stage_cache.py run --stage generated-parity --compiler "$candidate" --inputs crates tests/language -- \
    env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 cargo test --locked -p prpl-cli --test generated_parity
if prpl_should_run_test fuzz; then
    record_gate fuzz python3 -B "$ROOT/scripts/stage_cache.py" run --stage deep-fuzz-smoke --compiler "$candidate" \
        --inputs crates tests/language/builtins fuzz scripts/verify_fuzz_smoke.sh scripts/review_native.sh -- \
        env PRPL_BIN="$candidate" scripts/verify_fuzz_smoke.sh
fi
check_candidate_identity "$candidate"
python3 -B scripts/verify_native_units.py "$candidate"
python3 -B scripts/stage_cache.py run --stage delivery-spelling --compiler "$candidate" \
    --inputs docs examples runtime/embedded README.md crates/prpl-spell scripts/verify_spelling.py scripts/spelling_inventory.py tests/hooks/test_spelling_workspace.py -- \
    bash -euo pipefail -c '
        python3 -B tests/hooks/test_spelling_workspace.py "$1"
        python3 -B scripts/verify_spelling.py "$1"
        python3 -B scripts/spelling_inventory.py "$1"
        "$1" spell --check docs
        "$1" spell --check examples
        "$1" spell --check runtime/embedded
        "$1" spell --check README.md
    ' _ "$candidate"
python3 -B tests/hooks/test_published_prose.py
tooling/standards/run.sh tests/hooks/test_script_prose.py
python3 -B tests/hooks/test_lesson_generation.py "$candidate"
"$candidate" doc --readme --check docs/readme_doc_test.prpl
"$candidate" doc --check docs/books_doc_test.prpl
python3 -B scripts/verify_language_book.py "$candidate"
python3 -B tests/hooks/test_language_book.py "$candidate"
python3 -B tests/hooks/test_site_verification.py
python3 -B tests/hooks/test_operator_tables.py
record_gate site python3 -B scripts/verify_site_delivery.py "$ROOT/target/delivery/${work##*/}-site.json"
python3 -B tests/hooks/test_ide_examples.py "$candidate"
python3 scripts/check_prose.py docs/dev/*.md docs/guidelines/*.md benchmarks/http_ping/REVIEW.md
python3 -B tests/hooks/test_delivery.py
python3 -B tests/hooks/test_proof_results.py
python3 -B scripts/verify_proof_reference.py
python3 -B scripts/verify_feature_cases.py "$candidate"
python3 -B tests/security/test_conformance_inputs.py
cargo nextest run --locked -p prpl-check --lib --no-tests=fail \
    -E 'test(=soundness::patterns::tests::nested_patterns_keep_the_unconsumed_fields_and_list_element_type)'
for test_name in indexed_reading_preserves_its_fields checks_each_destructured_scalar renamed_field_binds_only_its_local_name \
    field_diagnostics_preserve_distinct_accesses_on_one_line interpolated_names_keep_the_original_unicode_offsets_and_lines; do
    cargo nextest run --locked -p prpl-check --test typed_csv --no-tests=fail -E "test(=$test_name)"
done
bash benchmarks/grep_rg/test_parity.sh "$(dirname "$candidate")/prpl-grep"
python3 -B benchmarks/regex_cache/compare.py "$candidate"
python3 -B benchmarks/workers/check.py "$candidate"
bash scripts/verify_blis.sh "$candidate"
python3 -B benchmarks/wasm_edge/replies.py "$candidate" "$work"
python3 -B scripts/stage_cache.py run --stage compatibility --compiler "$candidate" \
    --inputs scripts/verify_compatibility.py tests/language crates/prpl-config -- \
    python3 -B scripts/verify_compatibility.py "$candidate" "${compat_options[@]}"
conformance_inputs=(tests/language/conformance docs/guides/conformance-cases.md scripts/run_conformance.py
    scripts/conformance_inputs.py scripts/conformance_contracts.py scripts/conformance_reference.py)
if prpl_should_run_test differential; then
    record_gate differential python3 -B scripts/stage_cache.py run --stage differential --compiler "$candidate" \
        --inputs "${conformance_inputs[@]}" -- \
        env PRPL_BIN="$candidate" python3 -B scripts/run_conformance.py --differential
fi
record_gate examples python3 -B scripts/stage_cache.py run --stage examples --compiler "$candidate" \
    --inputs examples benchmarks/vector_db benchmarks/gateway benchmarks/redis_lite benchmarks/etl_1brc benchmarks/wasm_edge scripts/verify_examples.sh -- \
    env PRPL_BIN="$candidate" scripts/verify_examples.sh
python3 -B scripts/verify_alpha4.py "$candidate"
bash scripts/verify_http_fixed.sh
python3 -B benchmarks/http_ping/test_handler.py "$candidate"
python3 -B benchmarks/http_ping/test_async_slowloris.py "$candidate"
python3 -B benchmarks/http_ping/test_true_async_fiber.py "$candidate"
python3 -B scripts/stage_cache.py run --stage security-stride --compiler "$candidate" \
    --inputs security/stride.toml tests/security crates/prpl-check crates/prpl-vm crates/prpl-backend-c11 -- \
    env PRPL_BIN="$candidate" bash scripts/packaged_task.sh gate-security-delivery
python3 -B cluster/test_worker_config.py
python3 -B benchmarks/http_ping/test_cleanup.py

# Rebuild the recorded executables and run every trial again, including the cap.
if prpl_should_run_bench http-ping; then
    python3 -B scripts/stage_cache.py run --stage http-ping --compiler "$candidate" \
        --inputs benchmarks/http_ping crates/prpl-backend-c11/c_src -- \
        bash -euo pipefail -c '
            review="target/delivery/http-first.json"
            repeat="target/delivery/http-repeat.json"
            for receipt in "$review" "$repeat"; do
                python3 -B benchmarks/http_ping/run.py --prpl "$1" --compiler-source "$2"
                cp target/http-ping/report.json "$receipt"
            done
            python3 -B benchmarks/http_ping/verify_report.py "$review" --compiler-source "$2" --prpl "$1" --repeat "$repeat"
        ' _ "$candidate" "$ROOT"
fi

# Run after timing. Coverage builds must never supply the release binaries.
python3 -B scripts/stage_cache.py run --stage coverage --compiler "$candidate" --outputs target/delivery/coverage-current.json \
    --inputs crates tooling/standards/coverage.toml scripts/verify_core_coverage.sh scripts/check_core_coverage.py \
    scripts/coverage_rustc.sh "${conformance_inputs[@]}" tests/hooks/test_candidate_cli.py tests/hooks/test_language_book.py -- \
    scripts/verify_core_coverage.sh
tooling/standards/run.sh tests/hooks/test_editor_mutations.py
python3 -B scripts/stage_cache.py run --stage stryker-web \
    --inputs web/app.js web/commands.js web/messages.js web/monaco-lsp.js web/telemetry.js web/wasm-bridge.js web/test_web.mjs web/package.json web/stryker.config.mjs web/index.html web/prpl-worker.js web/pkg web/package-lock.json -- \
    npm --prefix web run mutate
node --test web/test_web.mjs
node web/test_operator_tables.mjs
node web/test_first_project.mjs
node web/test_mapped_types.mjs "$candidate"
node web/test_iso_registry.mjs
node web/test_package_policy.mjs
PRPL_NO_CACHE=1 node web/test_scalar_math.mjs "$candidate"
python3 -B tests/hooks/test_math_evidence.py
node web/test_math_results.mjs
node web/test_language_comparison.mjs
python3 -B tests/hooks/test_demand_results.py
node web/test_demand.mjs
node web/test_array_shapes.mjs
node web/test_frame.mjs
node web/test_household.mjs "$candidate"
node web/test_fft.mjs
node web/test_gpu_kernels.mjs "$candidate"
node web/test_webgpu_math.mjs "$candidate"
python3 -B tests/hooks/test_climate.py "$candidate"
node web/test_climate.mjs "$candidate"
node web/test_sections.mjs
node web/test_ide_panes.mjs
node web/test_book_engines.mjs
node web/test_syntax_journeys.mjs
node web/test_search_form.mjs "$candidate"
node web/test_http_ping.mjs
node web/test_vector_db.mjs
node web/test_gauntlet.mjs
cargo test --locked -p prpl-lsp --test lsp_jsonrpc --test package_fields
record_gate editor node web/test_builtin_editor.mjs "$candidate"
record_gate browser node web/test_builtin_runtime.mjs
record_gate standalone python3 -B scripts/stage_cache.py run --stage wasm-catalog --compiler "$candidate" \
    --inputs tests/language/builtins web/test_compiled_catalog.mjs web/builtin_cases.mjs -- \
    node web/test_compiled_catalog.mjs "$candidate"
node web/test_account_types.mjs
(cd "$work" && "$candidate" init starter)
node web/starter_editor_test.mjs "$candidate" "$work/starter"
python3 -B tests/hooks/test_journey_results.py
python3 -B scripts/stage_cache.py run --stage journeys --compiler "$candidate" \
    --inputs web site docs scripts/verify_journeys.py -- \
    python3 -B scripts/verify_journeys.py "$candidate"
node web/test_spelling_editor.mjs
node web/test_typed_files.mjs
node web/test_portal.mjs
node web/test_reference_access.mjs
PRPL_BIN="$candidate" node web/test_experiments.mjs
node web/test_lessons.mjs
if prpl_should_run_test playwright; then
    python3 -B scripts/stage_cache.py run --stage playwright-e2e \
        --inputs web site docs scripts/build_pages.py -- \
        node web/e2e_playwright.mjs
fi

# Standalone pushes keep their own diff gate. Releases authenticate the complete increment.
if [[ $# == 0 && -z "${PRPL_RELEASE_ID:-}" ]]; then
    record_gate mutations python3 -B scripts/mutation_plan.py "$candidate" "$ROOT/target/delivery/${work##*/}-rust" push
else
    record_gate mutations python3 -B scripts/mutation_qualification.py verify
fi
check_candidate_identity "$candidate"
seal_delivery
