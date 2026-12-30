"""Automated manifest, packaging, and cross-release workflow validation tests."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import yaml

ROOT = Path(__file__).resolve().parents[2]
RENDER_SCRIPT = ROOT / "scripts/render_package_manifests.py"
WORKFLOW_PATH = ROOT / ".github/workflows/cross-release.yml"
PS1_PATH = ROOT / "packaging/windows/install.ps1"


def sample_checksums(tag: str) -> tuple[dict[str, str], str]:
    shas = {
        "macos-aarch64.tar.gz": "1" * 64,
        "macos-x86_64.tar.gz": "2" * 64,
        "linux-aarch64.tar.gz": "3" * 64,
        "linux-x86_64.tar.gz": "4" * 64,
        "windows-x86_64.zip": "a" * 64,
    }
    text = "\n".join(f"{digest}  prpl-{tag}-{suffix}" for suffix, digest in shas.items()) + "\n"
    return shas, text


class PackagingManifestSuite(unittest.TestCase):
    def test_cross_release_workflow_triggers_smoke_tests_and_bundles(self):
        wf_text = WORKFLOW_PATH.read_text(encoding="utf-8")
        wf = yaml.safe_load(wf_text)
        triggers = wf.get("on", wf.get(True))
        self.assertIn("push", triggers)
        self.assertEqual(triggers["push"]["tags"], ["v*"])
        self.assertIn("workflow_dispatch", triggers)

        for binary in ("prpl-task", "prpl-jq", "prpl-grep", "man/prpl.1"):
            self.assertIn(binary, wf_text, f"workflow must bundle {binary}")

        for smoke in (
            "--version",
            "check examples/01_hello.prpl",
            "run examples/01_hello.prpl",
            "--help",
            "prpl-jq",
            "prpl-grep",
        ):
            self.assertIn(smoke, wf_text, f"workflow must run smoke test: {smoke}")

        self.assertIn("REPLACE_WITH_", wf_text, "publish job must reject placeholder digests")
        for job_name, job in wf["jobs"].items():
            for env_key, env_val in (job.get("env") or {}).items():
                self.assertNotIn(
                    "runner.",
                    str(env_val),
                    f"job-level env {job_name}.{env_key} must not reference runner context (disallowed by GitHub Actions)",
                )
        matrix = wf["jobs"]["build-matrix"]["strategy"]["matrix"]["include"]
        oses = {entry["os"] for entry in matrix}
        self.assertTrue({"ubuntu-latest", "ubuntu-24.04-arm", "macos-15", "windows-latest"}.issubset(oses))
        self.assertNotIn("macos-14", oses, "macos-14 is retired by GitHub Actions")

    def test_rendered_manifests_have_valid_schemas_and_zero_placeholders(self):
        version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
        tag = f"v{version}"
        shas, sums_text = sample_checksums(tag)

        with tempfile.TemporaryDirectory(prefix="prpl_manifests_") as td:
            work = Path(td)
            sums = work / "SHA256SUMS.txt"
            sums.write_text(sums_text, encoding="utf-8")
            res = subprocess.run(
                [sys.executable, str(RENDER_SCRIPT), "--tag", tag, "--checksums", str(sums), "--root", str(work)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(res.returncode, 0, res.stderr)

            rendered_paths = [
                work / "Formula/prpl.rb",
                work / "bucket/prpl.json",
                work / "packaging/winget/thecharge.prpl.yaml",
                work / "packaging/windows/install.ps1",
                work / "packaging/snap/snapcraft.yaml",
            ]
            for path in rendered_paths:
                content = path.read_text(encoding="utf-8")
                self.assertNotIn("REPLACE_WITH_", content, f"placeholder leaked into {path.name}")

            self._validate_homebrew(work / "Formula/prpl.rb", version, shas)
            self._validate_scoop(work / "bucket/prpl.json", version, shas)
            self._validate_winget(work / "packaging/winget/thecharge.prpl.yaml", version, shas)
            self._validate_snapcraft(work / "packaging/snap/snapcraft.yaml", version, shas)
            self._validate_windows_ps1(work / "packaging/windows/install.ps1", shas["windows-x86_64.zip"])

    def _validate_homebrew(self, path: Path, version: str, shas: dict[str, str]):
        formula = path.read_text(encoding="utf-8")
        self.assertIn("class Prpl < Formula", formula)
        self.assertIn(f'version "{version}"', formula)
        self.assertIn('bin.install "prpl"', formula)
        self.assertIn('bin.install "prpl-task"', formula)
        self.assertIn('man1.install "man/prpl.1"', formula)
        for key in ("macos-aarch64.tar.gz", "macos-x86_64.tar.gz", "linux-aarch64.tar.gz", "linux-x86_64.tar.gz"):
            self.assertIn(shas[key], formula)
        if shutil.which("ruby"):
            rb = subprocess.run(["ruby", "-c", str(path)], capture_output=True, text=True, timeout=15)
            self.assertEqual(rb.returncode, 0, rb.stderr)

    def _validate_scoop(self, path: Path, version: str, shas: dict[str, str]):
        scoop = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(scoop["version"], version)
        self.assertEqual(scoop["license"], "MIT")
        self.assertEqual(scoop["architecture"]["64bit"]["hash"], shas["windows-x86_64.zip"])
        self.assertIn("prpl.exe", scoop["bin"])
        self.assertIn("prpl-task.exe", scoop["bin"])
        self.assertEqual(scoop["autoupdate"]["hash"]["url"], "$baseurl/SHA256SUMS.txt")

    def _validate_winget(self, path: Path, version: str, shas: dict[str, str]):
        winget = yaml.safe_load(path.read_text(encoding="utf-8"))
        self.assertEqual(winget["PackageIdentifier"], "thecharge.prpl")
        self.assertEqual(winget["PackageVersion"], version)
        self.assertEqual(winget["ManifestType"], "singleton")
        installer = winget["Installers"][0]
        self.assertEqual(installer["Architecture"], "x64")
        self.assertEqual(installer["InstallerType"], "zip")
        self.assertEqual(installer["InstallerSha256"], shas["windows-x86_64.zip"].upper())

    def _validate_snapcraft(self, path: Path, version: str, shas: dict[str, str]):
        snap = yaml.safe_load(path.read_text(encoding="utf-8"))
        self.assertEqual(snap["name"], "prpl")
        self.assertEqual(snap["version"], version)
        self.assertIn("prpl", snap["apps"])
        self.assertIn("prpl-task", snap["apps"])
        self.assertIn("amd64", snap["platforms"])
        self.assertIn("arm64", snap["platforms"])
        checksums = snap["parts"]["prpl"]["source-checksum"]
        self.assertIn({"on amd64": f"sha256/{shas['linux_x86_64.tar.gz'] if 'linux_x86_64.tar.gz' in shas else shas['linux-x86_64.tar.gz']}"}, checksums)
        self.assertIn({"on arm64": f"sha256/{shas['linux-aarch64.tar.gz']}"}, checksums)

    def _validate_windows_ps1(self, path: Path, expected_sha: str):
        ps1 = path.read_text(encoding="utf-8")
        self.assertIn(expected_sha, ps1)
        self.assertIn("Get-FileHash", ps1)
        self.assertIn("SHA-256 verification required", ps1)
        self.assertIn("SHA-256 mismatch", ps1)
        self.assertNotIn('-not $ExpectedSha256.StartsWith("REPLACE_WITH_")', ps1)

    def test_repo_install_ps1_fails_closed_on_placeholder_or_bad_sha(self):
        ps1 = PS1_PATH.read_text(encoding="utf-8")
        self.assertIn("$ExpectedSha256 -notmatch '^[0-9a-fA-F]{64}$'", ps1)
        self.assertIn('throw "SHA-256 verification required:', ps1)
        self.assertIn('throw "SHA-256 mismatch:', ps1)
        self.assertNotIn('-not $ExpectedSha256.StartsWith("REPLACE_WITH_")', ps1)


if __name__ == "__main__":
    unittest.main()
