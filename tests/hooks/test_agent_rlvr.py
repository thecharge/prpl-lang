#!/usr/bin/env python3
"""Unit tests for the Agent Shift-Left & Anti-Reward-Hacking RLVR gate."""

from __future__ import annotations

from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import verify_agent_rlvr as rlvr  # noqa: E402


def seed_db(path: Path, unit_rows: list[tuple[str, str, int]], mut_rows: list[tuple[str, str, int, int]]) -> None:
    conn = sqlite3.connect(path)
    conn.execute("CREATE TABLE v_unit_tests (crate_name TEXT, status TEXT, is_fresh INTEGER)")
    conn.execute("CREATE TABLE v_mutants (crate_name TEXT, status TEXT, is_fresh INTEGER, kill_pct INTEGER)")
    conn.executemany("INSERT INTO v_unit_tests VALUES (?, ?, ?)", unit_rows)
    conn.executemany("INSERT INTO v_mutants VALUES (?, ?, ?, ?)", mut_rows)
    conn.commit()
    conn.close()


class TestAgentRlvr(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.db = Path(self.tmp.name) / "hypergraph.sqlite"
        seed_db(
            self.db,
            [("prpl-mcp", "ok", 1)],
            [("prpl-mcp", "ok", 1, 86)],
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_accepts_clean_shift_left_delivery(self) -> None:
        verdict = rlvr.evaluate_rlvr(
            root=ROOT,
            db_path=self.db,
            crates=["prpl-mcp"],
            allowed_prefixes=["crates/prpl-mcp/"],
            changed_files=["crates/prpl-mcp/tests/new_tests.rs"],
            diff_text="+++ b/crates/prpl-mcp/tests/new_tests.rs\n+#[test]\n+fn checks_edge() {}\n",
            run_standards=False,
        )
        self.assertEqual(verdict["verdict"], "ACCEPT")
        self.assertEqual(verdict["reward"], 1.0)
        self.assertEqual(verdict["penalty_count"], 0)

    def test_penalizes_ownership_breach(self) -> None:
        verdict = rlvr.evaluate_rlvr(
            root=ROOT,
            db_path=self.db,
            crates=["prpl-mcp"],
            allowed_prefixes=["crates/prpl-mcp/"],
            changed_files=["crates/prpl-opt/src/lib.rs"],
            diff_text="",
            run_standards=False,
        )
        self.assertEqual(verdict["verdict"], "REJECT_AND_PENALIZE")
        self.assertEqual(verdict["reward"], -1.0)
        self.assertTrue(any("R1_OWNERSHIP_BREACH" in p for p in verdict["penalties"]))

    def test_penalizes_reward_hacking_patterns(self) -> None:
        bad_diff = (
            "+++ b/crates/prpl-mcp/tests/a.rs\n"
            "+#[ignore]\n"
            "+++ b/policies/mutation-assurance.toml\n"
            "+locked = false\n"
        )
        verdict = rlvr.evaluate_rlvr(
            root=ROOT,
            db_path=self.db,
            crates=["prpl-mcp"],
            allowed_prefixes=[],
            changed_files=["crates/prpl-mcp/tests/a.rs", "security/release_baseline.json"],
            diff_text=bad_diff,
            run_standards=False,
        )
        self.assertEqual(verdict["verdict"], "REJECT_AND_PENALIZE")
        self.assertEqual(verdict["reward"], -1.0)
        joined = "\n".join(verdict["penalties"])
        self.assertIn("added_ignore_attr", joined)
        self.assertIn("policy_unlocked", joined)
        self.assertIn("baseline_modified", joined)

    def test_penalizes_stale_unit_or_below_80_mutants(self) -> None:
        weak_db = Path(self.tmp.name) / "weak.sqlite"
        seed_db(
            weak_db,
            [("prpl-pkg", "ok", 0)],
            [("prpl-pkg", "ok", 1, 74)],
        )
        verdict = rlvr.evaluate_rlvr(
            root=ROOT,
            db_path=weak_db,
            crates=["prpl-pkg"],
            allowed_prefixes=["crates/prpl-pkg/"],
            changed_files=["crates/prpl-pkg/src/lib.rs"],
            diff_text="",
            run_standards=False,
        )
        self.assertEqual(verdict["verdict"], "REJECT_AND_PENALIZE")
        joined = "\n".join(verdict["penalties"])
        self.assertIn("R4_UNIT_TEST_UNCACHED", joined)
        self.assertIn("R5_MUTATION_BELOW_GATE", joined)


if __name__ == "__main__":
    unittest.main()
