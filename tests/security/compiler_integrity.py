"""Verify release compiler selection using inert files and independent identities."""

import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from preview_settings import verify_preview_settings
from verify_release_assets import check_compiler_digest


def verify_entry_points():
    verify_preview_settings(ROOT)
    guard = "scripts/release_toolchain.sh"
    with tempfile.TemporaryDirectory() as temp:
        missing = str(Path(temp) / "missing-wrapper")
        commands = (
            ["release.sh", "--dry-run"], ["scripts/verify_release.sh", temp],
            ["scripts/package_release.sh", "--verify", temp], ["scripts/verify_delivery.sh"],
            [".githooks/pre-push"],
        )
        for command in commands:
            result = subprocess.run(
                ["bash", *command], cwd=ROOT, env=dict(os.environ, RUSTC_WRAPPER=missing),
                capture_output=True, text=True, timeout=5,
            )
            assert result.returncode and "override rejected: RUSTC_WRAPPER" in result.stderr, result.stderr
        for key in ("RUSTC", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER",
                    "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER", "CC"):
            result = subprocess.run(
                ["bash", "-c", f"source {guard} && check_release_compiler_environment"],
                cwd=ROOT, env=dict(os.environ, **{key: missing}), capture_output=True, text=True,
            )
            assert result.returncode and f"override rejected: {key}" in result.stderr, result.stderr
        selected = subprocess.check_output(
            ["/bin/bash", "-c", f'source {guard} && check_release_compiler_environment && PATH="$(release_tool_path)" && command -v cargo'],
            cwd=ROOT, env=dict(os.environ, PATH=temp), text=True,
        )
        assert Path(selected.strip()).is_absolute() and not Path(selected.strip()).is_relative_to(temp)
        inherited = dict(os.environ, SOURCE_DATE_EPOCH="0", CMAKE_TOOLCHAIN_FILE=missing)
        environment = subprocess.check_output(
            ["bash", "-c", f"source {guard} && run_release_compiler /usr/bin/env"],
            cwd=ROOT, env=inherited, text=True,
        ).splitlines()
        assert all(not line.startswith("CMAKE_TOOLCHAIN_FILE=") for line in environment)
        assert "PRPL_NO_CACHE=1" in environment


def verify_archive_identity():
    original = b"reviewed compiler"
    expected = hashlib.sha256(original).hexdigest()
    for data in (original, b"substituted compiler", original):
        memory = io.BytesIO()
        with tarfile.open(fileobj=memory, mode="w") as archive:
            member = tarfile.TarInfo("package/prpl")
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))
        memory.seek(0)
        with tarfile.open(fileobj=memory) as archive:
            try:
                check_compiler_digest(archive, member.name, expected)
            except ValueError as exc:
                assert data != original and "independent release build" in str(exc)
            else:
                assert data == original, "Accepted substituted compiler bytes"


def verify_native_driver(compiler):
    with tempfile.TemporaryDirectory() as temp:
        project = Path(temp)
        main = project / "main.prpl"
        main.write_text('print("verified")\n')
        # A genuine installed driver in a project directory must also be ignored.
        driver = shutil.which("zig") or shutil.which("cc")
        assert driver, "Install Zig or a native C compiler for the recovery test"
        (project / Path(driver).name).symlink_to(Path(driver).resolve(strict=True))
        output = project / "program"
        command = [compiler, "build", main, "-o", output]
        for search in (".", str(project)):
            result = subprocess.run(command, cwd=project, env=dict(os.environ, PATH=search, PRPL_NO_CACHE="1"),
                                    text=True, capture_output=True)
            assert result.returncode and "found on PATH" in result.stderr, result.stderr
            assert not output.exists()
        subprocess.run(command, cwd=project, env=dict(os.environ, PRPL_NO_CACHE="1"), check=True)
        assert subprocess.check_output([output], cwd=project, text=True).strip() == "verified"
