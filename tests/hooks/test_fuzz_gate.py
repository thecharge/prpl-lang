"""Remove required delivery checks, corrupt receipts, and replay the restored gate."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def required_commands(root):
    checks = {
        "Taskfile.yml": [
            "- target/release/prpl graph mutate --jobs 8 --min-score 80",
            "- npm --prefix web run mutate",
            '- PRPL_BIN="$PWD/target/release/prpl" python3 -B scripts/run_conformance.py --differential',
            '- PRPL_BIN="$PWD/target/release/prpl" python3 -B scripts/verify_differential_and_scaling.py',
            '- PRPL_BIN="$PWD/target/release/prpl" bash scripts/verify_examples.sh',
            '- PRPL_BIN="$PWD/target/release/prpl" bash scripts/verify_tier2_simd.sh',
            '- PRPL_BIN="$PWD/target/release/prpl" bash scripts/verify_fuzz_smoke.sh',
            "- bash scripts/verify_baseline.sh",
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
            if lines.count(command) < 1:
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
