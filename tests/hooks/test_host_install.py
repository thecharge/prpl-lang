"""Exercise archive rejection, rollback, and repair in local prefixes."""

import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest


def program(version, name='prpl'):
    return f"#!/bin/sh\necho '{name} {version}'\n".encode()


class Install(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "prefix with spaces"
        self.bin = self.root / "bin"
        self.bin.mkdir(parents=True)
        self.archive = self.root.parent / "prpl.tar.gz"
        self.sums = self.root.parent / "SHA256SUMS.txt"

    def test_arm_aliases(self):
        uname = self.bin / "uname"
        uname.write_text('#!/bin/sh\ncase "$1" in -s) echo Darwin;; -m) echo "$CPU";; esac\n')
        uname.chmod(0o755)
        for cpu in ["arm64", "aarch64", "unknown"]:
            env = dict(os.environ, CPU=cpu, PATH=f"{self.bin}:{os.environ['PATH']}")
            result = subprocess.run(["bash", "scripts/install.sh", "--print-target"],
                                    env=env, capture_output=True, text=True, timeout=10)
            if cpu == "unknown":
                self.assertNotEqual(result.returncode, 0)
            else:
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, "macos-aarch64\n")

    def pack(self, suffix, issue):
        payload = {"bad-probe": b"#!/bin/sh\nexit 3\n", "empty": b"",
                   "wrong-tool": b"#!/bin/sh\necho 'other tool'\n"}
        with tarfile.open(self.archive, "w:gz") as archive:
            for name in ("prpl", "prpl-jq", "prpl-grep", "prpl-task"):
                if name == "prpl" and issue == "missing":
                    continue
                if issue == "missing-task" and name == "prpl-task":
                    continue
                wrong = (issue == "mixed-tools" and name == "prpl-jq") or (issue == "mixed-cli" and name == "prpl")
                data = program("8.5.0" if wrong else "9.0.0", name)
                if name == "prpl":
                    data = payload.get(issue, data)
                entry = tarfile.TarInfo(f"prpl-v9.0.0/{name}{suffix}")
                entry.size = len(data)
                entry.mode = 0o755
                if issue == "link" and name == "prpl":
                    entry.type = tarfile.SYMTYPE
                    entry.size = 0
                    entry.linkname = "prpl-jq" + suffix
                archive.addfile(entry, io.BytesIO(data))
        digest = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        if issue == "digest":
            digest = "0" * 64
        line = f"{digest}  {self.archive.name}\n"
        self.sums.write_text(line * (2 if issue == "duplicate" else 1))

    def exercise(self, command, suffix):
        programs = [self.bin / (name + suffix) for name in ("prpl", "prpl-jq", "prpl-grep", "prpl-task")]
        for item in programs:
            item.write_bytes(program("8.0.0", item.stem))
            item.chmod(0o755)
        for issue in ["duplicate", "digest", "missing", "empty", "wrong-tool", "bad-probe",
                      "mixed-cli", "mixed-tools", "missing-task", "link", "blocked", "repair"]:
            with self.subTest(issue=issue):
                self.pack(suffix, issue)
                blocked = programs[0]
                if issue == "blocked":
                    blocked.rename(self.root / "prior")
                    blocked.mkdir()
                result = subprocess.run(command, capture_output=True, text=True, timeout=30)
                if issue == "blocked":
                    blocked.rmdir()
                    (self.root / "prior").rename(blocked)
                self.assertEqual(result.returncode == 0, issue == "repair", result.stderr)
                expected = "9.0.0" if issue == "repair" else "8.0.0"
                self.assertEqual(sorted(self.bin.iterdir()), sorted(programs))
                for item in programs:
                    self.assertEqual(item.read_bytes(), program(expected, item.stem))
                    self.assertEqual(subprocess.check_output([item, "--version"]), f"{item.stem} {expected}\n".encode())

    def test_bash(self):
        self.exercise(["bash", "scripts/install.sh", "--prefix", self.root, "--archive", self.archive], "")

    def test_powershell(self):
        self.exercise(["pwsh", "-NoLogo", "-NoProfile", "-File", "scripts/install.ps1",
                       "-Prefix", self.root, "-Archive", self.archive], ".exe")


if __name__ == "__main__":
    unittest.main()
