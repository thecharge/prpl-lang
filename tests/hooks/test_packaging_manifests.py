"""Automated manifest, packaging, and cross-release workflow validation tests."""

import json
from pathlib import Path
import re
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
        self.assertEqual(
            set(triggers.keys()),
            {"workflow_dispatch"},
            "worker workflow must be strictly on: workflow_dispatch ONLY (zero push triggers)",
        )

        inputs = triggers["workflow_dispatch"]["inputs"]
        self.assertEqual(set(inputs.keys()), {"candidate_sha", "target", "run_tests"})
        self.assertTrue(inputs["candidate_sha"]["required"])
        self.assertEqual(inputs["candidate_sha"]["type"], "string")
        self.assertEqual(inputs["target"]["type"], "choice")
        self.assertEqual(inputs["target"]["default"], "all")
        self.assertEqual(
            inputs["target"]["options"],
            ["all", "linux-x86_64", "linux-aarch64", "macos-aarch64", "macos-x86_64", "windows-x86_64"],
        )
        self.assertEqual(inputs["run_tests"]["type"], "boolean")
        self.assertTrue(inputs["run_tests"]["default"])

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

        for job_name, job in wf["jobs"].items():
            for env_key, env_val in (job.get("env") or {}).items():
                self.assertNotIn(
                    "runner.",
                    str(env_val),
                    f"job-level env {job_name}.{env_key} must not reference runner context (disallowed by GitHub Actions)",
                )

        for expected_os in ("ubuntu-latest", "ubuntu-24.04-arm", "macos-15", "macos-15-intel", "windows-latest"):
            self.assertIn(expected_os, wf_text, f"worker matrix must include native runner {expected_os}")
        self.assertNotIn("macos-14", wf_text, "macos-14 is retired by GitHub Actions")
        self.assertNotIn("matrix.target != 'x86_64-apple-darwin'", wf_text, "macos-15-intel runs native smoke tests")

    def test_cross_release_workflow_worker_pool_security_and_pinning(self):
        wf_text = WORKFLOW_PATH.read_text(encoding="utf-8")
        wf = yaml.safe_load(wf_text)
        jobs = wf["jobs"]

        self.assertEqual(
            wf.get("permissions"),
            {"contents": "read", "id-token": "write", "attestations": "write"},
            "worker must hold read-only contents plus attestation OIDC permissions only",
        )
        self.assertNotIn("contents: write", wf_text, "worker must never request contents: write")
        self.assertNotIn("publish-homebrew-tap", jobs, "worker must not run publisher jobs")
        for forbidden in ("gh release upload", "gh release create", "git push"):
            self.assertNotIn(forbidden, wf_text, f"worker must never execute {forbidden!r}")

        self.assertIn("plan-matrix", jobs)
        self.assertIn("build-matrix", jobs)
        build_job = jobs["build-matrix"]
        self.assertEqual(build_job.get("needs"), "plan-matrix")

        checkout_steps = [
            step for step in build_job["steps"] if str(step.get("uses", "")).startswith("actions/checkout@")
        ]
        self.assertEqual(len(checkout_steps), 1)
        self.assertEqual(
            (checkout_steps[0].get("with") or {}).get("ref"),
            "${{ needs.plan-matrix.outputs.candidate_sha }}",
        )

        upload_steps = [
            step for step in build_job["steps"] if str(step.get("uses", "")).startswith("actions/upload-artifact@")
        ]
        self.assertEqual(len(upload_steps), 1)
        upload_with = upload_steps[0].get("with") or {}
        self.assertEqual(
            upload_with.get("name"),
            "prpl-${{ env.CANDIDATE_SHA }}-${{ matrix.asset_target }}-${{ github.run_attempt }}",
        )
        self.assertEqual(upload_with.get("if-no-files-found"), "error")

        sha_pin_re = re.compile(r"^actions/[a-z-]+@[0-9a-f]{40}$")
        used_actions = []
        for job_name, job in jobs.items():
            for step in job.get("steps", []):
                if "uses" in step:
                    uses = str(step["uses"])
                    used_actions.append(uses)
                    self.assertRegex(
                        uses,
                        sha_pin_re,
                        f"{job_name}: action {uses!r} must be pinned to a full 40-char commit SHA",
                    )
                if "run" in step:
                    self.assertNotIn(
                        "${{",
                        str(step["run"]),
                        f"{job_name} step {step.get('name')!r} must pass expressions via env:, never interpolate in run:",
                    )
        self.assertGreaterEqual(len(used_actions), 5)

        for required in (
            '[[ "$EXPECTED_SHA" =~ ^[0-9a-f]{40}$ ]]',
            'test "$(git rev-parse HEAD)" = "$EXPECTED_SHA"',
            "rustup toolchain install 1.101.0 --profile minimal --no-self-update",
            "rustup default 1.101.0",
            "rustc -vV",
            "cargo -vV",
            "cmake --version",
            "rm -f .cargo/config.toml",
            "python3 -m zipfile -c",
        ):
            self.assertIn(required, wf_text, f"workflow missing required invariant: {required!r}")
        self.assertNotIn("rustup toolchain install stable", wf_text)
        self.assertNotIn("rustup default stable", wf_text)

    def test_cross_release_workflow_stateless_single_target_isolation(self):
        wf_text = WORKFLOW_PATH.read_text(encoding="utf-8")
        wf = yaml.safe_load(wf_text)
        jobs = wf["jobs"]

        plan_step = jobs["plan-matrix"]["steps"][0]
        all_targets = json.loads(plan_step["env"]["ALL_TARGETS_JSON"])
        self.assertEqual(
            [entry["asset_target"] for entry in all_targets],
            ["linux-x86_64", "linux-aarch64", "macos-aarch64", "macos-x86_64", "windows-x86_64"],
        )
        single = [entry for entry in all_targets if entry["asset_target"] == "windows-x86_64"]
        self.assertEqual(len(single), 1)
        self.assertEqual(single[0]["os"], "windows-latest")

        build_job = jobs["build-matrix"]
        self.assertEqual(
            build_job["strategy"]["matrix"],
            "${{ fromJson(needs.plan-matrix.outputs.matrix) }}",
            "build-matrix must consume filtered single-target matrix from plan-matrix",
        )

        cache_steps = [
            step for step in build_job["steps"] if str(step.get("uses", "")).startswith("actions/cache@")
        ]
        self.assertEqual(len(cache_steps), 1)
        cache_with = cache_steps[0].get("with") or {}
        self.assertEqual(
            cache_with.get("key"),
            "prpl-${{ runner.os }}-${{ matrix.target }}-1.101.0-${{ hashFiles('Cargo.lock') }}",
            "cache key must be isolated per runner OS, Rust target triple, pinned toolchain, and Cargo.lock",
        )

        for forbidden in ("git commit", "git tag", "Formula/prpl.rb", "bucket/prpl.json"):
            self.assertNotIn(forbidden, wf_text, f"stateless worker must never mutate {forbidden!r}")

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
