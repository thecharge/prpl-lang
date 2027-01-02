"""Contract tests closing CI-01 through CI-09 audit findings."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import local_limiter  # noqa: E402
import release_base  # noqa: E402
import release_budget  # noqa: E402
import release_pipeline  # noqa: E402

SHA_USES_RE = re.compile(r"^[^@]+@[0-9a-f]{40}$")
INPUT_EXPR_RE = re.compile(r"\$\{\{\s*inputs\.")


def _prpl_bin() -> Path:
    for rel in ("target/debug/prpl", "target/release/prpl"):
        cand = ROOT / rel
        if cand.is_file():
            return cand
    raise RuntimeError("prpl CLI binary not found in target/debug or target/release")


def _build_fresh_prpl_task(out_path: Path) -> Path:
    subprocess.run(
        [str(_prpl_bin()), "build", "--level", "3", "examples/prpl_task/main.prpl", "-o", str(out_path)],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    return out_path


class CiAuditContractTests(unittest.TestCase):
    @classmethod
    def fresh_runner(cls):
        if not hasattr(cls, "_runner"):
            directory = cls.enterClassContext(tempfile.TemporaryDirectory())
            cls._runner = _build_fresh_prpl_task(Path(directory) / "prpl-task")
        return cls._runner

    def test_ci01_taskfile_valid_yaml_and_prpl_task_list(self):
        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        self.assertIsInstance(doc, dict)
        tasks = doc.get("tasks") or {}
        for name in ("gate-perf", "graph-gates-final", "verify-gates", "verify-all"):
            self.assertIn(name, tasks)
        runner = self.fresh_runner()
        proc = subprocess.run(
            [str(runner), "--list", "-t", str(ROOT / "Taskfile.yml")],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr or proc.stdout)
        listed = [ln for ln in proc.stdout.splitlines() if ln.strip().startswith("*")]
        self.assertGreaterEqual(len(listed), 35)

    def test_sqlite_planner_and_native_runner_agree_on_task_receipts(self):
        runner = self.fresh_runner()
        cli = _prpl_bin()
        work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        env = dict(os.environ, HOME=str(work), PRPL_BIN=str(cli), PRPL_NO_CACHE="0")
        (work / "Cargo.toml").write_text('[workspace]\nmembers = []\n[workspace.package]\nversion = "0.0.0"\n')
        (work / "VERSION").write_text("0.0.0\n")
        source = work / "src.txt"
        source.write_text("first")
        (work / "Taskfile.yml").write_text(
            "version: '3'\nmethod: hypergraph\ntasks:\n  gate-mutations:\n"
            "    sources:\n      - src.txt\n    cmds:\n      - echo ran >> runs\n")

        def execute(cold="0"):
            subprocess.run([runner, "gate-mutations"], cwd=work, env=dict(env, PRPL_NO_CACHE=cold),
                           capture_output=True, check=True, timeout=30)
            return (work / "runs").read_text().splitlines()

        def planner_hit():
            plan = subprocess.run([cli, "graph", "release-plan", "--json"], cwd=work, env=env,
                                  capture_output=True, text=True, timeout=30)
            self.assertIn(plan.returncode, (0, 1), plan.stderr)
            return "gate-mutations" in json.loads(plan.stdout)["cached_tasks"]

        self.assertEqual(len(execute()), 1)
        self.assertTrue(planner_hit())
        self.assertEqual(len(execute()), 1)
        self.assertEqual(len(execute("1")), 2)
        source.write_text("second")
        self.assertFalse(planner_hit())
        self.assertEqual(len(execute()), 3)
        self.assertTrue(planner_hit())
        receipt, = (work / ".task/receipts").glob("*.json")
        payload = json.loads(receipt.read_text())
        payload["receipt_digest"] = "0" * 64
        receipt.write_text(json.dumps(payload))
        self.assertFalse(planner_hit())
        self.assertEqual(len(execute()), 4)
        self.assertTrue(planner_hit())
        taskfile = work / "Taskfile.yml"
        taskfile.write_text(taskfile.read_text().replace("echo ran", "echo updated"))
        status = subprocess.run([runner, "--status", "-t", "Taskfile.yml", "gate-mutations"],
                                cwd=work, env=env, capture_output=True, timeout=30)
        self.assertNotEqual(status.returncode, 0)
        self.assertEqual(execute(), ["ran"] * 4 + ["updated"])

    def test_ci02_clean_checkout_orchestration_and_final_strict_gate(self):
        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        tasks = doc["tasks"]
        for pre_task in ("preflight", "post-package-preflight", "gate-standards"):
            cmds = "\n".join(str(c) for c in tasks[pre_task].get("cmds", []))
            self.assertNotIn("graph gates --strict", cmds, f"{pre_task} must not run strict gates before producers")
        self.assertIn("graph index", "\n".join(str(c) for c in tasks["post-package-preflight"]["cmds"]))
        verify_cmds = tasks["verify-gates"]["cmds"]
        self.assertEqual(verify_cmds[-2], {"task": "gate-perf"})
        self.assertEqual(verify_cmds[-1], {"task": "graph-gates-final"})
        self.assertIn("graph gates --strict", "\n".join(str(c) for c in tasks["graph-gates-final"]["cmds"]))

        clean_plan = {
            "gates_passed": False,
            "gate_violations": 70,
            "hard_violations": 0,
            "dirty_tasks": ["gate-standards", "gate-rust", "gate-perf"],
            "requires_package_rebuild": False,
            "requires_site_rebuild": False,
            "changed_files": [],
        }
        args = release_pipeline.parse_args([])
        calls: list[list[str]] = []
        with (
            patch.object(release_pipeline, "resolve_task_bin", return_value="/fake/prpl-task"),
            patch.object(release_pipeline, "run", side_effect=lambda cmd, **kw: calls.append(cmd)),
            patch.object(release_pipeline, "enforce_strict_gates") as mock_strict,
        ):
            release_pipeline.prepare_artifacts(args, "/fake/prpl", clean_plan, "v1.0.0-alpha.8.9", cold=False)
        self.assertIn(["/fake/prpl", "graph", "index"], calls)
        self.assertGreaterEqual(len(calls), 4)
        mock_strict.assert_called_once_with("/fake/prpl")

        hard_fail_plan = dict(clean_plan, hard_violations=1)
        with self.assertRaises(SystemExit):
            release_pipeline.prepare_artifacts(args, "/fake/prpl", hard_fail_plan, "v1.0.0-alpha.8.9", cold=False)

    def test_ci03_cross_release_cbom_clean_root_contract(self):
        self.assertFalse((ROOT / "pkg.toml").exists(), "repo root must not rely on a dummy root pkg.toml")
        wf = yaml.safe_load((ROOT / ".github/workflows/cross-release.yml").read_text(encoding="utf-8"))
        steps = wf["jobs"]["build-matrix"]["steps"]
        cbom_step = next(s for s in steps if s.get("name") == "Generate CycloneDX 1.6 CBOM")
        run_script = cbom_step["run"]
        self.assertIn("scripts/release_cbom.py", run_script)
        evidence = next(s for s in steps if s.get("name") == "Emit per-platform verification evidence")
        self.assertIn("release_cbom.verify_platform(", evidence["run"])
        self.assertNotIn("len(cbom_refs) > 0", evidence["run"])
        match = re.search(r'audit --cbom "\$CBOM_OUT"\s+(\S+)', run_script)
        self.assertIsNotNone(match, f"missing audit --cbom command in:\n{run_script}")
        target_pkg = match.group(1)
        self.assertNotEqual(target_pkg, ".", "CBOM audit must target a real package with pkg.toml")

        with tempfile.TemporaryDirectory() as td:
            out_cbom = Path(td) / "release.cbom.cdx.json"
            proc = subprocess.run(
                [str(_prpl_bin()), "audit", "--cbom", str(out_cbom), target_pkg],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr or proc.stdout)
            doc = json.loads(out_cbom.read_text(encoding="utf-8"))
            self.assertEqual(doc.get("bomFormat"), "CycloneDX")
            self.assertEqual(doc.get("specVersion"), "1.6")
            components = doc.get("components")
            self.assertIsInstance(components, list)
            self.assertGreater(len(components), 0)
            self.assertTrue(all(c.get("bom-ref") for c in components))

    def test_ci05_release_base_pin_and_site_guard_fail_closed(self):
        pin = release_base.read_pin()
        self.assertEqual(pin["tag"], "v1.0.0-alpha.8.8")
        expected_commit = subprocess.check_output(
            ["git", "rev-parse", "v1.0.0-alpha.8.8^{commit}"], cwd=ROOT, text=True
        ).strip()
        self.assertEqual(pin["commit"], expected_commit)
        self.assertEqual(release_base.previous_commit(), expected_commit)

        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        guard_cmd = "\n".join(str(c) for c in doc["tasks"]["release-site"]["cmds"])
        self.assertIn("git rev-parse --verify --quiet origin/main", guard_cmd)
        self.assertNotIn("git diff --name-only origin/main..HEAD 2>/dev/null || true", guard_cmd)

    def test_ci07_prpl_task_shared_deadline_enforcement(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            runner = self.fresh_runner()
            (work / "input.txt").write_text("seed\n", encoding="utf-8")
            marker = work / "after_timeout.txt"
            taskfile = work / "Taskfile.yml"
            taskfile.write_text(
                "version: '3'\n"
                "tasks:\n"
                "  slow_leaf:\n"
                "    method: checksum\n"
                "    sources: [input.txt]\n"
                "    cmds:\n"
                "      - sleep 4\n"
                f"      - echo BREACHED > {marker}\n",
                encoding="utf-8",
            )
            t0 = time.monotonic()
            proc = subprocess.run(
                [str(runner), "-t", str(taskfile), "--sla", "1", "slow_leaf"],
                cwd=work,
                capture_output=True,
                text=True,
            )
            elapsed = time.monotonic() - t0
            self.assertNotEqual(proc.returncode, 0, "timed-out leaf task must fail")
            self.assertLess(elapsed, 3.0, f"process group was not terminated promptly ({elapsed:.2f}s)")
            self.assertFalse(marker.exists(), "subsequent command must never execute after timeout")
            receipts_dir = work / ".task" / "receipts"
            self.assertFalse(
                receipts_dir.is_dir() and any(receipts_dir.iterdir()),
                "timed-out task must never write a pass receipt",
            )

    def test_ci08_release_pipeline_parallel_waves_and_exclusive_perf(self):
        all_dirty = ["package", *release_pipeline.MANDATORY_GATE_POLICY.keys()]
        waves = release_pipeline.partition_dirty_waves(all_dirty)
        self.assertEqual(len(waves), 4)
        self.assertEqual((len(waves[0][0]), waves[0][1]), (6, True))
        self.assertEqual((len(waves[1][0]), waves[1][1]), (2, True))
        self.assertEqual((len(waves[2][0]), waves[2][1]), (4, True))
        self.assertEqual(waves[3], (["gate-perf"], False))

        doc = yaml.safe_load((ROOT / "Taskfile.yml").read_text(encoding="utf-8"))
        desc = doc["tasks"]["verify-all"]["desc"]
        self.assertIn("13", desc)
        self.assertIn("package", desc)
        self.assertNotIn("11", desc)

    def test_ci09_client_and_gpu_workflows_filtering_caching_and_pinning(self):
        for rel, input_key, expected_jobs in (
            (
                ".github/workflows/client-verify.yml",
                "inputs.target_suite",
                {"linux-xvfb-lavapipe", "macos-universal-dylib", "ios-simulator", "android-kvm-avd", "windows-warp"},
            ),
            (
                ".github/workflows/gpu-ci.yml",
                "inputs.verify_profile",
                {"linux-gpu-tier1-tier2", "windows-warp-dx12", "macos-msl-compile"},
            ),
        ):
            wf = yaml.safe_load((ROOT / rel).read_text(encoding="utf-8"))
            jobs = wf["jobs"]
            self.assertEqual(set(jobs.keys()), expected_jobs, rel)
            for jname, job in jobs.items():
                self.assertIn(input_key, str(job.get("if", "")), f"{rel}:{jname} missing {input_key} filter")
                has_cache = False
                for step in job.get("steps", []):
                    uses = step.get("uses")
                    if uses:
                        self.assertRegex(uses, SHA_USES_RE, f"{rel}:{jname} unpinned action {uses}")
                        if uses.startswith("actions/cache@"):
                            has_cache = True
                            key = str((step.get("with") or {}).get("key", ""))
                            self.assertIn("Cargo.lock", key, f"{rel}:{jname} cache key missing Cargo.lock")
                            self.assertIn("runner.os", key, f"{rel}:{jname} cache key missing runner.os")
                    run_block = step.get("run") or ""
                    self.assertIsNone(
                        INPUT_EXPR_RE.search(run_block),
                        f"{rel}:{jname} must not interpolate inputs.* directly in run:",
                    )
                self.assertTrue(has_cache, f"{rel}:{jname} missing actions/cache step")

    def test_release_budget_allocations_and_fail_closed_overrun(self):
        total = sum(sec for _, sec in release_budget.RELEASE_STAGE_BUDGETS)
        self.assertEqual(total, 1200)
        self.assertEqual(release_budget.TOTAL_RELEASE_BUDGET_SECONDS, 1200)
        self.assertEqual(release_budget.STAGE_BUDGET_MAP["final_cleanup"], 60)
        self.assertEqual(release_budget.STAGE_BUDGET_MAP["reserve"], 30)
        self.assertEqual(release_budget.MILESTONE_TARGETS["locally_qualified"], 570)
        self.assertEqual(release_budget.MILESTONE_TARGETS["live_and_verified"], 1020)
        self.assertEqual(release_budget.MILESTONE_TARGETS["release_complete"], 1200)

        tracker = release_budget.ReleaseBudgetTracker(total_budget_s=1200, started_at=100.0)
        self.assertEqual(tracker.effective_stage_sla("mutations_and_tests", 1200, now=130.0), 300)
        self.assertEqual(tracker.effective_stage_sla("package_and_rehearsal", 1200, now=1150.0), 90)
        with self.assertRaises(SystemExit) as ctx:
            tracker.effective_stage_sla("publish", 45, now=1245.0)
        self.assertIn("20-minute budget exceeded", str(ctx.exception))
        self.assertEqual(tracker.decision(now=1299.0), "qualified_within_target")
        self.assertEqual(tracker.decision(now=1300.0), "complete_but_late")

    def test_local_limiter_thermal_and_scope_guards(self):
        self.assertTrue(local_limiter.start_problem(80.0, []))
        self.assertTrue(local_limiter.start_problem(None, []))
        self.assertTrue(local_limiter.start_problem(65.0, [4242]))
        self.assertEqual(local_limiter.start_problem(79.5, []), "")
        self.assertEqual(local_limiter.thermal_strikes(89.9, 1), 0)
        self.assertEqual(local_limiter.thermal_strikes(90.0, 0), 1)
        self.assertEqual(local_limiter.thermal_strikes(None, 1), 2)

        for bad_unit in ("prpl", "prpl-local-*.scope", "other.scope", ""):
            with self.assertRaises(RuntimeError):
                local_limiter.stop_scope(bad_unit)

        with tempfile.TemporaryDirectory() as td:
            with local_limiter.acquire_lock(Path(td)):
                with self.assertRaises(RuntimeError):
                    local_limiter.acquire_lock(Path(td))

        class _FakeProc:
            def wait(self, timeout):
                raise subprocess.TimeoutExpired("fixture", timeout)

        temps = iter([90.0, 88.0, 91.0, 92.0])
        stopped: list[str] = []
        code = local_limiter.watch_process(_FakeProc(), "prpl-local-" + "a" * 24 + ".scope", lambda: next(temps), stopped.append)
        self.assertEqual(code, 75)
        self.assertEqual(len(stopped), 1)

        with (
            patch.object(local_limiter, "read_cpu_temp", return_value=92.0),
            patch.object(local_limiter, "active_mutators", return_value=[]),
            patch.object(subprocess, "Popen") as mock_popen,
        ):
            self.assertEqual(local_limiter.launch(["--", "true"]), 75)
            mock_popen.assert_not_called()


if __name__ == "__main__":
    unittest.main()
