"""Replay private, prebuilt libtest stand-ins. Never run Cargo or the mutation campaign."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import mutation_replay as replay


FIXTURE = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys
import time

base = Path(__file__).parent.parent
marker = Path(os.environ["PRPL_RUST_ACTIVATION"])
case = os.environ.get("PRPL_RUST_CASE")
tests = sys.argv[sys.argv.index("--exact") + 1:]
with (base / "calls").open("a") as log:
    print(json.dumps([case, tests, str(marker), os.getpid()]), file=log)
config = json.loads((base / "modes").read_text())
action = config.get(case or ("recovery" if (base / "control").exists() else "baseline"),
                    "detect" if case else "ok")
if case is None:
    (base / "control").touch()
if action == "crash":
    os._exit(7)
if action == "slow":
    time.sleep(10)
if action == "wrong":
    marker.write_text("999\n")
elif case and action not in ("unreached", "unproved"):
    marker.write_text(case + "\n")
fail = action in ("detect", "wrong", "unproved")
print("running", len(tests), "tests")
for index, name in enumerate(tests):
    print("test", name, "...", "FAILED" if fail and not index else "ok")
if fail:
    print("\nfailures:\n\n----", tests[0], "stdout ----")
    print("assertion failed\n\nfailures:\n    " + tests[0])
status = "FAILED" if fail else "ok"
print("\ntest result: %s. %d passed; %d failed; 0 ignored; 0 measured; %d filtered out; finished in 0.01s"
      % (status, len(tests) - fail, fail, 3 - len(tests)))
sys.exit(101 if fail else 0)
'''


def target(work, kind, name, names):
    path = work / "target" / name
    path.write_text(FIXTURE)
    path.chmod(0o700)
    return dict(package="probe", kind=kind, name=name, path=str(path), tests=names)


class ReplayTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        (self.work / "source/crates/probe").mkdir(parents=True)
        (self.work / "target").mkdir()
        self.source = "crates/probe/src/count.rs"
        rows = [dict(name=f"change {i}", package="probe", file=self.source, span={"start": {"line": i}})
                for i in range(1, 5)]
        (self.work / "inventory.json").write_text(json.dumps(rows))
        self.unit = target(self.work, "bin", "probe", ["count::works", "other", "slow"])
        self.integration = target(self.work, "test", "check", ["works", "extra", "another"])
        self.artifacts = dict(active=[1, 3, 4], errors={"2": "E0308"}, binaries=[self.integration, self.unit])
        self.save()
        self.configure()

    def save(self):
        (self.work / "binaries.json").write_text(json.dumps(self.artifacts))

    def configure(self, modes=None):
        (self.work / "modes").write_text(json.dumps(modes or {}))
        (self.work / "control").unlink(missing_ok=True)

    def test_exact_processes_and_no_credit_for_history_missing_activation_or_rejections(self):
        hint = self.work / "mutastic.json"
        record = dict(status="Killed", location={"start": {"line": 1}},
                      killedBy=["other", "check::extra", "removed", "slow"], coveredBy=["other", "check::extra"])
        hint.write_text(json.dumps(dict(files={self.source: dict(mutants=[record])})))
        self.configure({"1": "ok", "4": "unreached"})
        with patch.dict(os.environ, PRPL_RUST_CASE="44", PRPL_RUST_ACTIVATION="stale"):
            result = replay.replay(self.work, hints=[hint], jobs=2)
        self.assertTrue(result["diagnostic_only"])
        self.assertEqual(result["invalid"], [])
        self.assertEqual([r["id"] for r in result["detected"]], [3])
        self.assertEqual(result["detected"][0]["failures"], ["count::works"])
        self.assertEqual([(r["id"], r["activated"]) for r in result["missed"]], [(1, True), (4, False)])
        self.assertEqual(result["rejected"], [dict(id=2, name="change 2", error="E0308")])
        calls = [json.loads(line) for line in (self.work / "calls").read_text().splitlines()]
        self.assertEqual([calls[0][0], calls[-1][0]], [None, None])
        self.assertCountEqual([c[0] for c in calls[1:-1]], ["1", "3", "4"])
        self.assertTrue(all(c[1] == ["count::works", "other"] for c in calls))
        self.assertEqual(len({c[2] for c in calls}), 5)
        self.assertEqual(len({c[3] for c in calls}), 5)
        self.assertTrue(all(not Path(c[2]).exists() for c in calls))

    def test_reject_bad_control_wrong_case_crash_timeout_and_restore(self):
        for stage, mode in [("1", "crash"), ("1", "unproved"), ("1", "wrong"), ("1", "slow"),
                            ("baseline", "detect"), ("recovery", "wrong")]:
            with self.subTest(stage=stage, mode=mode):
                self.configure({stage: mode})
                result = replay.replay(self.work, ids=[1], timeout=0.5)
                self.assertEqual(result["detected"] + result["missed"], [])
                self.assertEqual([r["id"] for r in result["invalid"]], [1])
                self.configure()
                recovered = replay.replay(self.work, ids=[1])
                self.assertEqual([r["id"] for r in recovered["detected"]], [1])

    def test_cli_writes_diagnostic_only_for_selected_ids(self):
        command = [sys.executable, "-B", ROOT / "scripts/mutation_replay.py", self.work,
                   "--package", "probe", "--id", "3"]
        for mode, status in [("ok", 1), ("wrong", 2), ("detect", 0)]:
            self.configure({"3": mode})
            response = subprocess.run(command, capture_output=True, timeout=10)
            self.assertEqual(response.returncode, status, response)
            report = json.loads((self.work / "replay.json").read_bytes())
            self.assertTrue(report["diagnostic_only"])
            self.assertEqual(report["rejected"], [])
            self.assertEqual(len(report["detected"]), int(status == 0))

    def test_reject_unaccounted_inventory_and_untrusted_binary(self):
        for ids in ([1, 1], [7]):
            with self.assertRaises(ValueError):
                replay.replay(self.work, ids=ids)
        for active in ([1, 3], [1, 1, 3, 4], [1, 2, 3, 4], [True, 3, 4]):
            self.artifacts["active"] = active
            self.save()
            with self.assertRaises(ValueError):
                replay.replay(self.work)
        self.artifacts["active"] = [1, 3, 4]
        self.unit["path"] = sys.executable
        self.save()
        with self.assertRaisesRegex(ValueError, "executable"):
            replay.replay(self.work)
        self.assertFalse((self.work / "calls").exists())

    def test_package_and_source_pick_the_right_executable_before_any_process_starts(self):
        library = target(self.work, "lib", "libprobe", ["count::works", "more", "last"])
        other = target(self.work, "bin", "helper", ["helper::works"])
        targets = [replay.checked_binary(self.work, entry) for entry in
                   (self.integration, self.unit, library, other)]
        for source, expected in (("bin/helper/main", "helper"), ("bin/probe", "probe"),
                                 ("lib", "libprobe"), ("count", "libprobe")):
            row = dict(package="probe", file=f"crates/probe/src/{source}.rs", span={"start": {"line": 1}})
            for order in (targets, reversed(targets)):
                chosen, _ = replay.select(row, order, {})
                self.assertEqual(chosen.name, expected)
        self.assertFalse((self.work / "calls").exists())

    def test_backend_first_pass_uses_only_its_own_fast_route(self):
        names = ["emit_val::tests::runtime::branch", "emit_val::unboxed::bounds::bounds",
                 "test_bundle::tests::compatible", "ir_emit::tests::typed", "external_compiler"]
        for package, expected in (("prpl-backend-c11", names[:3]), ("prpl-backend-llvm", names[3:4])):
            binary = replay.Binary(package, "lib", "backend", self.work / "target/backend", tuple(names))
            source = f"crates/{package}/src/lib.rs"
            row = dict(package=package, file=source, span={"start": {"line": 1}})
            chosen, tests = replay.select(row, [binary], {(source, 1): {"external_compiler"}})
            self.assertEqual(chosen, binary)
            self.assertCountEqual(tests, expected)

    def initial_report(self):
        self.configure({"1": "ok", "3": "wrong"})
        previous = self.work / "previous.json"
        previous.write_text(json.dumps(replay.replay(self.work)))
        self.configure()
        return previous

    def test_incremental_replay_preserves_history_and_runs_new_tests_once_with_controls(self):
        previous = self.initial_report()
        original = previous.read_bytes()
        calls = self.work / "calls"
        calls.write_text("")
        self.configure({"1": "ok"})
        delta = replay.replay(self.work, retry=previous, tests=["other"])
        self.assertEqual(previous.read_bytes(), original)
        self.assertEqual([r["id"] for r in delta["detected"]], [3])
        self.assertEqual([r["id"] for r in delta["missed"]], [1])
        self.assertEqual(delta["invalid"] + delta["rejected"], [])
        self.assertEqual(delta["groups"][0]["previous_tests"], ["count::works"])
        self.assertEqual(delta["groups"][0]["tests"], ["other"])
        following = self.work / "delta.json"
        following.write_text(json.dumps(delta))
        final = replay.replay(self.work, retry=following)
        self.assertEqual(final["groups"][0]["tests"], ["slow"])
        self.assertEqual(final["groups"][0]["previous_tests"], ["count::works", "other"])
        following.write_text(json.dumps(final))
        exhausted = replay.replay(self.work, retry=following)
        self.assertEqual([r["id"] for r in exhausted["exhausted"]], [1])
        self.assertEqual(exhausted["groups"], [])
        recorded = [json.loads(line)[:2] for line in calls.read_text().splitlines()]
        self.assertEqual(recorded, [[case, ["other"]] for case in [None, "1", "3", None]]
                         + [[case, ["slow"]] for case in [None, "1", None]])

    def test_retry_rejects_stale_binary_report_ids_and_repeated_or_unknown_tests(self):
        previous = self.initial_report()
        calls = self.work / "calls"
        calls.write_text("")
        for options in [dict(ids=[2]), dict(ids=[4]), dict(tests=["count::works"]), dict(tests=["new"]),
                        dict(tests=["other", "other"]), dict(hints=[previous])]:
            with self.assertRaises(ValueError):
                replay.replay(self.work, retry=previous, **options)
        report = json.loads(previous.read_bytes())
        report["missed"][0]["name"] = "stale"
        stale = self.work / "stale.json"
        stale.write_text(json.dumps(report))
        with self.assertRaisesRegex(ValueError, "identity"):
            replay.replay(self.work, retry=stale)
        executable = Path(self.unit["path"])
        executable.write_text(FIXTURE + "\n")
        with self.assertRaisesRegex(ValueError, "Changed retry executable"):
            replay.replay(self.work, retry=previous)
        self.assertEqual(calls.read_text(), "")
        executable.write_text(FIXTURE)
        recovered = replay.replay(self.work, retry=previous, ids=[3])
        self.assertEqual([r["id"] for r in recovered["detected"]], [3])

    def test_retry_can_never_claim_detection_after_failed_recovery(self):
        previous = self.initial_report()
        self.configure({"recovery": "wrong"})
        result = replay.replay(self.work, retry=previous)
        self.assertEqual(result["detected"], [])
        self.assertEqual([r["id"] for r in result["invalid"]], [1, 3])
        self.assertIn("error", result["groups"][0]["recovery"])

    def test_strict_libtest_transcript(self):
        clean = ("\nrunning 2 tests\ntest first ... ok\ntest second - should panic ... ok\n\n"
                 "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n")

        def parse(text, code=0):
            output = subprocess.CompletedProcess([], code, text.encode(), b"")
            return replay.parse_output(output, ["first", "second"], 1)

        self.assertEqual(parse(clean), [])
        for original, bad in [("first", "wrong"), ("first", "second"), ("... ok", "... ignored"),
                              ("2 tests", "1 test"), ("2 passed", "1 passed"), ("1 filtered", "0 filtered"),
                              ("0 ignored", "1 ignored"), ("test first ... ok\n", ""), ("0.00s", "pending")]:
            with self.assertRaises(ValueError):
                parse(clean.replace(original, bad))
        with self.assertRaises(ValueError):
            parse(clean, -9)
        failed = (clean.replace("first ... ok", "first ... FAILED")
                  .replace("ok. 2 passed; 0 failed", "FAILED. 1 passed; 1 failed")
                  .replace("test result:", "failures:\n\nfailures:\n    first\n\ntest result:"))
        self.assertEqual(parse(failed, 101), ["first"])
        with self.assertRaises(ValueError):
            parse(failed.replace("    first", "    second"), 101)
        with self.assertRaises(ValueError):
            parse(failed, 1)


if __name__ == "__main__":
    unittest.main()
