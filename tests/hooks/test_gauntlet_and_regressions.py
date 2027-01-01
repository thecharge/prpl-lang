"""Unit tests for gauntlet router validation (R09), receipt isolation (R10), and regression repro classification (R18)."""
from __future__ import annotations

import importlib.util
import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
GAUNTLET_SH = REPO_ROOT / "benchmarks" / "run_gauntlet.sh"
REDIS_RUN_SH = REPO_ROOT / "benchmarks" / "redis_lite" / "run.sh"
REPRO_RUN_PY = REPO_ROOT / "benchmarks" / "regression_repros" / "run.py"

SPEC = importlib.util.spec_from_file_location("regression_repros_run", REPRO_RUN_PY)
assert SPEC is not None and SPEC.loader is not None
REPRO_MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REPRO_MOD)


def _write_json(path: pathlib.Path, payload: object) -> pathlib.Path:
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return path


def _populate_valid_run_dir(run_dir: pathlib.Path, sha: str, run_id: str) -> None:
    _write_json(
        run_dir / "run.json",
        {"run_id": run_id, "compiler_sha256": sha, "generated_at": "2026-12-31T00:00:00Z"},
    )
    _write_json(
        run_dir / "vector_db.json",
        {
            "suite": "vector_db",
            "run_id": run_id,
            "compiler_sha256": sha,
            "check_passed": True,
            "test_passed": True,
        },
    )
    _write_json(
        run_dir / "gateway.json",
        {
            "suite": "gateway",
            "run_id": run_id,
            "compiler_sha256": sha,
            "rps": 12345.67,
            "failoverMs": 12.34,
            "droppedDuringFailover": 0,
            "recoveredToPrimary": True,
            "peakKiB": 8192,
        },
    )
    _write_json(
        run_dir / "redis_lite.json",
        {
            "suite": "redis_lite",
            "run_id": run_id,
            "compiler_sha256": sha,
            "rps": 98765.43,
            "clients": 50,
            "commands": 100000,
            "pubsubVerified": True,
            "peakKiB": 4096,
        },
    )
    _write_json(
        run_dir / "etl.json",
        {
            "suite": "etl_1brc",
            "run_id": run_id,
            "compiler_sha256": sha,
            "results": [
                {"name": "C11", "rows": 10000000, "workers": 16, "seconds": 0.42, "peakKiB": 6144},
            ],
        },
    )
    _write_json(
        run_dir / "edge.json",
        {
            "suite": "wasm_edge",
            "run_id": run_id,
            "compiler_sha256": sha,
            "results": [
                {"name": "Browser WASM VM", "requests": 100, "warmPages": 32, "finalPages": 32},
            ],
        },
    )


class TestGauntletRouterValidationR09(unittest.TestCase):
    def _run_gauntlet(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(GAUNTLET_SH), *args],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_repo_routers_json_validates_cleanly(self) -> None:
        proc = self._run_gauntlet("--validate-only")
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_zero_prpl_modes_fails_cleanly(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            router_file = _write_json(
                pathlib.Path(tmp) / "routers.json",
                {"results": [{"name": "Go ServeMux", "rps": 20000.0}]},
            )
            proc = self._run_gauntlet("--validate-only", "--router-json", str(router_file))
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("0 PRPL rows", proc.stderr)
            self.assertNotIn("ValueError", proc.stderr)

    def test_duplicate_prpl_modes_fails_cleanly(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            router_file = _write_json(
                pathlib.Path(tmp) / "routers.json",
                {
                    "results": [
                        {"name": "PRPL off", "rps": 33000.0},
                        {"name": "PRPL off", "rps": 34000.0},
                    ]
                },
            )
            proc = self._run_gauntlet("--validate-only", "--router-json", str(router_file))
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("duplicate PRPL mode names", proc.stderr)
            self.assertNotIn("ValueError", proc.stderr)

    def test_one_two_and_three_prpl_modes_display_separately(self) -> None:
        sha = "a" * 64
        run_id = "gauntlet-test-r09"
        for modes in (
            [("PRPL off", 33111.25)],
            [("PRPL off", 33111.25), ("PRPL stream", 30222.50)],
            [("PRPL off", 33111.25), ("PRPL stream", 30222.50), ("PRPL batch", 31333.75)],
        ):
            with self.subTest(mode_count=len(modes)), tempfile.TemporaryDirectory() as tmp:
                tmp_path = pathlib.Path(tmp)
                run_dir = tmp_path / "run"
                run_dir.mkdir()
                _populate_valid_run_dir(run_dir, sha, run_id)
                router_file = _write_json(
                    tmp_path / "routers.json",
                    {
                        "results": [
                            {"name": "Go ServeMux", "rps": 22000.0},
                            *[{"name": name, "rps": rps} for name, rps in modes],
                        ]
                    },
                )
                proc = self._run_gauntlet(
                    "--summary-only",
                    "--run-dir",
                    str(run_dir),
                    "--run-id",
                    run_id,
                    "--compiler-sha256",
                    sha,
                    "--router-json",
                    str(router_file),
                )
                self.assertEqual(proc.returncode, 0, proc.stderr)
                for name, rps in modes:
                    self.assertIn(f"[historical] Built-in http.Router ({name}): {rps:,.2f} RPS", proc.stdout)


class TestGauntletReceiptIsolationR10(unittest.TestCase):
    def _run_summary(
        self, run_dir: pathlib.Path, sha: str, run_id: str
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                "bash",
                str(GAUNTLET_SH),
                "--summary-only",
                "--run-dir",
                str(run_dir),
                "--run-id",
                run_id,
                "--compiler-sha256",
                sha,
            ],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_valid_fresh_receipts_pass_and_label_historical(self) -> None:
        sha = "b" * 64
        run_id = "gauntlet-test-r10"
        with tempfile.TemporaryDirectory() as tmp:
            run_dir = pathlib.Path(tmp)
            _populate_valid_run_dir(run_dir, sha, run_id)
            proc = self._run_summary(run_dir, sha, run_id)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("12345.67 RPS", proc.stdout)
            self.assertIn("98765.43 cmd/s", proc.stdout)
            self.assertIn("0.42 s", proc.stdout)
            self.assertIn("HISTORICAL BASELINE COMPARISONS", proc.stdout)

    def test_missing_receipt_fails_closed(self) -> None:
        sha = "c" * 64
        run_id = "gauntlet-test-missing"
        for missing in ("vector_db.json", "gateway.json", "redis_lite.json", "etl.json", "edge.json"):
            with self.subTest(missing=missing), tempfile.TemporaryDirectory() as tmp:
                run_dir = pathlib.Path(tmp)
                _populate_valid_run_dir(run_dir, sha, run_id)
                (run_dir / missing).unlink()
                proc = self._run_summary(run_dir, sha, run_id)
                self.assertNotEqual(proc.returncode, 0)
                self.assertIn("missing fresh gauntlet receipt", proc.stderr)

    def test_mismatched_compiler_sha256_fails_closed(self) -> None:
        sha = "d" * 64
        wrong_sha = "e" * 64
        run_id = "gauntlet-test-sha"
        with tempfile.TemporaryDirectory() as tmp:
            run_dir = pathlib.Path(tmp)
            _populate_valid_run_dir(run_dir, sha, run_id)
            gw = json.loads((run_dir / "gateway.json").read_text(encoding="utf-8"))
            gw["compiler_sha256"] = wrong_sha
            _write_json(run_dir / "gateway.json", gw)
            proc = self._run_summary(run_dir, sha, run_id)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("compiler_sha256 mismatch", proc.stderr)

    def test_redis_lite_refuses_save_in_gauntlet_mode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, PRPL_GAUNTLET_RUN_DIR=tmp)
            proc = subprocess.run(
                ["bash", str(REDIS_RUN_SH), "--save"],
                cwd=REPO_ROOT,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("--save cannot be used during a gauntlet run", proc.stderr)


class TestRegressionReprosR18(unittest.TestCase):
    def test_classify_case_splits_fixed_known_repro_unexpected_fail(self) -> None:
        fixed = REPRO_MOD.classify_case(0, "[3, 4, 5]", "", "[3, 4, 5]", True)
        self.assertEqual(fixed["status"], "fixed")
        self.assertTrue(fixed["passed"])
        self.assertTrue(fixed["fixed"])
        self.assertFalse(fixed["known_repro"])
        self.assertFalse(fixed["unexpected_fail"])

        known = REPRO_MOD.classify_case(1, "", "error[E005]: mismatch", "[3, 4, 5]", True)
        self.assertEqual(known["status"], "known_repro")
        self.assertFalse(known["passed"])
        self.assertFalse(known["fixed"])
        self.assertTrue(known["known_repro"])
        self.assertFalse(known["unexpected_fail"])

        unexpected_wrong_code = REPRO_MOD.classify_case(1, "", "error[E999]: boom", "[3, 4, 5]", True)
        self.assertEqual(unexpected_wrong_code["status"], "unexpected_fail")
        self.assertFalse(unexpected_wrong_code["passed"])
        self.assertFalse(unexpected_wrong_code["known_repro"])
        self.assertTrue(unexpected_wrong_code["unexpected_fail"])

        unexpected_non_repro = REPRO_MOD.classify_case(1, "", "error[E005]: mismatch", "9 9", False)
        self.assertEqual(unexpected_non_repro["status"], "unexpected_fail")
        self.assertFalse(unexpected_non_repro["passed"])
        self.assertFalse(unexpected_non_repro["known_repro"])
        self.assertTrue(unexpected_non_repro["unexpected_fail"])

    def test_summarize_results_qualification_vs_repro_only(self) -> None:
        cases = [
            {
                "case": "loop_starts_once",
                "exit": 0,
                **REPRO_MOD.classify_case(0, "9 9", "", "9 9", False),
            },
            {
                "case": "fill_minus_one",
                "exit": 1,
                **REPRO_MOD.classify_case(1, "", "error[E005]: known", "[3, 4, 5]", True),
            },
        ]
        qual_receipt, qual_code = REPRO_MOD.summarize_results(
            cases,
            smoke=True,
            allow_known_repros=False,
            compiler_sha256="0" * 64,
            total_ms=10.0,
            peak_rss_kib=1024,
        )
        self.assertEqual(qual_code, 1)
        self.assertEqual(qual_receipt["reporting_mode"], "qualification")
        self.assertEqual(qual_receipt["passed"], 1)
        self.assertEqual(qual_receipt["fixed"], 1)
        self.assertEqual(qual_receipt["known_repro"], 1)
        self.assertEqual(qual_receipt["unexpected_fail"], 0)

        repro_receipt, repro_code = REPRO_MOD.summarize_results(
            cases,
            smoke=True,
            allow_known_repros=True,
            compiler_sha256="0" * 64,
            total_ms=10.0,
            peak_rss_kib=1024,
        )
        self.assertEqual(repro_code, 0)
        self.assertEqual(repro_receipt["reporting_mode"], "repro_only")
        self.assertEqual(repro_receipt["passed"], 1)
        self.assertEqual(repro_receipt["fixed"], 1)
        self.assertEqual(repro_receipt["known_repro"], 1)
        self.assertEqual(repro_receipt["unexpected_fail"], 0)

    def test_cli_qualification_fails_on_known_e005_repro_and_repro_mode_keeps_passed_false(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            fake_prpl = tmp_path / "fake_prpl"
            fake_prpl.write_text(
                "#!/usr/bin/env bash\n"
                "case \"$4\" in\n"
                "  *loop_starts_once*) echo '9 9'; exit 0 ;;\n"
                "  *fill_minus_one*) echo 'error[E005]: known repro' >&2; exit 1 ;;\n"
                "  *chip_wide_bytes*) echo '1500'; exit 0 ;;\n"
                "  *audit_scalar*) echo '56095'; exit 0 ;;\n"
                "  *audit_u512*) echo '340282366920938463463374607431768211457'; exit 0 ;;\n"
                "  *audit_map_bounded*) echo '64'; exit 0 ;;\n"
                "  *) exit 2 ;;\n"
                "esac\n",
                encoding="utf-8",
            )
            fake_prpl.chmod(fake_prpl.stat().st_mode | stat.S_IXUSR)

            qual_out = tmp_path / "qual.json"
            qual = subprocess.run(
                [sys.executable, "-B", str(REPRO_RUN_PY), "--smoke", "--prpl", str(fake_prpl), "--out", str(qual_out)],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(qual.returncode, 1)
            qual_data = json.loads(qual_out.read_text(encoding="utf-8"))
            self.assertEqual(qual_data["passed"], 5)
            self.assertEqual(qual_data["fixed"], 5)
            self.assertEqual(qual_data["known_repro"], 1)
            self.assertEqual(qual_data["unexpected_fail"], 0)
            fill_case = next(c for c in qual_data["cases"] if c["case"] == "fill_minus_one")
            self.assertEqual(fill_case["status"], "known_repro")
            self.assertFalse(fill_case["passed"])
            self.assertTrue(fill_case["known_repro"])

            repro_out = tmp_path / "repro.json"
            repro = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(REPRO_RUN_PY),
                    "--smoke",
                    "--allow-known-repros",
                    "--prpl",
                    str(fake_prpl),
                    "--out",
                    str(repro_out),
                ],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(repro.returncode, 0, repro.stderr)
            repro_data = json.loads(repro_out.read_text(encoding="utf-8"))
            self.assertEqual(repro_data["passed"], 5)
            self.assertEqual(repro_data["fixed"], 5)
            self.assertEqual(repro_data["known_repro"], 1)
            fill_case_repro = next(c for c in repro_data["cases"] if c["case"] == "fill_minus_one")
            self.assertFalse(fill_case_repro["passed"])
            self.assertTrue(fill_case_repro["known_repro"])


if __name__ == "__main__":
    unittest.main()
