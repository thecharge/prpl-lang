"""Execute the packaged task runner in a fresh directory, checking effects as well as status."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import taskfile_results


class TaskDelivery(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def invoke(self, body):
        (self.root / "Taskfile.yml").write_text("version: '3'\ntasks:\n" + body)
        return subprocess.run([self.runner, "test"], cwd=self.root, timeout=15, text=True, capture_output=True)

    def test_comparison_uses_packaged_runner(self):
        wrong = self.root / "different"
        wrong.write_text("changed")
        with self.assertRaisesRegex(ValueError, "timed task runner"):
            taskfile_results.verified(ROOT, wrong)
        taskfile_results.verified(ROOT, self.runner)

    def test_guarded_task_and_command(self):
        result = self.invoke("""  blocked:
    if: 'false'
    cmds: ['touch forbidden']
  test:
    cmds:
      - task: blocked
      - cmd: touch forbidden
        if: 'false'
      - cmd: touch allowed
        if: 'true'
""")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.root / "forbidden").exists())
        self.assertTrue((self.root / "allowed").exists())

    def test_root_environment_reaches_nested_command(self):
        body = """version: '3'
env:
  INSTA_PENDING_DIR: target/insta-pending
  VALUE: "root"
tasks:
  preflight:
    env:
      VALUE: "nested $value 'ok'"
    cmds:
      - echo "$INSTA_PENDING_DIR" > path
      - echo "$VALUE" > value
  verify-all:
    cmds:
      - task: preflight
"""
        (self.root / "Taskfile.yml").write_text(body)
        result = subprocess.run([self.runner, "verify-all"], cwd=self.root, timeout=15, text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "path").read_text(), "target/insta-pending\n")
        self.assertEqual((self.root / "value").read_text(), "nested $value 'ok'\n")

    def test_failure_cleanup_and_recovery(self):
        for command, cleanup in (("exit 4", "true"), ("true", "exit 5")):
            result = self.invoke(f"""  test:
    defer: ['touch cleaned', '{cleanup}']
    cmds: ['{command}']
""")
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertTrue((self.root / "cleaned").is_file())
            (self.root / "cleaned").unlink()
        result = self.invoke("  test:\n    cmds: ['echo recovered']\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("recovered", result.stdout)
        self.assertNotIn("null", result.stdout.splitlines())

    def test_changed_command_invalidates_checksum(self):
        (self.root / "input").write_text("same")
        for value in ("one", "one", "two"):
            result = self.invoke(f"""  test:
    method: checksum
    sources: [input]
    cmds: ['echo {value} >> log']
""")
            self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "log").read_text().splitlines(), ["one", "two"])

    def test_security_gate_replays_each_check_and_stops_on_any_failure(self):
        components = (
            "run_stride_suite.py",
            "test_controls.py",
            "test_ide_hardening.py",
            "test_publish.py",
            "test_site_inputs.py",
        )
        work = self.root / "candidate"
        checks = work / "tests" / "security"
        checks.mkdir(parents=True)
        shutil.copyfile(ROOT / "Taskfile.yml", work / "Taskfile.yml")
        for component in components:
            (checks / component).write_text("""import os
from pathlib import Path

name = Path(__file__).name
with Path(os.environ["CHECK_LOG"]).open("a") as log:
    print(name, os.environ["PRPL_BIN"], sep="\\t", file=log)
if name == os.environ["FAIL_CHECK"]:
    raise SystemExit(17)
""")
        candidate = self.root / "chosen prpl"
        candidate.write_text("#!/bin/sh\nexit 0\n")
        candidate.chmod(0o700)
        log = self.root / "checks"
        env = dict(os.environ, PRPL_BIN=str(candidate), CHECK_LOG=str(log))
        env.pop("PYTHONOPTIMIZE", None)
        expected = []

        def verify(fail=""):
            result = subprocess.run(
                [self.runner, "gate-security"], cwd=work, env=dict(env, FAIL_CHECK=fail),
                timeout=15, text=True, capture_output=True,
            )
            self.assertEqual(result.returncode == 0, not fail, result)
            calls = components[:components.index(fail) + 1] if fail else components
            expected.extend(f"{name}\t{candidate}" for name in calls)
            self.assertEqual(log.read_text().splitlines(), expected, result)

        verify()
        verify()
        for component in components:
            with self.subTest(component=component):
                verify(component)
                verify()


if __name__ == "__main__":
    TaskDelivery.runner = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
