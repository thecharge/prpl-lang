#!/usr/bin/env python3
"""Unit and integration tests for Item 05 (mutation_ledger.py) and Item 06 (invalidation & cold execution)."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import mutation_ledger


def _write_workspace(root: Path, crate_sources: dict[str, str]) -> None:
    members = ", ".join(f'"crates/{name}"' for name in sorted(crate_sources))
    (root / "Cargo.toml").write_text(
        f"[workspace]\nresolver = \"2\"\nmembers = [{members}]\n",
        encoding="utf-8",
    )
    for name, src in crate_sources.items():
        src_dir = root / "crates" / name / "src"
        src_dir.mkdir(parents=True, exist_ok=True)
        (src_dir / "lib.rs").write_text(src, encoding="utf-8")


def _write_mutastic_report(
    mutastic_dir: Path,
    crate_name: str,
    mutants: list[dict],
    initial_run: int = 100,
    mutation_wall: int = 500,
) -> None:
    mutastic_dir.mkdir(parents=True, exist_ok=True)
    files = (
        {f"crates/{crate_name}/src/lib.rs": {"language": "rust", "mutants": mutants}}
        if mutants
        else {}
    )
    payload = {
        "schemaVersion": "2",
        "files": files,
        "performance": {"setup": 0, "initialRun": initial_run, "mutation": mutation_wall},
    }
    (mutastic_dir / f"{crate_name}.json").write_text(json.dumps(payload), encoding="utf-8")


def _make_mutant(mid: str, status: str, duration: int = 10, line: int = 1) -> dict:
    return {
        "id": mid,
        "mutatorName": "replace-op",
        "status": status,
        "duration": duration,
        "location": {"start": {"line": line, "column": 1}},
        "mutastic": {"method": "demo()"},
    }


def _create_v_mutants_db(db_path: Path, rows: list[tuple]) -> None:
    db_path.parent.mkdir(parents=True, exist_ok=True)
    con = sqlite3.connect(db_path)
    con.execute(
        "CREATE TABLE v_mutants ("
        "crate_name TEXT, closure_digest TEXT, status TEXT, "
        "killed INTEGER, survived INTEGER, kill_pct INTEGER, is_fresh INTEGER)"
    )
    con.executemany("INSERT INTO v_mutants VALUES (?, ?, ?, ?, ?, ?, ?)", rows)
    con.commit()
    con.close()


class MutationLedgerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.mut_dir = self.work / "target/qualification/mutastic"
        self.db_path = self.work / "target/qualification/prpl-hypergraph.sqlite"

    def test_timeouts_never_count_as_kills_and_buckets_stay_separate(self) -> None:
        _write_workspace(self.work, {"alpha": "pub fn add(a: i64, b: i64) -> i64 { a + b }\n"})
        mutants = (
            [_make_mutant(f"k{i}", "Killed", 15, i) for i in range(7)]
            + [_make_mutant(f"t{i}", "Timeout", 900, i) for i in range(2)]
            + [_make_mutant("s0", "Survived", 20, 10)]
            + [_make_mutant("u0", "NoCoverage", 0, 11)]
            + [_make_mutant("i0", "Ignored", 0, 12)]
            + [_make_mutant("c0", "CompileError", 5, 13)]
        )
        _write_mutastic_report(self.mut_dir, "alpha", mutants, initial_run=50, mutation_wall=2000)
        _create_v_mutants_db(self.db_path, [("alpha", "sha1", "ok", 7, 1, 87, 1)])

        ledger = mutation_ledger.build_ledger(self.work, self.mut_dir, self.db_path, min_score=80.0)
        entry = ledger["crates"][0]
        self.assertEqual(
            entry["counts"],
            {
                "killed": 7,
                "survived": 1,
                "uncovered": 1,
                "ignored": 1,
                "invalid": 1,
                "timeout": 2,
                "other": 0,
            },
        )
        # Strict denominator = 7 + 1 + 1 + 2 = 11 -> 63.64% (NOT 81.82% if timeouts were kills).
        self.assertEqual(entry["strict_kill_pct"], 63.64)
        self.assertEqual(entry["covered_kill_pct"], 70.0)
        self.assertFalse(entry["passes_gate"])
        self.assertFalse(ledger["summary"]["all_crates_pass"])
        self.assertEqual(ledger["top_slowest_mutants"][0]["duration_ms"], 900)
        self.assertEqual(entry["sqlite_v_mutants"]["closure_digest"], "sha1")

    def test_never_averages_weak_crate_into_passing_global_score(self) -> None:
        _write_workspace(
            self.work,
            {
                "strong": "pub fn strong() -> i64 { 1 }\n",
                "weak": "pub fn weak() -> i64 { 2 }\n",
            },
        )
        strong_muts = [_make_mutant(f"sk{i}", "Killed", 5) for i in range(95)] + [
            _make_mutant(f"ss{i}", "Survived", 5) for i in range(5)
        ]
        weak_muts = [_make_mutant(f"wk{i}", "Killed", 5) for i in range(5)] + [
            _make_mutant(f"ws{i}", "Survived", 5) for i in range(5)
        ]
        _write_mutastic_report(self.mut_dir, "strong", strong_muts)
        _write_mutastic_report(self.mut_dir, "weak", weak_muts)

        # Combined kill rate would be 100/110 = 90.9%, yet --check MUST fail closed.
        json_out = self.work / "ledger.json"
        rc = mutation_ledger.main(
            [
                "--root",
                str(self.work),
                "--mutastic-dir",
                str(self.mut_dir),
                "--sqlite-db",
                str(self.db_path),
                "--json-out",
                str(json_out),
                "--check",
            ]
        )
        self.assertEqual(rc, 1)
        data = json.loads(json_out.read_text(encoding="utf-8"))
        self.assertFalse(data["summary"]["all_crates_pass"])
        self.assertEqual(data["summary"]["crates_passing_gate"], 1)
        self.assertEqual(data["summary"]["crates_failing_gate"], 1)
        self.assertTrue(any("weak:" in msg for msg in data["failures"]))

    def test_zero_mutant_crate_classification_pure_types_vs_missing_instrumentation(self) -> None:
        _write_workspace(
            self.work,
            {
                "pure-types": "pub use std::fmt;\npub struct Token { pub id: u32 }\npub const MAX: usize = 8;\n",
                "uninstrumented": "pub fn compute(x: i64) -> i64 {\n    x * 2\n}\n",
                "missing-report": "pub fn absent() -> bool { true }\n",
            },
        )
        _write_mutastic_report(self.mut_dir, "pure-types", [], initial_run=0, mutation_wall=10)
        _write_mutastic_report(self.mut_dir, "uninstrumented", [], initial_run=0, mutation_wall=10)

        ledger = mutation_ledger.build_ledger(self.work, self.mut_dir, self.db_path)
        by_name = {c["crate"]: c for c in ledger["crates"]}

        self.assertTrue(by_name["pure-types"]["passes_gate"])
        self.assertEqual(
            by_name["pure-types"]["zero_mutant_audit"]["status"],
            "justified_pure_types_or_reexports",
        )
        self.assertFalse(by_name["uninstrumented"]["passes_gate"])
        self.assertEqual(
            by_name["uninstrumented"]["zero_mutant_audit"]["status"],
            "missing_instrumentation",
        )
        self.assertFalse(by_name["missing-report"]["passes_gate"])
        self.assertEqual(
            by_name["missing-report"]["zero_mutant_audit"]["status"],
            "missing_report",
        )


def _resolve_prpl_task_bins() -> tuple[Path, Path] | None:
    task_bin = ROOT / "target/bin/prpl-task"
    if not task_bin.is_file():
        return None
    for cli in (ROOT / "target/debug/prpl", ROOT / "target/release/prpl"):
        if cli.is_file():
            return task_bin, cli
    return None


class TaskRunnerColdAndCorruptReceiptTests(unittest.TestCase):
    def setUp(self) -> None:
        bins = _resolve_prpl_task_bins()
        if bins is None:
            self.skipTest("prpl-task or prpl binary not built in target/")
        self.runner, self.cli = bins
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = dict(os.environ, PRPL_BIN=str(self.cli))
        self.env.pop("PRPL_NO_CACHE", None)

    def _run_task(self, *args: str, cold: bool = False) -> subprocess.CompletedProcess[str]:
        env = dict(self.env)
        if cold:
            env["PRPL_NO_CACHE"] = "1"
        return subprocess.run(
            [str(self.runner), *args],
            cwd=self.work,
            env=env,
            text=True,
            capture_output=True,
            timeout=30,
        )

    def test_warm_reuse_input_invalidation_forced_cold_and_corrupt_receipt(self) -> None:
        (self.work / "a.txt").write_text("alpha-v1\n", encoding="utf-8")
        (self.work / "b.txt").write_text("beta-v1\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  task_a:\n"
            "    method: checksum\n"
            "    sources: [a.txt]\n"
            "    generates: [a.out]\n"
            "    cmds: ['echo ran > a.out && echo ran >> a.log']\n"
            "  task_b:\n"
            "    method: checksum\n"
            "    sources: [b.txt]\n"
            "    generates: [b.out]\n"
            "    cmds: ['echo ran > b.out && echo ran >> b.log']\n",
            encoding="utf-8",
        )
        # 1. Cold seed + warm reuse
        self.assertEqual(self._run_task("task_a").returncode, 0)
        self.assertEqual(self._run_task("task_b").returncode, 0)
        warm_a = self._run_task("task_a")
        warm_b = self._run_task("task_b")
        self.assertIn("[UP-TO-DATE] task_a", warm_a.stdout)
        self.assertIn("[UP-TO-DATE] task_b", warm_b.stdout)

        # 2. Deliberate input change invalidates task_a while task_b stays cached
        (self.work / "a.txt").write_text("alpha-v2\n", encoding="utf-8")
        inv_a = self._run_task("task_a")
        still_b = self._run_task("task_b")
        self.assertNotIn("[UP-TO-DATE] task_a", inv_a.stdout)
        self.assertIn("[UP-TO-DATE] task_b", still_b.stdout)

        # 3. Forced-cold (PRPL_NO_CACHE=1) bypasses valid cached receipt for task_b
        cold_b = self._run_task("task_b", cold=True)
        self.assertEqual(cold_b.returncode, 0, cold_b.stderr)
        self.assertNotIn("[UP-TO-DATE] task_b", cold_b.stdout)

        # 4. Corrupt receipt on disk fails closed (forces re-run, no false cache hit)
        task_hash = hashlib.sha256(b"task_a").hexdigest()
        receipt = self.work / ".task/receipts" / f"{task_hash}.json"
        receipt.write_text('{"task":"task_a","evidence":"tested","receipt_digest":"bad"}', encoding="utf-8")
        checksum = self.work / ".task/checksum" / task_hash
        if checksum.is_file():
            checksum.write_text("corrupted-checksum\n", encoding="utf-8")
        corrupt_a = self._run_task("task_a")
        self.assertEqual(corrupt_a.returncode, 0, corrupt_a.stderr)
        self.assertNotIn("[UP-TO-DATE] task_a", corrupt_a.stdout)

    def test_taskfile_wires_ledger_and_invalidation_tests(self) -> None:
        taskfile = (ROOT / "Taskfile.yml").read_text(encoding="utf-8")
        self.assertIn("tests/hooks/test_release_invalidation_and_ledger.py", taskfile)
        self.assertIn("release-mutation-ledger:", taskfile)
        self.assertIn(
            "python3 -B scripts/mutation_ledger.py --json-out target/qualification/mutation-ledger.json --check",
            taskfile,
        )


if __name__ == "__main__":
    unittest.main()
