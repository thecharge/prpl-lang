"""Remove required delivery checks, corrupt receipts, and replay the restored gate."""
import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def _iter_tasks_section(text: str) -> list[str]:
    lines: list[str] = []
    in_tasks = False
    for raw in text.splitlines():
        if not in_tasks:
            in_tasks = raw.startswith("tasks:")
            continue
        if raw and not raw.startswith(" "):
            break
        lines.append(raw)
    return lines


def parse_taskfile_cmds(text: str) -> dict[str, list[str]]:
    """Parse Taskfile.yml into a mapping of task name -> list of command strings."""
    tasks: dict[str, list[str]] = {}
    current_task: str | None = None
    in_cmds = False
    block_lines: list[str] | None = None

    for raw in _iter_tasks_section(text):
        if block_lines is not None:
            if not raw.strip() or len(raw) - len(raw.lstrip(" ")) > 6:
                block_lines.append(raw)
                continue
            tasks[current_task].append("\n".join(block_lines))
            block_lines = None
        m_task = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", raw)
        if m_task:
            current_task = m_task.group(1)
            tasks.setdefault(current_task, [])
            in_cmds = False
        elif current_task is not None and re.match(r"^    [A-Za-z0-9_-]+:", raw):
            in_cmds = raw.strip() == "cmds:"
        elif current_task is not None and in_cmds and raw.startswith("      - "):
            item = raw[8:].strip()
            if item in ("|", "|-", ">", ">-"):
                block_lines = []
            else:
                tasks[current_task].append(item)
    if block_lines is not None and current_task is not None:
        tasks[current_task].append("\n".join(block_lines))
    return tasks


def _cmd_tokens(cmd: str) -> list[str]:
    try:
        return shlex.split(cmd)
    except ValueError:
        return cmd.split()


def _has_flag_value(tokens: list[str], flag: str, value: str) -> bool:
    for idx, tok in enumerate(tokens):
        if tok == f"{flag}={value}":
            return True
        if tok == flag and idx + 1 < len(tokens) and tokens[idx + 1] == value:
            return True
    return False


def _matches_rust_mutation_cmd(cmd: str) -> bool:
    tokens = _cmd_tokens(cmd)
    return (
        any(tok.endswith("/prpl") or tok == "prpl" for tok in tokens)
        and "graph" in tokens
        and "mutate" in tokens
        and _has_flag_value(tokens, "--min-score", "80")
    )


def _matches_web_mutation_cmd(cmd: str) -> bool:
    if re.search(r'\["npm",\s*"--prefix",\s*"web",\s*"run",\s*"mutate"\]', cmd):
        return True
    tokens = _cmd_tokens(cmd)
    return (
        "npm" in tokens
        and _has_flag_value(tokens, "--prefix", "web")
        and "run" in tokens
        and "mutate" in tokens
    )


def _matches_script_cmd(cmd: str, script_path: str, *required_flags: str) -> bool:
    tokens = _cmd_tokens(cmd)
    return script_path in tokens and all(flag in tokens for flag in required_flags)


def _verify_taskfile(root: Path) -> None:
    tasks = parse_taskfile_cmds((root / "Taskfile.yml").read_text(encoding="utf-8"))
    task_checks = [
        ("gate-mutations", "rust graph mutate --min-score 80", _matches_rust_mutation_cmd),
        ("gate-mutations", "web npm --prefix web run mutate", _matches_web_mutation_cmd),
        (
            "gate-conformance-examples",
            "scripts/run_conformance.py --differential",
            lambda c: _matches_script_cmd(c, "scripts/run_conformance.py", "--differential"),
        ),
        (
            "gate-conformance-examples",
            "scripts/verify_differential_and_scaling.py",
            lambda c: _matches_script_cmd(c, "scripts/verify_differential_and_scaling.py"),
        ),
        (
            "gate-conformance-examples",
            "scripts/verify_examples.sh",
            lambda c: _matches_script_cmd(c, "scripts/verify_examples.sh"),
        ),
        (
            "gate-conformance-examples",
            "scripts/verify_tier2_simd.sh",
            lambda c: _matches_script_cmd(c, "scripts/verify_tier2_simd.sh"),
        ),
        (
            "gate-conformance-examples",
            "scripts/verify_fuzz_smoke.sh",
            lambda c: _matches_script_cmd(c, "scripts/verify_fuzz_smoke.sh"),
        ),
        (
            "gate-standards",
            "scripts/verify_baseline.sh",
            lambda c: _matches_script_cmd(c, "scripts/verify_baseline.sh"),
        ),
    ]
    for task_name, label, predicate in task_checks:
        cmds = tasks.get(task_name, [])
        if not any(predicate(cmd) for cmd in cmds):
            raise ValueError(f"Taskfile.yml task '{task_name}' requires {label}")


def _verify_fuzz_smoke_script(root: Path) -> None:
    text = (root / "scripts/verify_fuzz_smoke.sh").read_text(encoding="utf-8")
    active = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
    for target in ("fuzz_parser_checker", "fuzz_prpl_smith", "fuzz_prpl_parity"):
        if not re.search(rf"\b{re.escape(target)}\b", active):
            raise ValueError(f"scripts/verify_fuzz_smoke.sh requires fuzz target {target}")
    if not re.search(r"grep\s+-Eq\b.*DONE.*cov:\s*\[1-9\]", active):
        raise ValueError("scripts/verify_fuzz_smoke.sh requires DONE cov: [1-9] assertion")
    for test_suite in ("prpl_smith_differential", "generated_c11"):
        if not re.search(rf"--test\s+{re.escape(test_suite)}\b", active):
            raise ValueError(f"scripts/verify_fuzz_smoke.sh requires --test {test_suite}")
    for test_id in (
        "grammar_aware_parser_checker_fuzz_smoke_never_panics",
        "prpl_smith_differential_parity_across_backends",
        "fuzz_corpus_regression_seeds_match_across_backends",
        "generated_trees_match_the_vm_native_and_instrumented_c",
    ):
        if not re.search(rf"\b{re.escape(test_id)}\b", active):
            raise ValueError(f"scripts/verify_fuzz_smoke.sh requires test {test_id}")


def required_commands(root: Path) -> dict[str, list[str]]:
    _verify_taskfile(root)
    tier2 = (root / "scripts/verify_tier2_simd.sh").read_text(encoding="utf-8")
    if not any(
        re.search(r"\brun_tier2_benchmark\b", line)
        for line in tier2.splitlines()
        if not line.lstrip().startswith("#")
    ):
        raise ValueError("scripts/verify_tier2_simd.sh requires run_tier2_benchmark")
    _verify_fuzz_smoke_script(root)
    return {
        "Taskfile.yml": [
            "--min-score 80",
            "graph mutate",
            '"mutate"',
            "scripts/run_conformance.py",
            "--differential",
            "scripts/verify_differential_and_scaling.py",
            "scripts/verify_examples.sh",
            "scripts/verify_tier2_simd.sh",
            "scripts/verify_fuzz_smoke.sh",
            "scripts/verify_baseline.sh",
        ],
        "scripts/verify_tier2_simd.sh": ["run_tier2_benchmark"],
        "scripts/verify_fuzz_smoke.sh": [
            "fuzz_parser_checker",
            "fuzz_prpl_smith",
            "fuzz_prpl_parity",
            "cov: [1-9]",
            "--test prpl_smith_differential",
            "--test generated_c11",
            "grammar_aware_parser_checker_fuzz_smoke_never_panics",
            "prpl_smith_differential_parity_across_backends",
            "fuzz_corpus_regression_seeds_match_across_backends",
            "generated_trees_match_the_vm_native_and_instrumented_c",
        ],
    }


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
            [[ "$CARGO_TARGET_DIR" == /dev/shm/prpl-tier2-bench.* || "$CARGO_TARGET_DIR" == /tmp/prpl-tier2-bench.* || "$CARGO_TARGET_DIR" == "$TMPDIR/"* ]] || return 10
            [[ ! -e "$CARGO_TARGET_DIR/stale" ]] || return 11
            printf '%s' "$CARGO_TARGET_DIR" > "$RECORD_FILE"
            touch "$CARGO_TARGET_DIR/product"
            return "$STATUS"
        }
        run_tier2_benchmark
        """
        with tempfile.TemporaryDirectory() as temp:
            stale = Path(temp) / "old"
            stale.mkdir()
            (stale / "stale").write_text("previous build")
            record = Path(temp) / "build_dir.txt"
            for status in (23, 0):
                record.unlink(missing_ok=True)
                env = dict(os.environ, ROOT=str(ROOT), TMPDIR=temp, STATUS=str(status),
                           RECORD_FILE=str(record),
                           CARGO_TARGET_DIR=str(stale), CARGO_BUILD_BUILD_DIR=str(stale),
                           PRPL_NO_CACHE="0")
                result = subprocess.run(["bash", "-c", script], env=env)
                self.assertEqual(result.returncode, status)
                build_dir = Path(record.read_text(encoding="utf-8"))
                self.assertFalse(build_dir.exists(), f"temporary build dir was not cleaned up: {build_dir}")
                self.assertEqual(sorted(Path(temp).iterdir()), sorted([stale, record]))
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
