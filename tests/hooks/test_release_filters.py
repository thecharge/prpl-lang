"""Verify selective test exclusion and granular benchmark execution filters."""

import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILTERS = ROOT / "scripts/release_filters.sh"


def run_filter(call, env_updates):
    env = dict(os.environ)
    env.pop("PRPL_EXCLUDE_TESTS", None)
    env.pop("PRPL_BENCH_MODE", None)
    env.update(env_updates)
    return subprocess.run(
        ["bash", "-euo", "pipefail", "-c", f'source "{FILTERS}" && {call}'],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
    )


class ReleaseFilterTests(unittest.TestCase):
    def test_exclude_tests_csv(self):
        self.assertEqual(run_filter("prpl_should_run_test fuzz", {}).returncode, 0)
        res = run_filter("prpl_should_run_test fuzz", {"PRPL_EXCLUDE_TESTS": "playwright, fuzz"})
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("SKIP test", res.stdout)
        self.assertEqual(
            run_filter("prpl_should_run_test nextest", {"PRPL_EXCLUDE_TESTS": "playwright,fuzz"}).returncode,
            0,
        )

    def test_bench_modes(self):
        self.assertEqual(run_filter("prpl_should_run_bench http-ping", {}).returncode, 0)
        self.assertEqual(run_filter("prpl_should_run_bench http-ping", {"PRPL_BENCH_MODE": "all"}).returncode, 0)
        self.assertNotEqual(run_filter("prpl_should_run_bench http-ping", {"PRPL_BENCH_MODE": "none"}).returncode, 0)
        self.assertEqual(
            run_filter("prpl_should_run_bench http-ping", {"PRPL_BENCH_MODE": "vector_db,http-ping"}).returncode,
            0,
        )
        self.assertNotEqual(
            run_filter("prpl_should_run_bench http-ping", {"PRPL_BENCH_MODE": "vector_db"}).returncode,
            0,
        )


if __name__ == "__main__":
    unittest.main()
