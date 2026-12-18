"""Exercise the release supervisor with live, uniquely labelled Docker resources."""

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_scope as scope


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=30).strip()


def allocate(owner):
    label = f"{scope.LABEL}={owner}"
    volume = docker("volume", "create", "--label", label)
    container = docker("run", "-d", "--pull=never", "--stop-timeout=0", "--network=none", "--label", label,
                       "-v", f"{volume}:/data", "ubuntu:24.04", "sleep", "300")
    image = docker("commit", "--change", f"LABEL {label}", container)
    return container, docker("image", "inspect", "-f", "{{.Id}}", image), volume


def stage(mode):
    receipt = Path(os.environ["PRPL_RELEASE_EVIDENCE"])
    (receipt / "containers").touch()
    allocate(os.environ["PRPL_RELEASE_ID"])
    scratch = Path(os.environ["TMPDIR"]) / "payload"
    scratch.write_bytes(b"candidate")
    with tarfile.open(receipt / "candidate.tar", "w") as archive:
        archive.add(scratch, arcname="payload")
    if mode == "interrupt":
        child = subprocess.Popen(["sleep", "300"])
        (receipt / "pid").write_text(str(child.pid))
        child.wait()
    return 17 if mode == "failure" else 0


def wait_ready(process, path):
    deadline = time.monotonic() + 60
    while not path.exists():
        if process.poll() is not None or time.monotonic() > deadline:
            raise RuntimeError("The disposable build did not reach its interruption point")
        time.sleep(0.05)


class ReleaseScope(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        neighbor = uuid.uuid4().hex
        self.addCleanup(self.assert_cleanup, neighbor)
        self.neighbors = allocate(neighbor)
        self.shared = self.root / "shared.tmp"
        self.shared.write_bytes(b"keep")

    def assert_cleanup(self, owner):
        self.assertEqual(scope.cleanup(owner), [])

    def check_neighbors(self):
        container, image, volume = self.neighbors
        self.assertEqual(docker("inspect", "-f", "{{.Id}}", container), container)
        self.assertEqual(docker("image", "inspect", "-f", "{{.Id}}", image), image)
        self.assertEqual(docker("volume", "inspect", "-f", "{{.Name}}", volume), volume)
        self.assertEqual(self.shared.read_bytes(), b"keep")

    def exercise(self, mode, expected):
        command = [sys.executable, "-B", __file__, "supervise", mode, str(self.root)]
        with subprocess.Popen(command) as process:
            if mode == "interrupt":
                wait_ready(process, self.root / "pid")
                process.send_signal(signal.SIGTERM)
            self.assertEqual(process.wait(timeout=90), expected)
        report = json.loads((self.root / "cleanup.json").read_text())
        self.assertEqual(report["exit"], expected)
        self.assertEqual(report["errors"], [])
        self.assertFalse(Path(report["temporary"]).exists())
        for kind in scope.KINDS:
            self.assertFalse(scope.resources("docker", kind, f"{scope.LABEL}={report['owner']}"))
        with tarfile.open(self.root / "candidate.tar") as archive:
            self.assertEqual(archive.extractfile("payload").read(), b"candidate")
        self.check_neighbors()

    def test_success(self):
        self.exercise("success", 0)

    def test_failure_after_packaging(self):
        self.exercise("failure", 17)

    def test_interrupted_child(self):
        self.exercise("interrupt", 143)
        pid = int((self.root / "pid").read_text())
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["stage"]:
        sys.exit(stage(sys.argv[2]))
    if sys.argv[1:2] == ["supervise"]:
        sys.exit(scope.run([sys.executable, "-B", __file__, "stage", sys.argv[2]], Path(sys.argv[3])))
    unittest.main()
