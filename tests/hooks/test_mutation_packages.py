"""Verify partitioned mutation scheduling, selection and signed evidence."""

import json
import os
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

from test_pipeline import plan, probe
import mutation_packages as packages
import mutation_native as native
import mutation_qualification as qualification
import release_receipts as receipts


class PackageWorkers(unittest.TestCase):
    def test_only_the_campaigns_locked_static_dependencies_are_shared(self):
        with tempfile.TemporaryDirectory() as work:
            private = Path(work)
            build = private / "native"
            out = build / "debug/build/openssl-sys-probe"
            install = out / "out/install"
            for name in ("include/openssl/opensslv.h", "lib/libssl.a", "lib/libcrypto.a"):
                path = install / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"fixture")
            output = out / "output"
            def describe(root, vendored):
                output.write_text(f"cargo:root={root}\ncargo:vendored={vendored}\n"
                                  "cargo:rustc-link-lib=static=ssl\ncargo:rustc-link-lib=static=crypto\n")
            for root, vendored in ((private, 1), (install, 0)):
                describe(root, vendored)
                with self.assertRaises(ValueError):
                    native.install_root(build)
            describe(install, 1)
            self.assertEqual(native.install_root(build), install)
            expected = native.inventory(install, freeze=True)
            self.assertEqual(native.inventory(install), expected)
            path = install / "lib/libcrypto.a"
            path.chmod(0o644)
            with self.assertRaisesRegex(ValueError, "Writable"):
                native.inventory(install)
            path.write_bytes(b"changed")
            self.assertNotEqual(native.inventory(install, freeze=True), expected)
            path.unlink()
            with self.assertRaisesRegex(ValueError, "Missing"):
                native.inventory(install)
            path.symlink_to(output)
            with self.assertRaisesRegex(ValueError, "link"):
                native.inventory(install)
            path.unlink()
            path.write_bytes(b"fixture")
            self.assertEqual(native.inventory(install, freeze=True), expected)

    def test_release_baseline_has_no_test_exclusions(self):
        policy = tomllib.loads((plan.ROOT / ".cargo/mutants.toml").read_text())
        self.assertEqual(policy["additional_cargo_test_args"], ["--max-fail=1:immediate"])

    def test_parallel_builds_share_each_group_without_oversubscription(self):
        for cpus, gib, jobs in [(2, 48, "1"), (8, 48, "2"), (16, 48, "4"), (16, 26, "3")]:
            with self.subTest(cpus=cpus), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                (root / "changes.diff").touch()
                with patch.object(os, "sched_getaffinity", return_value=set(range(cpus))), \
                        patch.object(packages.shutil, "disk_usage") as space, \
                        patch.object(subprocess, "Popen") as start:
                    space.return_value.free = gib * 1024**3
                    start.return_value.poll.return_value = 0
                    self.assertEqual(packages.launch(root, root / "report", [["a"], ["b"]]), 0)
                    self.assertEqual(start.call_count, 2)
                    for call in start.call_args_list:
                        self.assertEqual(call.kwargs["env"]["CARGO_MUTANTS_JOBS"], jobs)

    def test_failed_worker_prevents_more_starts(self):
        with tempfile.TemporaryDirectory() as work, patch.object(subprocess, "Popen") as start:
            root = Path(work)
            (root / "changes.diff").touch()
            start.return_value.poll.return_value = 7
            self.assertEqual(packages.launch(root, root / "report", [["a"], ["b"], ["c"]]), 7)
            self.assertLessEqual(start.call_count, 2)

    def test_native_baselines_do_not_share_a_worker(self):
        counts = {"prpl-cli": 43, "prpl-backend-c11": 43, "vm": 158, "syntax": 100, "other": 94}
        rows = [dict(package=p) for p, count in counts.items() for _ in range(count)]
        groups = packages.partition(rows, 4, 16)
        self.assertCountEqual([p for group in groups for p in group], counts.keys())
        self.assertFalse(any({"prpl-cli", "prpl-backend-c11"}.issubset(g) for g in groups))

    def test_native_suites_start_in_separate_groups_even_when_cli_diff_is_small(self):
        counts = {"prpl-backend-c11": 381, "prpl-stdlib": 322, "prpl-vm": 131, "prpl-cli": 12}
        rows = [dict(package=p) for p, count in counts.items() for _ in range(count)]
        for jobs in (2, 4):
            groups = packages.partition(rows, jobs, 16)
            self.assertCountEqual([group[0] for group in groups[:2]], ["prpl-cli", "prpl-backend-c11"])
            self.assertCountEqual([p for group in groups for p in group], counts)
        self.assertEqual(len(packages.partition(rows, 1, 16)), 1)


    def test_native_baselines_use_one_wave_and_keep_every_package(self):
        counts = {"prpl-backend-c11": 517, "prpl-cli": 55, "prpl-backend-llvm": 89,
                  "prpl-stdlib": 267, "prpl-query": 139, "prpl-vm": 132, "prpl-lsp": 173}
        rows = [dict(package=p) for p, count in counts.items() for _ in range(count)]
        groups = packages.partition(rows, 4, 16)
        self.assertEqual(len(groups), 2)
        self.assertCountEqual([p for group in groups for p in group], counts.keys())
        self.assertEqual(groups, packages.partition(rows[::-1], 2, 16))
        self.assertCountEqual([group[0] for group in groups], ["prpl-cli", "prpl-backend-c11"])
        self.assertEqual(len(packages.partition(rows, 4, 1)), 1)

    def test_partition_is_disjoint_and_bounded(self):
        rows = [{"package": package} for package in "aaaabbccd"]
        self.assertEqual(packages.partition(rows, 20, 2), [["a", "d"], ["b", "c"]])
        self.assertEqual(packages.partition(rows, 2, 20), packages.partition(rows[::-1], 2, 20))
        for bad in ([], [{"package": "../escape"}], [{"package": "x --workspace"}]):
            with self.assertRaises(ValueError):
                packages.partition(bad, 2, 4)

    def test_duplicate_package_ownership_is_rejected(self):
        for groups in ([], [["probe"], ["probe"]]):
            with self.assertRaisesRegex(ValueError, "Missing or repeated"):
                packages.reports(Path("."), groups, plan.checked_report, plan.digest)

    def test_real_workers_and_authenticated_reports(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            root = folder / "probe"
            probe(root)
            self.enterContext(patch.object(plan, "ROOT", root))
            self.enterContext(patch.object(receipts, "TRUST", folder / "keys"))
            self.enterContext(patch.object(qualification, "prepared_tools", return_value={}))
            self.enterContext(patch.dict(os.environ, {"PROBE_RESULTS": work}))
            self.add_package(root)
            base = subprocess.check_output(["git", "hash-object", "-t", "tree", "--stdin", "-w"],
                                           cwd=root, input=b"").decode().strip()
            self.enterContext(patch.object(qualification, "previous_commit", return_value=base))
            inputs, diff = qualification.context()
            output = folder / "results"
            qualification.qualify(inputs, diff, output, 2)
            payload = json.loads((output / "verified.json").read_bytes())["payload"]
            self.assertEqual(payload["result"]["count"], 13)
            self.assertEqual(payload["result"]["groups"], [["probe"], ["extra"]])
            self.check_tampering(inputs, output, output / payload["directory"])

    def add_package(self, root):
        (root / "Cargo.toml").write_text('[workspace]\nmembers=["crates/*"]\nresolver="2"\n')
        extra = root / "crates/extra"
        (extra / "src").mkdir(parents=True)
        (extra / "Cargo.toml").write_text('[package]\nname="extra"\nversion="0.1.0"\nedition="2021"\n')
        (extra / "src/lib.rs").write_text("pub fn ready() -> bool { true }\n#[test] fn check() { assert!(ready()); }\n")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        plan.git("add", ".")
        plan.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test: extra")

    def check_tampering(self, inputs, output, campaign):
        for index in range(2):
            report = campaign / f"worker-{index}/mutants.out"
            for name in ("log/baseline.log", "outcomes.json", "mutants.json"):
                path = report / name
                original = path.read_bytes()
                path.write_bytes(original + b" ")
                with self.assertRaises(ValueError):
                    qualification.verify(inputs, output)
                path.unlink()
                with self.assertRaises(FileNotFoundError):
                    qualification.verify(inputs, output)
                path.write_bytes(original)
        qualification.verify(inputs, output)


if __name__ == "__main__":
    unittest.main()
