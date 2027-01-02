#!/usr/bin/env python3
"""Tests for PRPL 20-minute release plan Items 07 through 11.

Covers:
- Item 07: Taskfile.yml <-> release_pipeline.py (GATE_EXECUTION_WAVES) 100% parity & resource preflight
- Item 08: Source-only preflight ahead of dual clean-root package builds & 180 s budget accounting
- Item 09: Ownership-based cleanup & sentinel preservation across success, failure, cancellation, timeout
- Items 10 & 11: Isolated local rehearsal harness & §9 timing verdict aggregation
"""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import release_budget  # noqa: E402
import release_cleanup  # noqa: E402
import release_pipeline  # noqa: E402
import release_rehearsal  # noqa: E402


def _fake_statvfs(free_bytes: int, total_bytes: int, free_inodes: int, total_inodes: int = 1_000_000):
    frsize = 4096
    blocks = total_bytes // frsize
    bavail = free_bytes // frsize
    return type(
        "_StatVfs",
        (),
        {
            "f_frsize": frsize,
            "f_blocks": blocks,
            "f_bfree": bavail,
            "f_bavail": bavail,
            "f_files": total_inodes,
            "f_favail": free_inodes,
        },
    )()


class Item07UnifiedSchedulingAndResourcePreflightTests(unittest.TestCase):
    def test_taskfile_and_release_pipeline_gate_obligations_100_percent_parity(self):
        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        tasks = doc["tasks"]

        taskfile_waves = (
            tuple(tasks["verify-wave-1"]["deps"]),
            tuple(tasks["verify-wave-2a"]["deps"]),
            tuple(tasks["verify-wave-2b"]["deps"]),
            ("gate-perf",),
        )
        pipeline_waves = tuple(wave for wave, _ in release_pipeline.GATE_EXECUTION_WAVES)
        self.assertEqual(taskfile_waves, pipeline_waves)

        expanded_verify_gates: list[str] = []
        for cmd in tasks["verify-gates"]["cmds"]:
            if isinstance(cmd, dict) and "task" in cmd:
                tname = cmd["task"]
                expanded_verify_gates.extend(tasks[tname].get("deps") or [tname])
        verify_gate_names = {g for g in expanded_verify_gates if g.startswith("gate-")}
        self.assertEqual(verify_gate_names, set(release_pipeline.MANDATORY_GATES))

        expanded_verify_all: list[str] = []
        for cmd in tasks["verify-all"]["cmds"]:
            if isinstance(cmd, dict) and "task" in cmd:
                tname = cmd["task"]
                expanded_verify_all.extend(tasks[tname].get("deps") or [tname])
        verify_all_gate_names = {g for g in expanded_verify_all if g.startswith("gate-")}
        self.assertEqual(verify_all_gate_names, set(release_pipeline.MANDATORY_GATES))

        self.assertIn("release-preflight-resources", tasks)
        self.assertEqual(tasks["verify-gates"]["cmds"][0], {"task": "release-preflight-resources"})

    def test_preflight_resources_enforces_disk_inodes_shm_clean_and_ownership(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            shm = work / "shm"
            shm.mkdir()
            manifests = work / "runs"
            manifests.mkdir()

            healthy = _fake_statvfs(50 * 1024**3, 100 * 1024**3, 500_000)
            with patch.object(release_cleanup.os, "statvfs", return_value=healthy):
                inv = release_cleanup.preflight_resources(
                    work,
                    shm_path=shm,
                    run_clean_verify=False,
                    active_manifests_dir=manifests,
                    candidate_scratch_dir=manifests / "run-a",
                )
            self.assertTrue(inv["ok"])
            self.assertEqual(inv["errors"], [])

            # Low disk bytes rejected.
            low_disk = _fake_statvfs(100 * 1024**2, 100 * 1024**3, 500_000)
            with patch.object(release_cleanup.os, "statvfs", return_value=low_disk):
                with self.assertRaisesRegex(SystemExit, "insufficient disk space"):
                    release_cleanup.preflight_resources(work, shm_path=shm, run_clean_verify=False)

            # High disk usage (>= 95%) rejected.
            full_disk = _fake_statvfs(4 * 1024**3, 100 * 1024**3, 500_000)
            with patch.object(release_cleanup.os, "statvfs", return_value=full_disk):
                with self.assertRaisesRegex(SystemExit, "filesystem usage too high"):
                    release_cleanup.preflight_resources(work, shm_path=shm, run_clean_verify=False)

            # Low free inodes rejected.
            low_inodes = _fake_statvfs(50 * 1024**3, 100 * 1024**3, 500)
            with patch.object(release_cleanup.os, "statvfs", return_value=low_inodes):
                with self.assertRaisesRegex(SystemExit, "insufficient free inodes"):
                    release_cleanup.preflight_resources(work, shm_path=shm, run_clean_verify=False)

            # Unavailable /dev/shm rejected.
            with patch.object(release_cleanup.os, "statvfs", return_value=healthy):
                with self.assertRaisesRegex(SystemExit, "shared memory mount unavailable"):
                    release_cleanup.preflight_resources(work, shm_path=work / "no-shm", run_clean_verify=False)

            # Conflicting active run ownership refuses to start (never reclaims another run's files).
            other_dir = manifests / "other-run"
            other_dir.mkdir()
            (manifests / "other-run.ownership.json").write_text(
                json.dumps(
                    {
                        "run_id": "other-run",
                        "owner_pid": os.getpid(),
                        "status": "active",
                        "scratch_dir": str(other_dir),
                        "owned_paths": [str(other_dir)],
                    }
                ),
                encoding="utf-8",
            )
            with patch.object(release_cleanup.os, "statvfs", return_value=healthy):
                with self.assertRaisesRegex(SystemExit, "uncertain ownership"):
                    release_cleanup.preflight_resources(
                        work,
                        shm_path=shm,
                        run_clean_verify=False,
                        active_manifests_dir=manifests,
                        candidate_scratch_dir=other_dir,
                    )
            self.assertTrue(other_dir.is_dir(), "other run's scratch dir must never be reclaimed")


class Item08PackagingOrderTests(unittest.TestCase):
    def test_taskfile_package_runs_source_preflight_before_dual_build(self):
        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        tasks = doc["tasks"]
        self.assertIn("package-preflight", tasks)
        pkg_cmds = tasks["package"]["cmds"]
        self.assertEqual(pkg_cmds[0], {"task": "package-preflight"})
        self.assertTrue(any("scripts/package_release.sh" in str(c) for c in pkg_cmds[1:]))

        step_cmds = [" ".join(cmd) for _, cmd in release_cleanup.SOURCE_ONLY_PREFLIGHT_STEPS]
        for expected in (
            "scripts/sync_version.py --check",
            "scripts/render_package_manifests.py --check",
            "tooling/standards/check.py",
            "tooling/standards/hygiene.py",
            "tooling/standards/complexity.py",
        ):
            self.assertTrue(any(expected in c for c in step_cmds), f"missing source preflight check: {expected}")

    def test_source_preflight_failure_aborts_before_dual_build_and_tracks_180s_budget(self):
        plan = {
            "gates_passed": False,
            "gate_violations": 1,
            "structural_gate_violations": 0,
            "missing_evidence_violations": 1,
            "dirty_tasks": ["package", "gate-rust"],
            "cached_tasks": [],
            "gate_plans": [],
            "authorization": "pending",
            "requires_package_rebuild": True,
            "requires_site_rebuild": False,
            "changed_files": [],
        }
        args = release_pipeline.parse_args([])
        budget = release_budget.ReleaseBudgetTracker()
        self.assertEqual(release_budget.STAGE_BUDGET_MAP["package_and_rehearsal"], 180)

        def fail_on_hygiene(cmd, **_kw):
            if any("hygiene.py" in str(part) for part in cmd):
                raise SystemExit("hygiene violation in source")

        prev_budget = release_pipeline._ACTIVE_BUDGET
        release_pipeline._ACTIVE_BUDGET = budget
        try:
            with (
                patch.object(release_pipeline, "resolve_task_bin", return_value="/fake/prpl-task"),
                patch.object(release_pipeline, "run", side_effect=fail_on_hygiene),
                patch.object(release_pipeline.release_schedule, "execute") as mock_exec,
            ):
                with self.assertRaisesRegex(SystemExit, "hygiene violation"):
                    release_pipeline.prepare_artifacts(args, "/fake/prpl", plan, "v1.0.0", cold=False)
                mock_exec.assert_not_called()
        finally:
            release_pipeline._ACTIVE_BUDGET = prev_budget

        self.assertIn("package_and_rehearsal", budget.stages)
        self.assertLess(budget.stages["package_and_rehearsal"], 5.0)


class Item09OwnershipCleanupSentinelTests(unittest.TestCase):
    def test_sentinel_files_and_preserved_db_untouched_across_all_4_termination_modes(self):
        for outcome in ("success", "failure", "cancelled", "timeout"):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as td:
                work = Path(td)
                qual_db = work / "target" / "qualification" / "prpl-hypergraph.sqlite"
                qual_db.parent.mkdir(parents=True)
                qual_db.write_bytes(b"sqlite-qualification-db-bytes")
                qual_sha = hashlib.sha256(qual_db.read_bytes()).hexdigest()

                receipts = work / "target" / "delivery" / "release-receipts.jsonl"
                receipts.parent.mkdir(parents=True)
                receipts.write_text('{"task":"gate-standards"}\n', encoding="utf-8")
                receipts_sha = hashlib.sha256(receipts.read_bytes()).hexdigest()

                sibling_sentinel = work / "unrelated-agent-sentinel.txt"
                sibling_sentinel.write_text(f"keep-intact-{outcome}\n", encoding="utf-8")
                sibling_sha = hashlib.sha256(sibling_sentinel.read_bytes()).hexdigest()

                runs_dir = work / "target" / "release-runs"
                runs_dir.mkdir(parents=True)
                runs_sentinel = runs_dir / "other-agent-sentinel.txt"
                runs_sentinel.write_text("other-agent-file\n", encoding="utf-8")
                runs_sentinel_sha = hashlib.sha256(runs_sentinel.read_bytes()).hexdigest()

                ownership = release_cleanup.ReleaseRunOwnership(work, scratch_root=runs_dir)
                sub = ownership.create_scratch_subdir("build-scratch")
                scratch_file = sub / "artifact.tmp"
                scratch_file.write_bytes(b"x" * 4096)
                ownership.register_path(scratch_file)

                proc = None
                if outcome in ("cancelled", "timeout"):
                    proc = subprocess.Popen(
                        ["sleep", "30"],
                        start_new_session=os.name == "posix",
                    )
                    ownership.register_pid(proc.pid)

                proof = ownership.cleanup(outcome)
                self.assertEqual(proof["outcome"], outcome)
                self.assertEqual(proof["status"], "clean", proof)
                self.assertEqual(proof["owned_leftovers"], 0)
                self.assertEqual(proof["surviving_pids"], [])
                self.assertIsInstance(proof["disk_delta_bytes"], int)

                # Owned paths must be gone.
                self.assertFalse(scratch_file.exists())
                self.assertFalse(ownership.scratch_dir.exists())
                if proc is not None:
                    proc.wait(timeout=2)
                    self.assertFalse(release_cleanup._pid_is_alive(proc.pid))

                # Unrelated sentinels and preserved DB/receipts must be 100% untouched.
                self.assertEqual(hashlib.sha256(qual_db.read_bytes()).hexdigest(), qual_sha)
                self.assertEqual(hashlib.sha256(receipts.read_bytes()).hexdigest(), receipts_sha)
                self.assertEqual(hashlib.sha256(sibling_sentinel.read_bytes()).hexdigest(), sibling_sha)
                self.assertEqual(hashlib.sha256(runs_sentinel.read_bytes()).hexdigest(), runs_sentinel_sha)

    def test_ownership_refuses_protected_paths(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            ownership = release_cleanup.ReleaseRunOwnership(work, scratch_root=work / "runs")
            try:
                for rel in ("target/qualification", "target/delivery", "dist", ".git", "VERSION"):
                    with self.assertRaises(ValueError):
                        ownership.register_path(work / rel)
                with self.assertRaises(ValueError):
                    ownership.register_path(work)
            finally:
                ownership.cleanup("success")


class Item10And11RehearsalAndTimingVerdictTests(unittest.TestCase):
    def test_aggregate_timing_verdict_never_drops_slow_or_failed_attempts(self):
        records = [
            {"run_id": "r1", "scenario": "warm", "status": "passed", "total_seconds": 120.0, "deadline_met": True},
            {"run_id": "r2", "scenario": "warm", "status": "passed", "total_seconds": 1350.0, "deadline_met": False},
            {
                "run_id": "r3",
                "scenario": "fault",
                "status": "failed",
                "total_seconds": 50.0,
                "deadline_met": False,
                "failure_reason": "injected failure",
            },
        ]
        verdict = release_rehearsal.aggregate_timing_verdict(records, budget_seconds=1200, is_rehearsal=False)
        self.assertEqual(verdict["attempts_total"], 3)
        self.assertEqual(verdict["attempts_failed"], 2)
        self.assertEqual(verdict["worst_s"], 1350.0)
        self.assertEqual(verdict["median_s"], 120.0)
        self.assertFalse(verdict["deadline_met"])
        self.assertEqual(verdict["verdict"], "blocked")
        self.assertEqual(len(verdict["failures"]), 2)

        late_only = [
            {"run_id": "r1", "scenario": "live", "status": "passed", "total_seconds": 1250.0, "deadline_met": False},
        ]
        late_verdict = release_rehearsal.aggregate_timing_verdict(late_only, budget_seconds=1200, is_rehearsal=False)
        self.assertEqual(late_verdict["verdict"], "complete_but_late")
        self.assertFalse(late_verdict["deadline_met"])

        ok_live = [
            {"run_id": "r1", "scenario": "live", "status": "passed", "total_seconds": 980.0, "deadline_met": True},
        ]
        ok_verdict = release_rehearsal.aggregate_timing_verdict(ok_live, budget_seconds=1200, is_rehearsal=False)
        self.assertEqual(ok_verdict["verdict"], "qualified_within_target")
        self.assertTrue(ok_verdict["deadline_met"])

        partial = release_rehearsal.aggregate_timing_verdict(
            ok_live, budget_seconds=1200, is_rehearsal=False, partially_live_endpoints=["gh-pages"]
        )
        self.assertEqual(partial["verdict"], "partially_live")

    def test_local_rehearsal_harness_records_all_scenarios_and_verdict(self):
        with patch.object(
            release_cleanup,
            "run_source_preflight",
            return_value={"status": "passed", "steps_s": {"mock": 0.01}, "total_seconds": 0.01},
        ):
            report = release_rehearsal.run_local_rehearsal(ROOT, budget_seconds=1200)

        self.assertTrue(report["is_rehearsal"])
        self.assertEqual(report["mode"], "local")
        self.assertEqual(report["budget_seconds"], 1200)
        self.assertEqual(report["verdict"], "unproven")
        self.assertEqual(report["attempts_total"], 5)
        self.assertEqual(report["attempts_failed"], 0)
        self.assertTrue(report["deadline_met"])
        self.assertGreater(len(report["run_id"]), 10)
        self.assertGreaterEqual(len(report["commit"]), 7)
        self.assertIn("median_s", report)
        self.assertIn("worst_s", report)
        self.assertIn("stage_seconds", report)

        names = [s["scenario"] for s in report["scenarios"]]
        self.assertEqual(
            names,
            [
                "warm_unchanged",
                "doc_only_scope",
                "fault_missing_base",
                "fault_timeout",
                "fault_failed_cleanup_sentinel",
            ],
        )
        for scenario in report["scenarios"]:
            self.assertEqual(scenario["status"], "passed", scenario)
            self.assertEqual(scenario["cleanup_proof"]["owned_leftovers"], 0)


if __name__ == "__main__":
    unittest.main()
