"""Release-driver failure paths, with no external publication or qualification writes."""

import contextlib
import io
import os
from pathlib import Path
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import check_mutation_evidence as mutation
import release_budget as clock
import release_cbom
import release_pipeline as pipeline
import release_schedule as schedule


def cold_plan():
    tasks = ["package", *pipeline.MANDATORY_GATE_POLICY]
    return dict(gates_passed=False, gate_violations=70, structural_gate_violations=0,
                missing_evidence_violations=70, dirty_tasks=tasks, cached_tasks=[],
                gate_plans=[dict(task=t, status="dirty") for t in tasks],
                authorization="pending", requires_package_rebuild=True, requires_site_rebuild=False)


class ReleaseScheduleTests(unittest.TestCase):
    def test_graph_contract(self):
        plan = cold_plan()
        schedule.validate_plan(plan, 1, pipeline.MANDATORY_GATES)
        schedule.check_blockers(plan)
        for changes in (dict(authorization="blocked"), dict(structural_gate_violations=1),
                        dict(missing_evidence_violations=69)):
            with self.assertRaises(SystemExit), patch.object(pipeline, "resolve_task_bin") as resolve:
                pipeline.prepare_artifacts(pipeline.parse_args([]), "prpl", dict(plan, **changes), "v1")
            resolve.assert_not_called()
        for code, changes in [(3, {}), (0, {}), (1, dict(dirty_tasks=["package"])),
                              (1, dict(gate_plans=[])), (1, dict(requires_package_rebuild=False))]:
            with self.assertRaises(SystemExit):
                schedule.validate_plan(dict(plan, **changes), code, pipeline.MANDATORY_GATES)

    def test_cold_mutations_once_before_package_shared_test_budget(self):
        now = [0]
        calls = []

        def run(cmd, **kwargs):
            if cmd[0] == "runner":
                self.assertIn("-f", cmd)
                self.assertEqual(kwargs["env"]["PRPL_NO_CACHE"], "1")
                calls.append((cmd[cmd.index("Taskfile.yml")+1:-2], int(cmd[-1])))
                now[0] += 10

        with patch.object(clock.time, "monotonic", side_effect=lambda: now[0]):
            budget = clock.ReleaseBudgetTracker()
            schedule.execute(run, "runner", cold_plan(), pipeline.parse_args([]), True, budget)
        self.assertEqual([s for _, s in calls], [300, 180, 290, 280, 270, 60])
        self.assertEqual(calls[0][0], ["gate-mutations"])
        self.assertEqual(calls[1][0], ["package"])
        self.assertEqual(calls[-1][0], ["gate-perf"])
        self.assertCountEqual([g for wave, _ in calls for g in wave], cold_plan()["dirty_tasks"])
        self.assertEqual(budget.stages["mutations_and_tests"], 40)

    def test_warm_hits_still_require_mutation_policy_and_strict(self):
        plan = dict(cold_plan(), gates_passed=True, gate_violations=0, missing_evidence_violations=0,
                    dirty_tasks=[], requires_package_rebuild=False)
        with patch.object(pipeline, "run") as run, patch.object(pipeline, "resolve_task_bin", return_value="runner"), \
                patch.object(pipeline, "enforce_strict_gates") as strict:
            pipeline.prepare_artifacts(pipeline.parse_args([]), "prpl", plan, "v1")
        self.assertIn("scripts/check_mutation_evidence.py", run.call_args_list[0].args[0])
        self.assertFalse(any(c.args[0][0] == "runner" for c in run.call_args_list))
        strict.assert_called_once_with("prpl")

    def test_strict_check_uses_rebuilt_candidate(self):
        candidate = str(ROOT / "target/release/prpl")
        with patch.object(pipeline, "run"), patch.object(pipeline, "resolve_task_bin", return_value="runner"), \
                patch.object(pipeline, "enforce_strict_gates") as strict:
            selected = pipeline.prepare_artifacts(pipeline.parse_args([]), "bootstrap", cold_plan(), "v1")
        strict.assert_called_once_with(candidate)
        self.assertEqual(selected, candidate)

    def test_mutation_failure_prevents_both_builds(self):
        for stop in ("gate-mutations", "scripts/check_mutation_evidence.py"):
            calls = []

            def run(cmd, **kwargs):
                calls.append(cmd)
                if stop in cmd:
                    raise SystemExit(stop)

            with self.assertRaisesRegex(SystemExit, stop):
                schedule.execute(run, "runner", cold_plan(), pipeline.parse_args([]), False, None)
            self.assertFalse(any("package" in c for c in calls))
        tasks = yaml.safe_load((ROOT / "Taskfile.yml").read_text())["tasks"]
        steps = tasks["verify-all"]["cmds"]
        self.assertEqual(steps[0], {"task": "gate-mutations"})
        self.assertIn("check_mutation_evidence.py", steps[1])
        self.assertEqual(steps[2], {"task": "package"})
        expanded = []
        for step in steps:
            if isinstance(step, dict):
                expanded.extend(tasks[step["task"]].get("deps") or [step["task"]])
        self.assertCountEqual([s for s in expanded if s.startswith("gate-")], pipeline.MANDATORY_GATES)

    def test_graph_hits_also_need_current_runner_commands_and_environment(self):
        hits = ["package", "gate-mutations", "gate-rust"]
        plan = dict(cold_plan(), dirty_tasks=[], cached_tasks=hits, requires_package_rebuild=False)
        for result in (0, 1):
            run = Mock(return_value=Mock(returncode=result))
            schedule.execute(run, "runner", plan, pipeline.parse_args([]), False, None)
            commands = [call.args[0] for call in run.call_args_list]
            self.assertEqual(commands[0], ["runner", "--status", "-t", "Taskfile.yml", *hits])
            actual = [cmd[3] for cmd in commands[1:] if cmd[0] == "runner"]
            self.assertEqual(actual, ["gate-mutations", "package", "gate-rust"] if result else [])
            self.assertFalse(any("-f" in cmd for cmd in commands))

    def test_missing_and_failed_mutations(self):
        members = mutation.tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["members"]
        inventory = [[Path(m).name] for m in members]
        for rows in ([inventory[:-1]], [inventory, [["prpl-cli", "error", 81, 0]]]):
            with patch.object(mutation, "query", side_effect=rows), self.assertRaises(SystemExit):
                mutation.check("fake")
        with patch.object(mutation, "query", side_effect=[inventory, []]) as query:
            mutation.check("fake")
        self.assertEqual(query.call_args.args[-1], mutation.mutation_policy())

    def test_overdue_run_cannot_publish_or_return_success(self):
        for delay in ("prepare_artifacts", "enforce_hypergraph_policies", "publish_artifacts"):
            now = [0]
            with contextlib.ExitStack() as stack:
                stack.enter_context(patch.object(clock.time, "monotonic", side_effect=lambda: now[0]))
                stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
                mocks = {name: stack.enter_context(patch.object(pipeline, name)) for name in (
                    "run", "resolve_prpl_bin", "query_release_plan", "prepare_artifacts",
                    "_require_candidate_digest", "enforce_release_receipts", "enforce_hypergraph_policies",
                    "publish_artifacts")}
                mocks["query_release_plan"].return_value = cold_plan()
                mocks[delay].side_effect = lambda *a, **kw: now.__setitem__(0, 1201)
                with self.assertRaisesRegex(SystemExit, "budget"):
                    pipeline.main([])
                if delay != "publish_artifacts":
                    mocks["publish_artifacts"].assert_not_called()
                self.assertIsNone(pipeline._ACTIVE_BUDGET)

    def test_seal_verification_is_read_only(self):
        with patch.object(pipeline, "_command", return_value=Mock(stdout="abc\n")), \
                patch.object(pipeline, "_require_candidate_digest", return_value="b" * 64), \
                patch.object(pipeline, "run", return_value=Mock(returncode=1)) as run, \
                patch.object(pipeline, "enforce_release_receipts") as receipts, \
                patch.object(pipeline, "publish_artifacts") as publish:
            self.assertEqual(pipeline.main(["--verify-seal", "--receipts", "audit.json"]), 1)
            receipts.assert_called_once()
            self.assertEqual(run.call_count, 1)
            self.assertEqual(Path(run.call_args.args[0][2]).name, "release_receipts.py")
            self.assertEqual(run.call_args.args[0][3:6], ["verify", "--commit", "abc"])
            publish.assert_not_called()
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                pipeline.main(["--verify-seal", "--bump", "2.0.0"])

    @unittest.skipUnless(os.name == "posix", "POSIX process groups")
    def test_owned_child_group_cannot_write_after_timeout(self):
        with tempfile.TemporaryDirectory() as td:
            budget = clock.ReleaseBudgetTracker()
            budget.record_stage("publish", 44.65)
            with self.assertRaisesRegex(SystemExit, "budget"), budget.stage("publish"):
                clock.run_bounded(budget, ["sh", "-c", "(sleep 0.6 && touch late) & touch start; wait"], cwd=td)
            self.assertTrue((Path(td) / "start").is_file())
            time.sleep(0.45)
            self.assertFalse((Path(td) / "late").exists())
            with self.assertRaises(SystemExit), budget.stage("publish"):
                self.fail("stage restarted after timeout")


class ReleaseInventoryTests(unittest.TestCase):
    def test_cbom_covers_staged_tools_and_rejects_swaps_before_tls_probe(self):
        with tempfile.TemporaryDirectory() as td:
            for name in release_cbom.TOOLS:
                (Path(td) / name).write_bytes(name.encode())
            binary = Path(td) / "prpl"
            doc = {"bomFormat": "CycloneDX", "specVersion": "1.6",
                   "metadata": {"component": {"name": "prpl-task", "version": "1"}},
                   "components": [{"type": "cryptographic-asset", "bom-ref": "crypto/sha-256"}]}
            with self.assertRaises(ValueError):
                release_cbom.bind_inventory(doc, binary, "linux", "2", [])
            release_cbom.bind_inventory(doc, binary, "linux", "1", [{"name": "sha2"}])
            self.assertEqual(doc["metadata"]["component"]["name"], "prpl")
            self.assertEqual([c["name"] for c in doc["components"][:3]], list(release_cbom.TOOLS[1:]))
            with patch.object(release_cbom, "probe_tls") as probe:
                release_cbom.verify_platform(doc, binary, "linux")
                binary.write_bytes(b"other")
                with self.assertRaisesRegex(ValueError, "differs"):
                    release_cbom.verify_platform(doc, binary, "linux")
                probe.assert_called_once_with(binary)

    def test_tls_receipt_requires_verification_capability(self):
        def fake_build(cmd, check):
            binary = cmd[-1]
            binary.write_bytes(b"fixture")
            Path(str(binary) + ".capabilities.json").write_text(
                '{"tls_provider":"dynamic-openssl","tls_capabilities":["tls1.3","client"]}')

        with patch.object(release_cbom.subprocess, "run", side_effect=fake_build), self.assertRaises(ValueError):
            release_cbom.probe_tls(Path("prpl"))
