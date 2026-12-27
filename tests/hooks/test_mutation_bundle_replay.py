"""Exercise release replay against isolated executables with real activation files."""

from copy import deepcopy
import json
from pathlib import Path
import sys
import tempfile
from threading import Event
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "tests/hooks"))
import mutation_bundle_replay as bundle
from test_mutation_replay import FIXTURE, target


class ReplayFixture(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        (self.work / "source/crates/probe").mkdir(parents=True)
        (self.work / "target").mkdir()
        self.source = "crates/probe/src/count.rs"
        self.rows = [dict(name=f"change {i}", package="probe", file=self.source, replacement="false",
                          span={"start": {"line": i}}) for i in range(1, 4)]
        (self.work / "inventory.json").write_text(json.dumps(self.rows))
        self.unit = target(self.work, "lib", "probe", ["count::works", "other", "slow"])
        integration = target(self.work, "test", "check", ["works", "extra", "another"])
        inventory = dict(active=[1, 3], errors={"2": "E0308"}, binaries=[integration, self.unit])
        (self.work / "binaries.json").write_text(json.dumps(inventory))
        for phase in ("baseline", "bundled-tests"):
            (self.work / f"{phase}.jsonl").write_text('{"reason":"build-finished","success":true}\n')
        self.modes({})

    def modes(self, values):
        (self.work / "modes").write_text(json.dumps(values))
        (self.work / "control").unlink(missing_ok=True)

    def replay(self, **options):
        return bundle.replay(self.work, jobs=1, deadline=time.monotonic() + 15, **options)


class CargoReplayTests(ReplayFixture):
    def test_exact_detectors_controls_confirmation_and_inventory_binding(self):
        hint = self.work / "report.json"
        record = dict(location={"start": {"line": 1}}, coveredBy=["check::extra"], killedBy=["check::extra"])
        hint.write_text(json.dumps(dict(files={self.source: dict(mutants=[record])})))
        history = {self.source: {"3": {"false": ["probe", "other"]}}}
        report = self.replay(hints=[hint], history=history)
        self.assertEqual(bundle.verified(self.rows, json.loads(json.dumps(report))), 3)
        self.assertEqual(report["rejected"], [2])
        self.assertEqual([(r["id"], r["test"]) for r in report["detected"]], [(1, "extra"), (3, "other")])
        calls = [json.loads(line) for line in (self.work / "calls").read_text().splitlines()]
        self.assertEqual([x[0] for x in calls], [None, "1", "1", None, None, "3", "3", None])
        self.assertEqual(len({x[2] for x in calls}), 8)
        self.assertFalse(any(Path(x[2]).exists() for x in calls))
        for key, invalid in [("id", True), ("name", "wrong"), ("sha256", "0" * 64), ("target", "probe/lib/probe"),
                             ("test", "deleted"), ("seconds", float("inf")), ("tried", 0)]:
            tampered = deepcopy(report)
            tampered["detected"][0][key] = invalid
            with self.assertRaises(ValueError):
                bundle.verified(self.rows, tampered)
        for stage in ("baseline", "trial", "confirmation", "recovery"):
            tampered = deepcopy(report)
            item = tampered["detected"][0][stage]
            item["activated"] = not item["activated"]
            with self.assertRaises(ValueError):
                bundle.verified(self.rows, tampered)
        for ids in ([1, 2], [], [True], [2, 2]):
            with self.assertRaises(ValueError):
                bundle.verified(self.rows, dict(report, rejected=ids))
        with self.assertRaises(ValueError):
            bundle.verified(list(reversed(self.rows)), report)

    def test_exhaustion_crashes_missing_activation_and_bad_controls_never_count(self):
        for stage, mode in [("1", "unreached"), ("1", "ok"), ("1", "crash"), ("1", "wrong"),
                            ("1", "unproved"), ("baseline", "detect"), ("recovery", "wrong")]:
            with self.subTest(stage=stage, mode=mode):
                self.modes({stage: mode})
                with self.assertRaises(ValueError):
                    self.replay()
        self.modes({})
        self.assertEqual(bundle.verified(self.rows, self.replay()), 3)
        with self.assertRaises(ValueError):
            bundle.replay(self.work, jobs=1, deadline=time.monotonic() - 1)

    def test_wrong_prediction_falls_back_to_another_executable(self):
        executable = Path(self.unit["path"])
        executable.write_text(FIXTURE.replace('"detect" if case else "ok"', '"unreached"'))
        report = self.replay(history={self.source: {"1": {"false": ["probe", "slow"]}}})
        for result in report["detected"]:
            self.assertEqual(result["target"], "probe/test/check")
            self.assertEqual(result["tried"], 4)
        self.assertEqual(bundle.verified(self.rows, report), 3)

    def test_intermittent_failure_and_changed_binary_are_rejected(self):
        executable = Path(self.unit["path"])
        for extra in ('if case and len((base / "calls").read_text().splitlines()) == 3: action = "ok"',
                      'with open(__file__, "a") as out: print("# changed", file=out)'):
            executable.write_text(FIXTURE.replace('if action == "crash":', extra + '\nif action == "crash":'))
            (self.work / "calls").unlink(missing_ok=True)
            with self.assertRaises(ValueError):
                self.replay()
        executable.write_text(FIXTURE)
        self.assertEqual(bundle.verified(self.rows, self.replay()), 3)

    def test_completed_batches_are_detached_and_do_not_block_on_the_first_case(self):
        release = Event()
        observed = []

        def confirm(number, stopped):
            if number == 1:
                self.assertTrue(release.wait(5))
            return dict(id=number)

        def record(batch):
            observed.append([entry["id"] for entry in batch])
            batch[0]["id"] = None
            release.set()

        ids = list(range(1, 28))
        results = bundle.collect(ids, 2, confirm, record)
        self.assertEqual([entry["id"] for entry in results], ids)
        self.assertEqual(list(map(len, observed)), [25, 2])
        self.assertIn(1, observed[-1])

    def test_errors_cancel_pending_work_and_keep_the_original_failure(self):
        seen = []

        def confirm(number, stopped):
            seen.append(number)
            if number == 2:
                raise ValueError("detector transcript incomplete")
            self.assertTrue(stopped.wait(5))
            return dict(id=number)

        with self.assertRaisesRegex(ValueError, "detector transcript incomplete"):
            bundle.collect(range(1, 50), 2, confirm, None)
        self.assertLess(len(seen), 49)


if __name__ == "__main__":
    unittest.main()
