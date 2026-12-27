"""Release obligations survive additions, reordering and reviewed replacement."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[2] / "scripts"
sys.path.insert(0, str(SCRIPTS))
from compare_release_stages import compare, complete, read_run, DELIVERY_SECONDS
from release_graph import FILES, batches, checked_batches, snapshot, validate, verify_order
from release_graph_fixture import rehearsal
from stage_cache import check_id


class ReleaseGraph(unittest.TestCase):
    def setUp(self):
        self.temp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.temp / "repo"
        self.tools = self.root / "scripts"
        self.tools.mkdir(parents=True)
        for name in (*FILES, "release_graph.py", "release_plan.prpl", "verify_release.sh", "release_toolchain.sh", "release_stages.py"):
            shutil.copy2(SCRIPTS / name, self.tools / name)
        self.plan, self.policy, self.checks = (self.tools / name for name in FILES)
        (self.root / "target/debug").mkdir(parents=True)
        (self.root / "target/debug/prpl").symlink_to(SCRIPTS.parent / "target/debug/prpl")
        self.original = snapshot(self.tools)

    def revise(self):
        # Replace the sanitizer obligation with a dedicated fixture group.
        stages = "".join(f"dist.probe{i} dist.package\n" for i in range(5))
        checks = "".join(f"check.probe{i}.run\n" for i in range(5))
        for path in (self.plan, self.policy):
            text = path.read_text().replace("dist.sanitizer @isolated\n", "dist.sanitizer\n")
            path.write_text(text.replace("dist.sanitizer\n", stages))
        self.plan.write_text(self.plan.read_text() + checks)
        self.checks.write_text(self.checks.read_text() + checks)
        return snapshot(self.tools)

    def evidence(self, name, data):
        folder = self.temp / name
        folder.mkdir()
        rehearsal(folder, name, name, data, reorder=True)
        cleanup = dict(owner=name, exit=0, errors=[], elapsed_seconds=30, limit_seconds=DELIVERY_SECONDS)
        (folder / "cleanup.json").write_text(json.dumps(cleanup))
        return folder

    def test_graph_changes_join_by_id_and_require_a_new_seal(self):
        before = self.evidence("before", self.original)
        changed = self.revise()
        after = self.evidence("after", changed)
        rows = compare(before, after)["comparison"]
        additions = {f"dist.probe{i}" for i in range(5)} | {f"check.probe{i}.run" for i in range(5)}
        self.assertEqual({row["stage"] for row in rows if row.get("change") == "added"}, additions)
        self.assertEqual([row["stage"] for row in rows if row.get("change") == "removed"], ["dist.sanitizer"])
        with self.assertRaisesRegex(ValueError, "stale"):
            read_run(after, current=True)
        with patch("compare_release_stages.snapshot", return_value=changed):
            read_run(after, current=True)
            with self.assertRaisesRegex(ValueError, "stale"):
                read_run(before, current=True)

    def test_omissions_cycles_and_erased_dependency_block_before_work(self):
        original = self.plan.read_text()
        for change in (
            original.replace("dist.sanitizer\n", ""),
            original.replace("dist.sanitizer", "dist.substitute"),
            original.replace("dist.sanitizer", "dist.sanitizer dist.unknown"),
            original.replace("dist.sanitizer", "dist.sanitizer dist.seal"),
            original.replace("dist.security dist.delivery", "dist.security dist.package"),
            original.replace("check.delivery.coverage check.delivery.http-ping", "check.delivery.coverage"),
            original.replace("check.deep.deep-hooks\n", ""),
            original + "dist.sanitizer\n",
            original + "dist.bad;id\n",
        ):
            self.plan.write_text(change)
            with self.assertRaises(ValueError):
                validate(snapshot(self.tools))
        self.plan.write_text(original)
        self.assertEqual(validate(snapshot(self.tools)), validate(self.original))

    def test_missing_duplicate_or_reversed_obligation_cannot_pass(self):
        graph = validate(self.original)
        for scope in ("run", "dist", "check"):
            jobs = list(graph[scope])
            for bad in (jobs[1:], jobs[::-1], [*jobs[:-1], jobs[0]], [*jobs[:-1], "unknown"]):
                with self.assertRaises(ValueError):
                    verify_order(graph[scope], bad)
            verify_order(graph[scope], jobs)
        changes = dict(schema="future", graph_sha256="changed", policy_sha256="changed")
        for key, value in changes.items():
            with self.assertRaises(ValueError):
                validate({**self.original, key: value})

    def test_occurrences_preserve_shared_cache_keys_and_run_identity(self):
        path = self.temp / "distribution.json"
        for phase in ("deep", "security"):
            row = dict(stage="dist." + phase)
            path.write_text(json.dumps(dict(owner="owner", stages=[row])))
            self.assertEqual(check_id(self.temp, "deep-wasm"), (f"check.{phase}.deep-wasm", "owner"))
        path.write_text(json.dumps(dict(owner="owner", stages=[dict(row, exit=1)])))
        with self.assertRaises(ValueError):
            check_id(self.temp, "deep-wasm")

    def test_mixed_invocations_and_misplaced_timing_are_rejected(self):
        folder = self.evidence("candidate", self.original)
        for name in ("stages.json", "distribution.json", "checks.jsonl"):
            path = folder / name
            original = path.read_text()
            path.write_text(original.replace('"owner": "candidate"', '"owner": "other"', 1))
            with self.assertRaises(ValueError):
                read_run(folder)
            path.write_text(original)
        path = folder / "distribution.json"
        original = path.read_text()
        data = json.loads(original)
        data["stages"][0]["started_ns"] = 1
        path.write_text(json.dumps(data))
        with self.assertRaises(ValueError):
            read_run(folder)
        path.write_text(original)
        read_run(folder, current=True)

    def shell_fixture(self, data, omit=None, concurrent=None):
        def git(*args):
            subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)

        script = self.tools / "verify_release.sh"
        source = (SCRIPTS / script.name).read_text()
        dispatch = source[source.index("run_isolated() ("):]
        prefix = source[:source.index("gate_package() {")]
        env = {"HOME": str(self.temp), "PATH": "/usr/bin:/bin"}
        handlers = [f'gate_{name[5:]}() {{ echo "Executed {name}"; }}\n'
                    for name in validate(data)["dist"] if name != omit]
        if concurrent:
            folder, status = concurrent
            folder.mkdir()
            env.update(PRPL_RELEASE_EVIDENCE=str(folder), PRPL_RELEASE_ID="test")
            handlers.extend([
                'gate_oracle() { touch "$WORK/started"; sleep 0.1; echo "oracle finished"; }\n',
                'gate_assets() { sleep 0.1; echo "assets finished"; }\n',
                f'gate_sanitizer() {{ return {status}; }}\n',
            ])
            # Force an isolated fixture batch even on hosts where the release would serialize.
            groups = list(batches(data, validate(data)["dist"], 3))
            names = "\\n".join(" ".join(group) for group in groups)
            dispatch = dispatch.replace('python3 -B scripts/release_graph.py dist --folder "$WORK"', f"printf '{names}'")
        script.write_text(prefix + "".join(handlers) + dispatch)
        (self.root / "Cargo.toml").write_text('version = "1.0.0-test"\n')
        git("init", "-q")
        git("add", ".")
        git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test: graph")
        return subprocess.run([script], cwd=self.root, capture_output=True, text=True, timeout=15, env=env)

    def test_prpl_selects_ready_jobs_and_refuses_missing_prerequisites(self):
        data = dict(self.original, plan="dist.child dist.first\ndist.first\ndist.other\n",
                    policy="dist.child @isolated\ndist.first @isolated\ndist.other @isolated\n")
        edges = {"dist.child": {"dist.first"}, "dist.first": set(), "dist.other": set()}
        groups = batches(data, edges, 2)
        self.assertEqual(groups, [["dist.first"], ["dist.child", "dist.other"]])
        for bad in ("dist.first\ndist.child", "dist.first dist.child\ndist.other",
                    "dist.first\ndist.other dist.other", "dist.child\ndist.first dist.other"):
            with self.assertRaises(ValueError):
                checked_batches(bad, edges, set(edges), 2)
        with self.assertRaises(subprocess.CalledProcessError):
            batches(data, {**edges, "dist.first": {"dist.child"}}, 2)
        self.assertEqual(groups, batches(data, edges, 2))

    def test_isolated_jobs_wait_for_every_result_and_recover(self):
        edges = validate(self.original)["dist"]
        self.assertTrue(all(len(group) == 1 for group in batches(self.original, edges, 1)))
        for status in (23, 0):
            folder = self.temp / str(status)
            result = self.shell_fixture(self.original, concurrent=(folder, status))
            self.assertEqual(result.returncode, status, result.stderr)
            receipt = json.loads((folder / "distribution.json").read_bytes())
            rows = {row["stage"]: row for row in receipt["stages"]}
            self.assertEqual(rows["dist.sanitizer"]["exit"], status)
            self.assertEqual(rows["dist.oracle"]["exit"], 0)
            self.assertEqual(rows["dist.assets"]["exit"], 0)
            self.assertEqual(rows["dist.assets"]["started_ns"], rows["dist.oracle"]["started_ns"])
            if status:
                self.assertNotIn("dist.seal", rows)
                self.assertNotIn("dist.chaos", rows)
                with self.assertRaises(ValueError):
                    complete(receipt, edges)
            else:
                complete(receipt, edges)
                rows["dist.chaos"]["started_ns"] = rows["dist.assets"]["started_ns"]
                with self.assertRaisesRegex(ValueError, "overlap"):
                    complete(receipt, edges)

    def test_distribution_dispatches_changed_plan_only_with_all_handlers(self):
        changed = self.revise()
        failed = self.shell_fixture(changed, "dist.probe4")
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("Missing handler", failed.stderr)
        self.assertNotIn("Executed", failed.stdout)
        passed = self.shell_fixture(changed)
        self.assertEqual(passed.returncode, 0, passed.stderr)
        executed = [line.split()[1] for line in passed.stdout.splitlines() if line.startswith("Executed ")]
        self.assertEqual(executed, list(validate(changed)["dist"]))
        self.assertEqual(executed[-1], "dist.seal")

    def test_live_and_dry_plans_preserve_publication_order(self):
        for args, order in (([], ["run.pages", "run.publish"]), (["--live"], ["run.publish", "run.pages"])):
            result = subprocess.check_output([sys.executable, "-B", self.tools / "release_graph.py", "run", *args],
                                             text=True)
            stages = result.splitlines()
            verify_order(validate(self.original)["run"], stages)
            self.assertLess(stages.index(order[0]), stages.index(order[1]))


if __name__ == "__main__":
    unittest.main()
