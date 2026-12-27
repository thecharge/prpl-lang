"""Exercise release prerequisites without running a rehearsal or publishing."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

from test_pipeline import ROOT, plan, probe
import mutation_qualification as mutations
import native_dependency as native
import release_receipts as receipts
import toolchain_cache as images
import release_scope


class Qualification(unittest.TestCase):
    def test_build_and_test_failures_must_identify_the_changed_package(self):
        logs = self.root / "log"
        logs.mkdir()
        path = logs / "trial.log"
        mutation = {"package": "probe", "file": "crates/probe/src/lib.rs"}
        row = dict(log_path="log/trial.log", scenario={"Mutant": mutation}, summary="Unviable")
        for error in ("error: No space left on device", "error: syntax\n  --> other.rs:1:2"):
            path.write_text(error)
            with self.assertRaisesRegex(ValueError, "compiler diagnostic"):
                plan.execution_log(self.root, row)
        path.write_text("error[E0277]: type mismatch\n  --> crates/probe/src/lib.rs:3:8")
        plan.execution_log(self.root, row)
        row["summary"] = "CaughtMutant"
        for failure in ("exit 100", "FAIL [0.2s] (1/1) probe-extra test", "SIGABRT [0.2s] (1/1) probe test"):
            path.write_text(failure)
            with self.assertRaisesRegex(ValueError, "failing test"):
                plan.execution_log(self.root, row)
        path.write_text("FAIL [0.2s] (1/1) probe::suite test")
        initial = plan.execution_log(self.root, row)
        path.write_text("SIGABRT [0.2s] (1/1) probe test\nthread 'test' has overflowed its stack")
        self.assertNotEqual(initial, plan.execution_log(self.root, row))

    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.root = Path(workspace.name)
        self.enterContext(patch.object(receipts, "TRUST", self.root / "private"))

    def test_deadline_stops_the_worker_and_removes_private_builds(self):
        driver = self.root / "slow.sh"
        driver.write_text('echo "$1" > "$2/started"\nsleep 30\ntouch "$2/late"\n')
        with patch.object(plan, "DRIVER", driver), patch.object(plan, "LIMIT_SECONDS", 0.5), \
                patch.object(plan, "SHUTDOWN_SECONDS", 0):
            with self.assertRaises(subprocess.CalledProcessError) as failed:
                plan.run_scope(b"probe", self.root)
        self.assertEqual(failed.exception.returncode, 124)
        self.assertTrue((self.root / "started").exists())
        self.assertFalse((self.root / "late").exists())
        self.assertFalse(Path((self.root / "started").read_text().strip()).exists())

    def test_deadline_reaps_nested_process_groups_only_in_its_session(self):
        worker = self.root / "worker"
        script = """set -m
        (trap '' TERM; echo "$BASHPID" > worker; exec sleep 30) &
        wait
        """
        with subprocess.Popen(["sleep", "30"], start_new_session=True) as neighbor:
            try:
                status = release_scope.supervise(
                    ["bash", "-c", script], None, time.monotonic() + 0.5, cwd=self.root)
                self.assertEqual(status, 124)
                self.assertIsNone(neighbor.poll())
                state = Path("/proc") / worker.read_text().strip() / "stat"
                if state.exists():
                    self.assertEqual(state.read_text().split()[2], "Z")
            finally:
                neighbor.terminate()
        self.assertEqual(release_scope.supervise(
            ["true"], None, time.monotonic() + 1), 0)

    def test_expired_inventory_cannot_start_a_worker(self):
        self.assertEqual(plan.LIMIT_SECONDS, 1200)
        with patch.object(plan, "supervise") as worker, self.assertRaises(TimeoutError):
            plan.run_scope(b"probe", self.root, time.monotonic() - 1200)
        worker.assert_not_called()

    def test_inventory_timeout_and_clock_recovery(self):
        with patch.object(plan, "LIMIT_SECONDS", 0.05), self.assertRaises(TimeoutError):
            with plan.campaign_clock():
                time.sleep(1)
        with plan.campaign_clock() as started:
            self.assertLess(plan.elapsed(started), 1200)

    def test_signed_late_missing_or_invalid_duration_cannot_qualify(self):
        for seconds, limit in [(1201, 1200), (None, 1200), (True, 1200), (0, 1200), (1201, 1500)]:
            result = dict(seconds=seconds, limit_seconds=limit)
            receipts.seal(self.root / "verified.json", mutations.PURPOSE, dict(result=result))
            with self.subTest(result=result), self.assertRaisesRegex(ValueError, "duration"):
                mutations.verify({}, self.root)

    def test_signed_inventory_requires_this_commit_and_unchanged_reports(self):
        repo = self.root / "probe"
        probe(repo)
        self.enterContext(patch.object(plan, "ROOT", repo))
        self.enterContext(patch.object(mutations, "prepared_tools", return_value={"docker": "fixture"}))
        empty = subprocess.check_output(
            ["git", "hash-object", "-t", "tree", "--stdin", "-w"], cwd=repo, input=b"").decode().strip()
        self.enterContext(patch.object(mutations, "previous_commit", return_value=empty))
        workers = self.root / "workers"
        workers.mkdir()
        self.enterContext(patch.dict(os.environ, {"PROBE_RESULTS": str(workers)}))
        inputs, diff = mutations.context()
        output = self.root / "results"
        with self.assertRaises(FileNotFoundError):
            mutations.verify(inputs, output)
        mutations.qualify(inputs, diff, output, 2)
        with patch.object(plan, "run_scope", side_effect=AssertionError("unexpected execution")):
            with self.assertRaisesRegex(ValueError, "Conventional mutation sites"):
                mutations.verify(inputs, output, expected={})
            mutations.verify(inputs, output)
        receipt = output / "verified.json"
        original = receipt.read_bytes()
        data = json.loads(original)
        self.assertEqual(data["payload"]["result"]["count"], 12)
        data["payload"]["result"]["count"] = 1
        receipt.write_text(json.dumps(data))
        with self.assertRaises(ValueError):
            mutations.verify(inputs, output)
        receipt.write_bytes(original)
        folder = output / data["payload"]["directory"] / "mutants.out"
        with self.assertRaises(ValueError):
            mutations.evidence(folder, inputs, {})
        report = folder / "outcomes.json"
        before = report.read_bytes()
        report.write_bytes(before + b" ")
        with self.assertRaises(ValueError):
            mutations.verify(inputs, output)
        report.write_bytes(before)
        mutations.verify(inputs, output)
        plan.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "--allow-empty", "-qm", "test: change commit only")
        changed, _ = mutations.context()
        self.assertEqual(inputs["tree"], changed["tree"])
        with self.assertRaises(ValueError):
            mutations.verify(changed, output)

    def independent_packages(self):
        repo = self.root / "inventory"
        repo.mkdir()
        (repo / "Cargo.toml").write_text('[workspace]\nmembers=["crates/*"]\nresolver="2"\n')
        sources = {
            "both": "pub fn yes() -> bool { true }",
            "bundle": 'pub struct S(String); impl Default for S { fn default() -> Self { Self("X".to_lowercase()) } }',
            "cargo": "pub const fn plus(n: i32) -> i32 { n + 4 }",
            "none": 'pub const LABEL: &str = "zero";',
        }
        for name, source in sources.items():
            path = repo / "crates" / ("prpl-" + name)
            (path / "src").mkdir(parents=True)
            (path / "Cargo.toml").write_text(f'[package]\nname="prpl-{name}"\nversion="0.1.0"\nedition="2021"\n')
            (path / "src/lib.rs").write_text(source + "\n")
        self.enterContext(patch.object(plan, "ROOT", repo))
        self.enterContext(patch.object(mutations.bundles, "ROOT", repo))
        plan.git("init", "-q")
        plan.git("add", ".")
        base = subprocess.check_output(
            ["git", "hash-object", "-t", "tree", "--stdin", "-w"], cwd=repo, input=b"").decode().strip()
        return dict(base=base, commit="example"), plan.git("diff", "--no-renames", base, "--", "crates")

    def test_release_waiver_is_separate_and_expires_on_source_changes(self):
        import distribution_reuse as reuse
        revision = "candidate"
        inputs = dict(commit=revision, base="a14217e3f2a97c76f2ee4f853632e85025eaa3da")
        folder = self.root / mutations.PURPOSE / revision
        self.enterContext(patch.object(reuse, "CACHE", self.root))
        self.enterContext(patch.object(mutations, "context", return_value=(inputs, b"")))
        self.enterContext(patch.object(mutations.bundles, "identity", return_value="key"))
        trees = "\n".join(mutations.ALPHA86_TREES).encode()
        git = self.enterContext(patch.object(plan, "git", return_value=trees))
        args = inputs, folder, ["case"], {"pkg": dict(ids=["a"])}
        mutations.waiver(*args, True)
        self.assertFalse((folder / "verified.json").exists())
        self.assertTrue(reuse.mutation_record("1.0.0-alpha.8.6", revision).startswith("waived:"))
        with self.assertRaises(ValueError):
            reuse.mutation_record("1.0.0-alpha.8.7", revision)
        with self.assertRaises(ValueError):
            mutations.waiver(inputs, folder, ["altered"], args[3], False)
        git.return_value = b"changed"
        with self.assertRaises(ValueError):
            mutations.waiver(*args, False)
        git.return_value = trees
        mutations.waiver(*args, False)
        path = folder / "waived.json"
        path.write_text(path.read_text().replace("WAIVED", "PASSED"))
        with self.assertRaises(ValueError):
            mutations.waiver(*args, False)

    def test_both_real_listings_and_signed_package_omission(self):
        inputs, diff = self.independent_packages()
        self.enterContext(patch.object(mutations, "CACHE", self.root))
        self.enterContext(patch.object(mutations, "context", return_value=(inputs, diff)))
        conventional = self.enterContext(patch.object(mutations, "qualify"))
        self.enterContext(patch.object(mutations, "verify"))
        bundled = self.enterContext(patch.object(mutations.bundles, "collect"))
        with patch.object(sys, "argv", ["qualification", "qualify"]):
            mutations.main()
        rows = conventional.call_args.args[-1]
        self.assertEqual({row["package"] for row in rows}, {"prpl-cargo", "prpl-both"})
        selection = bundled.call_args.args[1]
        self.assertEqual({k: len(v["ids"]) for k, v in selection.items()},
                         {"prpl-both": 1, "prpl-bundle": 1, "prpl-cargo": 0, "prpl-none": 0})
        receipt = self.root / mutations.PURPOSE / inputs["commit"] / "packages.json"
        purpose = mutations.bundles.PURPOSE + ":packages"
        original = receipts.load(receipt, purpose)
        altered = dict(original, packages={key: ids for key, ids in selection.items() if key != "prpl-bundle"})
        receipts.seal(receipt, purpose, altered)
        with patch.object(sys, "argv", ["qualification", "verify"]):
            with self.assertRaisesRegex(ValueError, "package inventory"):
                mutations.main()
            bundled.assert_called_once()
            receipts.seal(receipt, purpose, original)
            mutations.main()
        self.assertEqual(bundled.call_count, 2)
        self.assertEqual(bundled.call_args.args[1], selection)

    def test_docker_inputs_and_digest(self):
        self.enterContext(patch.object(images, "DOCKER", self.root))
        self.enterContext(patch.object(images, "CACHE", self.root / "cache"))
        (self.root / "ci-toolchain.json").write_text('{"x-repository":"fixture"}')
        source = self.root / "ci-toolchain.Dockerfile"
        source.write_text("FROM scratch")
        name = images.image_name()
        source.write_text("FROM changed")
        self.assertNotEqual(images.image_name(), name)
        source.write_text("FROM scratch")
        with patch.object(images, "inspect", return_value={"digest": "good"}) as inspect, \
                patch.object(images.subprocess, "run") as build:
            self.assertEqual(images.resolve(True), "good")
            self.assertEqual(images.resolve(), "good")
            inspect.return_value = {"digest": "bad"}
            with self.assertRaises(ValueError):
                images.resolve()
            inspect.return_value = {"digest": "good"}
            self.assertEqual(images.resolve(), "good")
            build.assert_called_once()

    def test_cleanup_protects_the_cached_image(self):
        with patch.object(subprocess, "check_output", side_effect=["cache temporary", "cache"]):
            self.assertEqual(release_scope.resources("docker", "image", "owned"), {"temporary"})

    def test_native_cache_uses_the_locked_z3_closure(self):
        tree = "z3-sys v1 vendored\ncc v2 build"
        def package(name, version):
            return dict(name=name, version=version, source="registry+fixture", checksum="first")
        lock = {"package": [package("z3-sys", "1"), package("cc", "2"), package("wit", "3")]}
        key = lambda: receipts.fingerprint(native.locked_dependencies(tree, lock))
        original = key()
        lock["package"][2]["checksum"] = "changed"
        self.assertEqual(original, key())
        lock["package"][1]["checksum"] = "changed"
        self.assertNotEqual(original, key())
        lock["package"][1]["checksum"] = "first"
        self.assertEqual(original, key())
        tree += ",extra"
        self.assertNotEqual(original, key())
        lock["package"].pop(1)
        with self.assertRaises(ValueError):
            key()

    def test_rehearsal_measures_packaging_without_a_second_build(self):
        stage = (ROOT / "scripts/package_stage.sh").read_text()
        self.assertEqual(stage.count("package_release.sh"), 1)
        self.assertGreater(stage.index("gate-packaging-time"), stage.index("package_release.sh"))
        program = ROOT / "scripts/packaging_time.prpl"
        revision = "a" * 40
        path = self.root / f"packaging-{revision}.json"
        limit = 826238167216 * 3 // 5
        for elapsed, passed in ((0, False), (limit + 1, False), (limit, True)):
            env = dict(os.environ, PRPL_PACKAGE_STARTED_NS="100", PRPL_PACKAGE_ENDED_NS=str(100 + elapsed),
                       PRPL_PACKAGE_FOLDER=str(self.root), PRPL_PACKAGE_COMMIT=revision, PRPL_COMPILER_SHA256="b" * 64)
            result = subprocess.run([ROOT / "target/debug/prpl", "run", "--vm", "--level", "3", program],
                                    env=env, text=True, capture_output=True, timeout=10)
            self.assertEqual(result.returncode == 0, passed, result.stderr)
            if not elapsed:
                self.assertFalse(path.exists())
                continue
            report = json.loads(path.read_text())
            self.assertIs(report["passed"], passed)
            self.assertEqual(report["elapsed_ns"], elapsed)
            self.assertEqual(report["sha256"], "b" * 64)

    def test_native_bytes_and_permissions(self):
        archive = self.root / "libz3.a"
        archive.write_bytes(b"fixture")
        receipts.seal(self.root / "result.json", native.PURPOSE,
                      {"inputs": native.identity(), "archive": receipts.digest(archive)})
        with self.assertRaises(ValueError):
            native.verify(self.root)
        archive.chmod(0o444)
        native.verify(self.root)
        archive.unlink()
        archive.write_bytes(b"changed")
        archive.chmod(0o444)
        with self.assertRaises(ValueError):
            native.verify(self.root)

    def test_build_pair_overlaps_and_propagates_failures(self):
        script = """
        set -eu
        source scripts/reproducible_builds.sh
        build_clean_release() {
            [[ -z "$(ls -A "$1")" ]] || return 5
            touch "$1/entered"
            for attempt in {1..100}; do
                if [[ -e "$pair/a/entered" && -e "$pair/b/entered" ]]; then
                    [[ "$1" != "$pair/$failure" ]] || return 23
                    echo "same" > "$1/prpl"
                    return 0
                fi
                sleep 0.02
            done
            return 7
        }
        build_release_pair "$pair/a" "$pair/b"
        compare_release_pair "$pair/a/prpl" "$pair/b/prpl"
        ln "$pair/a/prpl" "$pair/link"
        if compare_release_pair "$pair/a/prpl" "$pair/link"; then exit 10; fi
        ln -s "$pair/b/prpl" "$pair/alias"
        if compare_release_pair "$pair/a/prpl" "$pair/alias"; then exit 11; fi
        echo changed >> "$pair/b/prpl"
        if compare_release_pair "$pair/a/prpl" "$pair/b/prpl"; then exit 8; fi
        if build_release_pair "$pair/a" "$pair/b"; then exit 9; fi
        """
        for failure, expected in (("none", 0), ("a", 23), ("b", 23)):
            directory = self.root / failure
            directory.mkdir()
            result = subprocess.run(["bash", "-c", script], cwd=ROOT, capture_output=True,
                                    env=dict(os.environ, pair=str(directory), failure=failure))
            self.assertEqual(result.returncode, expected, result.stderr)


if __name__ == "__main__":
    unittest.main()
