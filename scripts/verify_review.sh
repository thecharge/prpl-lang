#!/usr/bin/env bash
# Required local review of each proposed revision, including follow-up changes.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/review_native.sh
python3 -B tests/hooks/test_fuzz_gate.py
python3 -B tests/hooks/test_alpha8_scope.py
cargo build --locked -p prpl-cli "${native_args[@]}"
target_dir="$(cargo metadata --locked --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
# Cargo may relink debug/prpl while compiling integration tests. Pin the reviewed bytes.
review_work="$(mktemp -d -t prpl-review.XXXXXXXX)"
trap 'rm -rf -- "$review_work"' EXIT
export PRPL_BIN="$review_work/prpl"
cp "$target_dir/debug/prpl" "$PRPL_BIN"
cmp "$target_dir/debug/prpl" "$PRPL_BIN"
export PRPL_NO_CACHE=1
compiler="$(sha256sum "$PRPL_BIN")"
export PRPL_COMPILER_SHA256="${compiler%% *}"
echo "$compiler"
python3 -B tests/hooks/test_alpha86_regressions.py
python3 -B tests/hooks/test_proof_trust.py
python3 -B tests/hooks/test_runner_trust.py
python3 -B tests/hooks/test_runner_inventory.py
python3 -B scripts/verify_test_inventory.py
python3 -B tests/hooks/test_collection_growth.py
python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" Collections
python3 -B benchmarks/collection_growth/verify.py "$PRPL_BIN"
cargo test --locked -p prpl-cli --test generated_parity "${native_args[@]}"
scripts/verify_fuzz_smoke.sh
bash scripts/verify_policy.sh
python3 -B tests/hooks/test_nested_validation.py "$PRPL_BIN"
python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" FileGrants
python3 -B tests/hooks/test_list_operators.py "$PRPL_BIN"
python3 -B tests/hooks/test_value_parity.py "$PRPL_BIN"
python3 -B tests/hooks/test_range_writes.py "$PRPL_BIN"
python3 -B tests/hooks/test_regex_parity.py "$PRPL_BIN"
python3 -B tests/hooks/test_json_text.py "$PRPL_BIN"
python3 -B tests/hooks/test_compiler_cycles.py "$PRPL_BIN" FunctionOrder
cargo test --locked -p prpl-backend-cranelift --test direct_pir --test jit_and_repl
python3 -B tests/hooks/test_http_fields.py "$PRPL_BIN"
python3 -B tests/hooks/test_indexed_records.py "$PRPL_BIN"
python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" Recursion Text LoopStorage Cleanup Calls MemberChecks SourceLines ValueProviders
python3 -B tests/hooks/test_types_review.py "$PRPL_BIN" Collectors ValueRules.test_elementwise ValueRules.test_present Operands ReturnValues MapReads Totals Callbacks CallableValues Parameters ValueRules.test_marker Mutable TextParameters DataRules.test_shadow_initializers
python3 -B tests/hooks/test_types_review.py "$PRPL_BIN" Aliases ValueRules DataRules
python3 -B tests/hooks/test_stage5_contracts.py "$PRPL_BIN"
python3 -B scripts/verify_type_baseline.py "$PRPL_BIN"
python3 -B tests/hooks/test_project_rules.py "$PRPL_BIN"
python3 -B tests/hooks/test_stage6_packages.py "$PRPL_BIN"
python3 -B tests/hooks/test_stage6_observability.py "$PRPL_BIN"
python3 -B tests/hooks/test_stage7_storage.py "$PRPL_BIN"
python3 -B tests/hooks/test_stage9_size.py "$PRPL_BIN"
python3 -B tests/hooks/test_diff_fuzz.py
printf '%s\n' "$compiler" | sha256sum --check -
