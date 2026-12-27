"""Exercise the combined Cargo release gate and its signed verification path."""

from copy import deepcopy
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from threading import Event
import time
import unittest
from unittest.mock import patch

from test_mutation_build import control_workspace

import cargo_mutation_gate as gate
import hypergraph_db
import mutation_qualification as qualification
import release_receipts as receipts


class ReleaseBundle(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.output = self.root / "campaign"
        self.output.mkdir()
        self.enterContext(patch.object(gate.mutation_history, "learn", return_value={}))
        self.enterContext(patch.object(receipts, "TRUST", self.root / "trust"))
        self.enterContext(patch.object(hypergraph_db, "DEFAULT_DB", self.root / "graph.sqlite"))

    def fixture(self, cache_key=None):
        rows = control_workspace(self.root)
        source = self.root / "source"
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=source, check=True)
        self.enterContext(patch.object(hypergraph_db, "ROOT", source))
        self.enterContext(patch.object(gate.build, "copy_sources", lambda dest: shutil.copytree(source, dest)))
        self.enterContext(patch.object(gate.build.native_dependency, "verify", return_value=self.root))
        original = gate.build.validate_rejections

        def validate(items, evidence, errors, root=source):
            return original(items, evidence, errors, root)

        self.enterContext(patch.object(gate.build, "validate_rejections", validate))
        scratch = self.root / "private"
        scratch.mkdir()
        (scratch / "selected.json").write_bytes(receipts.encode(rows))
        gate.run(scratch, self.output, time.monotonic() + 90, 1, cache_key)
        return rows

    def test_exact_inventory_compiler_and_named_failure_then_recovery(self):
        rows = self.fixture()
        names, hashes = gate.verified(self.output, rows)
        self.assertEqual(names, {"opposite": 1, "mistyped": 1})
        path = self.output / gate.REPORT
        report = json.loads(path.read_bytes())
        self.assertEqual(report["replay"]["rejected"], [2])
        self.assertEqual(report["replay"]["detected"][0]["test"], "check")
        self.assertEqual(gate.graph.learn(rows, {})["row:" + receipts.fingerprint(rows[0])], ("probe", "check"))
        inputs = {"commit": "fixture"}
        result = dict(inputs=inputs, mode=gate.MODE, seconds=3, limit_seconds=gate.plan.LIMIT_SECONDS,
                      reports=hashes, inventory=receipts.fingerprint(names), count=2)
        receipts.seal(self.root / "verified.json", qualification.PURPOSE,
                      dict(result=result, directory=self.output.name))
        qualification.verify(inputs, self.root, expected_rows=rows)
        with self.assertRaisesRegex(ValueError, "replacement spans"):
            gate.verified(self.output, list(reversed(rows)))
        with self.assertRaisesRegex(ValueError, "complete Cargo bundle"):
            qualification.checked_reports(self.output, {}, rows)
        for key in ("baseline", "instrumented", "rejections", "controls"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                gate.validate(rows, dict(report, **{key: []}))
        altered = deepcopy(report)
        altered["replay"]["detected"].clear()
        with self.assertRaises(ValueError):
            gate.validate(rows, altered)
        path.write_bytes(receipts.encode(report) + b"\n")
        with self.assertRaisesRegex(ValueError, "evidence has changed"):
            qualification.verify(inputs, self.root, expected_rows=rows)
        path.write_bytes(receipts.encode(report))
        qualification.verify(inputs, self.root, expected_rows=rows)

    def test_cold_then_clean_rebuild_reuses_signed_witness(self):
        self.enterContext(patch.object(receipts, "CACHE", self.root / "cache"))
        self.enterContext(patch.object(gate.build, "git",
                                       side_effect=lambda cmd, *_: b"" if cmd == "status" else b"head\ntree\n"))
        rows = self.fixture("fixture")
        scratch = self.root / "private"
        (scratch / "build").rename(self.root / "first")
        with patch.object(gate.replay, "detect", side_effect=AssertionError("unexpected replay")):
            gate.run(scratch, self.output, time.monotonic() + 90, 1, "fixture")
        gate.verified(self.output, rows)
        report = json.loads((self.output / gate.REPORT).read_bytes())
        self.assertEqual(report["replay"]["reused"], [1])

    def test_scratch_is_exclusive_and_never_uses_old_contents(self):
        with patch.object(gate.plan, "scratch_parent", return_value=self.root):
            with gate.scratch("policy") as path:
                (path / "previous").touch()
                with self.assertRaises(FileExistsError), gate.scratch("policy"):
                    self.fail("overlapping build")
                self.assertTrue((path / "previous").is_file())
            with gate.scratch("policy") as fresh:
                self.assertEqual(path, fresh)
                self.assertEqual(list(fresh.iterdir()), [])

    def test_campaign_requires_both_engines_and_shares_start(self):
        cargo, mutastic = Event(), Event()

        def run(*args, **kwargs):
            self.assertEqual(args[4], 13)
            cargo.set()
            self.assertTrue(mutastic.wait(3))
            raise ValueError("unconfirmed cargo replacement")

        def collect(*args):
            self.assertEqual(args[3], 13)
            mutastic.set()
            self.assertTrue(cargo.wait(3))

        self.enterContext(patch.object(qualification, "qualify", side_effect=run))
        self.enterContext(patch.object(qualification, "bundled_evidence", side_effect=collect))
        with self.assertRaisesRegex(ValueError, "unconfirmed cargo"):
            qualification.qualify_both({}, b"", self.output, {}, 13, 4, [])

    def test_deadline_and_supervisor_failure_leave_no_report(self):
        with self.assertRaises(TimeoutError):
            gate.qualify([], self.output, time.monotonic() - gate.plan.LIMIT_SECONDS, 1)
        with patch.object(gate.plan, "supervise", return_value=124) as child:
            with self.assertRaises(subprocess.CalledProcessError):
                gate.qualify([], self.output, time.monotonic(), 1)
        self.assertFalse(Path(child.call_args.args[0][3]).exists())
        self.assertFalse((self.output / gate.REPORT).exists())

    def test_push_requires_all_selected_replacements_and_unchanged_inputs(self):
        diff = b"+++ b/crates/probe/src/lib.rs\n"
        rows = [dict(name="one"), dict(name="two")]
        self.enterContext(patch.object(qualification, "candidates", return_value=rows))
        key = self.enterContext(patch.object(gate.plan, "identity", return_value="key"))
        worker = self.enterContext(patch.object(gate, "qualify"))
        for i, selected in enumerate(({"one": 1}, {"one": 1, "two": 1}, {"one": 1, "two": 1})):
            folder = self.root / str(i)
            folder.mkdir()
            worker.return_value = selected, ["report"]
            key.side_effect = ("key", "changed" if i == 1 else "key")
            args = diff, self.root / "compiler", folder, time.monotonic()
            if i < 2:
                with self.assertRaises(ValueError):
                    gate.plan.push_bundle(*args)
            else:
                event, = gate.plan.push_bundle(*args)
                self.assertEqual(event["mode"], gate.MODE)
                self.assertEqual(event["reports"], ["report"])
            self.assertEqual(worker.call_args.args[0], rows)


if __name__ == "__main__":
    unittest.main()
