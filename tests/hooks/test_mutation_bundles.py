"""Validate the bundled proof independently of the tool's threshold flag."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

from test_pipeline import plan
import hypergraph_db as hg
import mutation_bundles as bundles
import release_receipts as receipts


class Bundles(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(receipts, "TRUST", self.home / "trust"))
        self.enterContext(patch.object(bundles, "ROOT", self.home))
        self.enterContext(patch.object(hg, "DEFAULT_DB", self.home / "graph.sqlite"))
        self.enterContext(patch.object(bundles, "export_span"))
        self.name = "crates/prpl-demo/src/lib.rs"
        source = self.home / self.name
        source.parent.mkdir(parents=True)
        source.write_text("fn x() {}")
        self.change = dict(id="x", status="Killed", coveredBy=["proof"], killedBy=["proof"], testsCompleted=1)
        self.file = dict(source=source.read_text(), mutants=[self.change])
        self.tests = dict(source=source.read_text(), tests=[dict(id="proof")])
        self.report = dict(files={self.name: self.file}, testFiles={self.name: self.tests},
                           mutastic=dict(threshold=100, passed=True, score=100))

    def test_split_c11_batches_do_not_delay_the_cli(self):
        groups = [dict(ids=["c1"]), dict(ids=["c2"])]
        selection = {
            "prpl-backend-c11": dict(ids=["c1", "c2"], groups=groups),
            "prpl-backend-llvm": dict(ids=["llvm"]),
            "prpl-cli": dict(ids=["cli"]),
        }
        tasks = bundles.group_tasks(selection, self.home, "key", True)
        self.assertEqual([task[0] for task in tasks[:2]], ["prpl-cli", "prpl-backend-c11"])
        self.assertCountEqual([site for task in tasks for site in task[3]["ids"]],
                              ["cli", "c1", "c2", "llvm"])
        self.assertEqual(tasks, bundles.group_tasks(selection, self.home, "key", False))
        groups.pop()
        with self.assertRaises(ValueError):
            bundles.group_tasks(selection, self.home, "key", False)

    def test_private_scratch_and_fresh_outputs(self):
        with patch.object(bundles, "json_metadata", return_value=self.home / "build"):
            env = bundles.build_settings(self.home, 2)
        for key in ("PRPL_CACHE_DIR", "XDG_CACHE_HOME", "ZIG_GLOBAL_CACHE_DIR", "CARGO_TARGET_DIR"):
            self.assertEqual(Path(env[key]).parent, self.home)
        self.assertEqual(env["PRPL_NO_CACHE"], "1")
        with patch.object(bundles.os, "sched_getaffinity", return_value=set(range(8))), \
                patch.dict(bundles.os.environ, NEXTEST_TEST_THREADS="16", RUST_TEST_THREADS="2"), \
                patch.object(bundles, "json_metadata", return_value=self.home / "build"):
            limits = bundles.build_settings(self.home, 2)
            self.assertEqual(limits["NEXTEST_TEST_THREADS"], "4")
            self.assertEqual(limits["RUST_TEST_THREADS"], "2")
        with patch.object(bundles, "json_metadata", return_value=self.home.parent):
            with self.assertRaisesRegex(ValueError, "escaped"):
                bundles.build_settings(self.home, 2)

    def test_deleted_renamed_and_unchanged_sources(self):
        diff = b"""diff --git a/crates/prpl-old/src/lib.rs b/crates/prpl-old/src/lib.rs
--- a/crates/prpl-old/src/lib.rs
+++ /dev/null
@@ -1 +0,0 @@
-fn old() {}
diff --git a/crates/prpl-new/src/lib.rs b/crates/prpl-new/src/lib.rs
--- /dev/null
+++ b/crates/prpl-new/src/lib.rs
@@ -0,0 +1,2 @@
+fn old() {}
+fn extra() {}
@@ -4,0 +7 @@
+fn last() {}
"""
        self.assertEqual(bundles.changed_sources(b""), {})
        self.assertEqual(bundles.changed_sources(diff), {"prpl-new": {"crates/prpl-new/src/lib.rs": {1, 2, 7}}})
        with patch.object(plan, "git", return_value=b""), self.assertRaisesRegex(ValueError, "Missing release"):
            bundles.inventory({"base": "base"})

    def test_listing_rejects_truncation_and_duplicate_ids(self):
        files = {self.name: {2}}
        first = f"maaa {self.name}:1:2 mutastic/math not changed\n"
        second = f"mbbb {self.name}:2:2 library/swap-string changed\n"
        for listing in (first + "2 mutants", second * 2 + "2 mutants", "", "unexpected"):
            with self.assertRaisesRegex(ValueError, "listing"):
                bundles.selected_ids("prpl-demo", files, listing)
        self.assertEqual(bundles.selected_ids("prpl-demo", files, first + second + "2 mutants"), ["mbbb"])
        self.assertEqual(bundles.selected_ids("prpl-demo", files, "0 mutants"), [])

    def test_missing_or_unexpected_site_blocks_a_perfect_score(self):
        for expected in (["x", "missing"], ["replacement"], []):
            with self.assertRaisesRegex(ValueError, "sites differ"):
                bundles.inspect_report("prpl-demo", self.report, expected)
        self.assertEqual(bundles.inspect_report("prpl-demo", self.report, ["x"]), 1)

    def test_empty_defaults_expand_scope_before_declaring_no_sites(self):
        special = f"maaa {self.name}:1:2 mutastic/math changed\n1 mutant"
        with patch.object(subprocess, "check_output", side_effect=["0 mutants", special]) as listing:
            selected = bundles.package_inventory("prpl-demo", {self.name: {1}})
        self.assertEqual(selected, dict(ids=["maaa"], operators="all"))
        self.assertEqual([call.args[0][-1] for call in listing.call_args_list],
                         ["--operators=defaults", "--operators=all"])

    def test_twins_both_run_and_neither_can_lose_its_witness(self):
        listing = (f"maaa {self.name}:1:2 mutastic/return-value returns true\n"
                   f"mbbb {self.name}:1:2 mutastic/remove-conditional always true\n"
                   f"mccc {self.name}:2:2 mutastic/remove-conditional unrelated\n3 mutants")
        with patch.object(subprocess, "check_output", return_value=listing):
            selection = bundles.package_inventory("prpl-demo", {self.name: {1}})
        groups = selection["groups"]
        self.assertEqual(groups, [
            dict(ids=["maaa"], operators="defaults,-mutastic/remove-conditional"),
            dict(ids=["mbbb"], operators="mutastic/remove-conditional"),
        ])
        args = ({}, "prpl-demo", self.home, "key", True, None, 1)
        with patch.object(bundles, "check_group", side_effect=[(1, True), (1, False)]) as check:
            self.assertEqual(bundles.check_package(*args, selection), (2, False))
            self.assertEqual([call.args[-1] for call in check.call_args_list], groups)
            self.assertNotEqual(*[call.args[3] for call in check.call_args_list])
            for bad in [groups[:1], groups * 2, []]:
                with self.assertRaisesRegex(ValueError, "every original site"):
                    bundles.check_package(*args, dict(selection, groups=bad))
        with patch.object(bundles, "check_group", side_effect=[(1, True), ValueError("no witness")]):
            with self.assertRaisesRegex(ValueError, "no witness"):
                bundles.check_package(*args, selection)

    def test_real_identical_changes_have_two_independent_catches(self):
        manifest = self.home / "crates/prpl-demo/Cargo.toml"
        manifest.write_text('[package]\nname="prpl-demo"\nversion="0.1.0"\nedition="2021"\n')
        (self.home / "Cargo.toml").write_text('[workspace]\nmembers=["crates/prpl-demo"]\nresolver="2"\n')
        (self.home / self.name).write_text(
            "pub fn same(left: i32, right: i32) -> bool { left == right }\n"
            "#[test] fn matches() { assert!(same(1,1)); assert!(!same(1,2)); }\n")
        package = "prpl-demo"
        choice = bundles.package_inventory(package, {self.name: {1}})
        self.assertEqual(len(choice["groups"]), 2)
        caught = []
        env = dict(os.environ, CARGO_TARGET_DIR=str(self.home / "target"), TMPDIR=str(self.home))
        for index, group in enumerate(choice["groups"]):
            report = self.home / f"part-{index}.json"
            subprocess.run(["mutastic", "run", "crates/prpl-demo", "--workers=1",
                            "--operators=" + group["operators"], "--threshold=100", "--confirm-catches",
                            "--report=json:" + str(report)], cwd=self.home, env=env, check=True,
                           stdout=subprocess.DEVNULL)
            data = json.loads(report.read_bytes())
            bundles.inspect_report(package, data, group["ids"])
            caught.extend(bundles.source_records(package, data))
        self.assertEqual(sorted(caught), choice["ids"])
        self.assertEqual(len(set(caught)), len(caught))

    def test_incomplete_or_unwitnessed_results_block(self):
        def count():
            return bundles.inspect_report("prpl-demo", self.report)

        self.assertEqual(count(), 1)
        for mutations in ([], [self.change, self.change], [dict(self.change, killedBy=[])],
                          [dict(self.change, killedBy=["invented"], coveredBy=["invented"])],
                          [dict(self.change, testsCompleted=0)], [dict(self.change, testsCompleted=True)],
                          [dict(self.change, coveredBy="proof")], [dict(self.change, killedBy="proof")],
                          [dict(self.change, killedBy=["unrelated"])],
                          *([dict(self.change, status=s)] for s in ("Survived", "Ignored", "NoCoverage", "Timeout"))):
            self.file["mutants"] = mutations
            with self.assertRaises(ValueError):
                count()
        self.file["mutants"] = [self.change]
        self.file["source"] = "stale"
        with self.assertRaises(ValueError):
            count()
        self.file["source"] = "fn x() {}"
        self.tests["source"] = "stale"
        with self.assertRaisesRegex(ValueError, "Changed mutation test"):
            count()
        self.tests["source"] = self.file["source"]
        self.assertEqual(count(), 1)

    def test_only_approved_alpha86_c11_timeouts(self):
        manifest = self.home / "Cargo.toml"
        manifest.write_text('[workspace.package]\nversion="1.0.0-alpha.8.6"\n')
        cross = "crates/prpl-backend-c11/src/cross.rs"
        path = self.home / cross
        path.parent.mkdir(parents=True)
        path.write_text("fn x() {}")
        self.enterContext(patch.object(bundles, "CROSS_SHA", receipts.digest(path)))
        self.report.update(files={cross: self.file}, testFiles={cross: self.tests})
        timeout = dict(id="m1716a933", status="Timeout", mutatorName="return-value", replacement="true",
                       location=dict(start=dict(line=130, column=9)), coveredBy=["proof"], duration=11548,
                       testsCompleted=26)

        def check(**updates):
            mutant = dict(timeout, **updates)
            self.file["mutants"] = [mutant, self.change]
            return bundles.inspect_report("prpl-backend-c11", self.report, sorted([mutant["id"], "x"]))

        self.assertEqual(check(), 2)
        for edit in (dict(status="Survived"), dict(id="m0000000"), dict(replacement="false"),
                     dict(duration=0), dict(coveredBy=[]), dict(testsCompleted=0), dict(killedBy=["proof"])):
            with self.assertRaises(ValueError):
                check(**edit)
        manifest.write_text('[workspace.package]\nversion="1.0.0-alpha.8.7"\n')
        with self.assertRaises(ValueError):
            check()
        manifest.write_text('[workspace.package]\nversion="1.0.0-alpha.8.6"\n')
        self.assertEqual(check(), 2)
        path.write_text("fn y() {}")
        self.file["source"] = self.tests["source"] = path.read_text()
        with self.assertRaises(ValueError):
            check()

    def test_driver_preserves_caller_tool_and_strict_threshold(self):
        private = self.home / ".local/bin"
        private.mkdir(parents=True)
        for folder, code in ((private, "exit 2"), (self.home, 'echo "$@"')):
            tool = folder / "mutastic"
            tool.write_text("#!/bin/sh\n" + code + "\n")
            tool.chmod(0o700)
        env = dict(HOME=str(self.home), PATH=f"{self.home}:{os.environ['PATH']}", PRPL_MUTATION_WORKERS="2")
        flags = subprocess.check_output(["bash", bundles.DRIVER, "crates/prpl-demo"], text=True, env=env)
        self.assertIn("--threshold=100", flags.split())

    def test_writer_blocks_reader_only_until_deadline(self):
        with bundles.bundle_lock(self.home, time.monotonic() + 1, True):
            with self.assertRaises(TimeoutError):
                with bundles.bundle_lock(self.home, time.monotonic() + 0.02, False):
                    self.fail("read during update")
        with bundles.bundle_lock(self.home, time.monotonic() + 1, False):
            self.assertEqual(list(self.home.glob("*.lock")), [])

    def test_dependency_rechecked_before_any_worker(self):
        inputs = dict(tools=dict(z3="expected", rustc="host: x86_64-unknown-linux-gnu"), base="base")
        path = self.home / "proof.json"
        path.write_text(json.dumps(self.report))
        native = self.enterContext(patch.object(bundles.native_dependency, "verify", return_value=self.home))
        runner = self.enterContext(patch.object(plan, "supervise", return_value=0))
        args = ("prpl-demo", inputs, lambda: ({}, self.home), path, time.monotonic() + 1, "all")
        for archive in ("stale", "expected"):
            receipts.seal(self.home / "result.json", bundles.native_dependency.PURPOSE, dict(archive=archive))
            if archive == "stale":
                with self.assertRaisesRegex(ValueError, "Changed mutation dependency"):
                    bundles.run_package(*args)
                runner.assert_not_called()
            else:
                bundles.run_package(*args)
        self.assertEqual(native.call_count, 2)
        runner.assert_called_once()
        self.assertIn("--confirm-catches", runner.call_args.args[0])
        self.assertIn("--operators=all", runner.call_args.args[0])

    def test_cached_package_recovery_and_verify_only(self):
        folder = self.home / "evidence"
        inputs = dict(commit="example", base="base")
        self.enterContext(patch.object(bundles, "identity", return_value="key"))
        self.enterContext(patch.object(plan, "git", side_effect=lambda *a: b"" if a[0] == "status" else b"example"))
        self.enterContext(patch.object(bundles, "build_settings", return_value={"id": "test"}))
        self.enterContext(patch.object(bundles.native_dependency, "identity", return_value="native"))
        scratch = self.enterContext(patch.object(plan, "scratch_parent", return_value=self.home))
        start = threading.Barrier(2)

        def run(*args):
            args[2]()
            args[3].write_text(json.dumps(self.report))

        def check(execute, together=False):
            if together:
                start.wait(timeout=2)
            selection = {"prpl-demo": dict(ids=["x"], operators="defaults")}
            bundles.collect(inputs, selection, folder, time.monotonic(), 1, execute)

        with patch.object(bundles, "run_package", side_effect=run) as worker:
            with self.assertRaises(FileNotFoundError):
                check(False)
            self.assertFalse(folder.exists())
            with ThreadPoolExecutor(max_workers=2) as pool:
                list(pool.map(check, [True, True], [True, True]))
            check(True)
            check(False)
            scratch.assert_called_once()
            self.assertEqual(worker.call_count, 1)
            with closing(hg.connect(hg.DEFAULT_DB)) as conn:
                times = hg.query_by_node(conn, "run:mutation_bundle", [1, 2])
            self.assertEqual(sorted(row[1] for row in times), ["status:cached"] * 3 + ["status:ok"])
            self.assertTrue(all(row[0] == "crate:prpl-demo" and row[2] == 1 and row[3] > 0 for row in times))
            (folder / "prpl-demo.json").write_text("{}")
            with self.assertRaises(ValueError):
                check(False)
            check(True)
            check(False)
            self.assertEqual(worker.call_count, 2)
            (folder / "prpl-demo.receipt").unlink()
            with self.assertRaises(FileNotFoundError):
                check(False)


if __name__ == "__main__":
    unittest.main()
