"""Remove required delivery checks, corrupt receipts, and replay the restored gate."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def required_commands(root):
    checks = {
        ".githooks/pre-push": ['"$ROOT/scripts/verify_delivery.sh"'],
        "docs/dev/WORKFLOW.md": ["bash scripts/verify_review.sh"],
        "scripts/verify_review.sh": [
            "python3 -B tests/hooks/test_alpha8_scope.py",
            "python3 -B tests/hooks/test_proof_trust.py",
            "python3 -B tests/hooks/test_runner_trust.py",
            "python3 -B tests/hooks/test_runner_inventory.py",
            "python3 -B scripts/verify_test_inventory.py",
            "python3 -B tests/hooks/test_collection_growth.py",
            'python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" Collections',
            'python3 -B benchmarks/collection_growth/verify.py "$PRPL_BIN"',
            "python3 -B tests/hooks/test_fuzz_gate.py",
            'cargo build --locked -p prpl-cli "${native_args[@]}"',
            "export PRPL_NO_CACHE=1",
            'cargo test --locked -p prpl-cli --test generated_parity "${native_args[@]}"',
            "scripts/verify_fuzz_smoke.sh",
            "bash scripts/verify_policy.sh",
            'python3 -B tests/hooks/test_nested_validation.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" FileGrants',
            'python3 -B tests/hooks/test_list_operators.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_value_parity.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_range_writes.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_regex_parity.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_json_text.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_compiler_cycles.py "$PRPL_BIN" FunctionOrder',
            'cargo test --locked -p prpl-backend-cranelift --test direct_pir --test jit_and_repl',
            'python3 -B tests/hooks/test_http_fields.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_indexed_records.py "$PRPL_BIN"',
            'python3 -B tests/hooks/test_engine_contracts.py "$PRPL_BIN" Recursion Text LoopStorage Cleanup Calls MemberChecks SourceLines ValueProviders',
            'python3 -B tests/hooks/test_types_review.py "$PRPL_BIN" Collectors ValueRules.test_elementwise ValueRules.test_present Operands ReturnValues MapReads Totals Callbacks CallableValues Parameters ValueRules.test_marker Mutable TextParameters DataRules.test_shadow_initializers',
        ],
        "scripts/verify_policy.sh": [
            "export PRPL_NO_CACHE=1",
            "python3 -B tests/hooks/test_policy_review.py",
            'python3 -B tests/hooks/test_package_policy.py "$PRPL_BIN"',
            "cargo test --locked -p prpl-pkg --test workspace_snapshot",
            "cargo test --locked -p prpl-wasm-web --lib project::virtual_packages",
            "cargo test --locked -p prpl-lsp --test package_policy",
            "cargo test --locked -p prpl-check --test taint_flow --test security_contracts",
            "python3 -B tests/hooks/test_log_redaction.py",
            "python3 -B tests/hooks/test_reduction_inputs.py",
        ],
        "scripts/release_worker.sh": [
            "python3 -B scripts/toolchain_cache.py verify",
            "python3 -B scripts/native_dependency.py verify",
        ],
        "scripts/verify_release.sh": ["python3 -B scripts/mutation_qualification.py verify", 'PRPL_COMPILER_SHA256="$compiler_sha256" "$ROOT/scripts/verify_delivery.sh" "$PRPL_BIN"'],
        "scripts/verify_delivery.sh": [
            "python3 -B tests/hooks/test_alpha8_scope.py",
            'env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_proof_trust.py',
            'env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B tests/hooks/test_runner_trust.py',
            "python3 -B tests/hooks/test_runner_inventory.py",
            'env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 python3 -B scripts/verify_test_inventory.py',
            "python3 -B tests/hooks/test_collection_growth.py",
            'python3 -B tests/hooks/test_engine_contracts.py "$candidate" Collections',
            'python3 -B benchmarks/collection_growth/verify.py "$candidate"',
            'env PRPL_BIN="$candidate" bash scripts/verify_policy.sh',
            'python3 -B tests/hooks/test_nested_validation.py "$candidate"',
            'python3 -B tests/hooks/test_engine_contracts.py "$candidate"',
            'python3 -B tests/hooks/test_list_operators.py "$candidate"',
            'python3 -B tests/hooks/test_value_parity.py "$candidate"',
            'python3 -B tests/hooks/test_range_writes.py "$candidate"',
            'python3 -B tests/hooks/test_regex_parity.py "$candidate"',
            'python3 -B tests/hooks/test_json_text.py "$candidate"',
            'python3 -B tests/hooks/test_compiler_cycles.py "$candidate" FunctionOrder',
            'cargo test --locked -p prpl-backend-cranelift --test direct_pir --test jit_and_repl',
            'python3 -B tests/hooks/test_types_review.py "$candidate" Collectors ValueRules.test_elementwise ValueRules.test_present Operands ReturnValues MapReads Totals Callbacks CallableValues Parameters ValueRules.test_marker Mutable TextParameters DataRules.test_shadow_initializers',
            'cargo test --locked -p prpl-check --lib provider_matrix_matches_reviewed_operations',
            'node web/test_package_policy.mjs',
            'PRPL_NO_CACHE=1 node web/test_scalar_math.mjs "$candidate"',
            'python3 -B tests/hooks/test_math_evidence.py',
            'record_gate checkpoint env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 cargo test --locked -p prpl-cli --test cli_p7_checkpoint_resume',
            'env PRPL_BIN="$candidate" scripts/verify_fuzz_smoke.sh',
            'env PRPL_BIN="$candidate" PRPL_NO_CACHE=1 cargo test --locked -p prpl-cli --test generated_parity',
            'python3 -B tests/hooks/test_pipeline.py',
            'python3 -B tests/hooks/test_c61_sdk.py "$candidate"',
            'python3 -B tests/hooks/test_c61_panel.py "$candidate"',
            'uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_c61_filter.py "$candidate"',
            'python3 -B runtime/esp32c61/build.py "$candidate" "${PRPL_C61_SDK:-$ROOT/target/c61-sdk}" "$work/c61"',
            'python3 -B runtime/esp32c61/build.py "$candidate" "${PRPL_C61_SDK:-$ROOT/target/c61-sdk}" "$work/c61-panel" --panel',
            'python3 -B tests/hooks/test_mutation_packages.py',
            'python3 -B tests/hooks/test_qualification.py',
            'python3 -B tests/hooks/test_distribution_reuse.py',
            'record_gate site python3 -B scripts/verify_site_delivery.py "$ROOT/target/delivery/${work##*/}-site.json"',
            'record_gate mutations python3 -B scripts/mutation_plan.py "$candidate" "$ROOT/target/delivery/${work##*/}-rust" push',
            'record_gate mutations python3 -B scripts/mutation_qualification.py verify',
            'seal_delivery',
        ],
        "scripts/verify_deep.sh": [
            'PRPL_BIN="$ROOT/target/debug/prpl"',
            "export PRPL_BIN",
            'env PRPL_BIN="$PRPL_BIN" scripts/verify_fuzz_smoke.sh',
        ],
        "scripts/verify_tier2_simd.sh": ["run_tier2_benchmark"],
        "scripts/verify_fuzz_smoke.sh": [
            'for target in fuzz_parser_checker fuzz_prpl_smith; do',
            'target=fuzz_prpl_parity',
            'grep -Eq \'^#64[[:space:]]+DONE[[:space:]]+cov: [1-9]\' "$log"',
            'run_case generated_c11 generated_trees_match_the_vm_native_and_instrumented_c',
            'run_case prpl_smith_differential prpl_smith_differential_parity_native_vs_rust_vm',
        ],
    }
    for path, required in checks.items():
        lines = [line.strip() for line in (root / path).read_text().splitlines()]
        for command in required:
            if lines.count(command) != 1:
                raise ValueError(f"{path} requires {command}")
    return checks


class FuzzGate(unittest.TestCase):
    def test_build_flags_stay_inside_release_compiler(self):
        script = """
        set -eu
        unset ARFLAGS CMAKE_BUILD_PARALLEL_LEVEL
        source "$ROOT/scripts/build_release_cli.sh"
        run_release_compiler() {
            [[ "$1" == ARFLAGS=-D && "$2" == CMAKE_BUILD_PARALLEL_LEVEL=?* ]]
        }
        build_native_dependency "$ROOT/target"
        [[ ! -v ARFLAGS && ! -v CMAKE_BUILD_PARALLEL_LEVEL ]]
        """
        subprocess.run(["bash", "-c", script], env=dict(os.environ, ROOT=str(ROOT)), check=True)

    def test_tier2_benchmark_ignores_stale_targets_and_cleans_up(self):
        script = """
        set -eu
        source "$ROOT/scripts/tier2_benchmark.sh"
        cargo() {
            [[ "$1" == bench && "$2" == --locked ]] || return 7
            [[ "$PRPL_NO_CACHE" == 1 ]] || return 8
            [[ "$CARGO_TARGET_DIR" == "$CARGO_BUILD_BUILD_DIR" ]] || return 9
            [[ "$CARGO_TARGET_DIR" == "$TMPDIR/"* ]] || return 10
            [[ ! -e "$CARGO_TARGET_DIR/stale" ]] || return 11
            touch "$CARGO_TARGET_DIR/product"
            return "$STATUS"
        }
        run_tier2_benchmark
        """
        with tempfile.TemporaryDirectory() as temp:
            stale = Path(temp) / "old"
            stale.mkdir()
            (stale / "stale").write_text("previous build")
            for status in (23, 0):
                env = dict(os.environ, ROOT=str(ROOT), TMPDIR=temp, STATUS=str(status),
                           CARGO_TARGET_DIR=str(stale), CARGO_BUILD_BUILD_DIR=str(stale),
                           PRPL_NO_CACHE="0")
                result = subprocess.run(["bash", "-c", script], env=env)
                self.assertEqual(result.returncode, status)
                self.assertEqual(list(Path(temp).iterdir()), [stale])
                self.assertEqual(list(stale.iterdir()), [stale / "stale"])
                self.assertEqual((stale / "stale").read_text(), "previous build")

    def test_removed_gate_and_recovery(self):
        checks = required_commands(ROOT)
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for path in checks:
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_bytes((ROOT / path).read_bytes())
            for path, commands in checks.items():
                source = (root / path).read_text()
                for command in commands:
                    (root / path).write_text(source.replace(command, ""))
                    with self.assertRaises(ValueError):
                        required_commands(root)
                    (root / path).write_text(source)
                    required_commands(root)

    def test_stale_missing_and_failed_stages(self):
        with tempfile.TemporaryDirectory() as temp:
            env = dict(os.environ, ROOT=str(ROOT))
            env.pop("PRPL_COMPILER_SHA256", None)
            subprocess.run(["bash", ROOT / "tests/hooks/check_receipts.sh"], cwd=temp, env=env, check=True)

    def test_container_build_failure_cleans_private_workspace(self):
        with tempfile.TemporaryDirectory() as temp:
            env = dict(os.environ, TMPDIR=temp, PRPL_BIN="/usr/bin/false")
            env.pop("PRPL_COMPILER_SHA256", None)
            result = subprocess.run(["bash", ROOT / "scripts/verify_container_oci.sh"], env=env, capture_output=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn(b"Compiler SHA-256", result.stdout)
            self.assertEqual(list(Path(temp).iterdir()), [])


if __name__ == "__main__":
    unittest.main()
