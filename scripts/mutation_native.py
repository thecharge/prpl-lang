"""Compile locked native TLS once inside a multi-group mutation campaign."""

import os
from pathlib import Path
import subprocess

from release_receipts import digest


def install_root(build):
    outputs = list(build.glob("debug/build/openssl-sys-*/output"))
    if len(outputs) != 1:
        raise ValueError("Expected one fresh openssl-sys build")
    lines = outputs[0].read_text().splitlines()
    required = {"cargo:vendored=1", "cargo:rustc-link-lib=static=ssl",
                "cargo:rustc-link-lib=static=crypto"}
    roots = [Path(line.removeprefix("cargo:root=")) for line in lines if line.startswith("cargo:root=")]
    if len(roots) != 1 or not required.issubset(lines):
        raise ValueError("Expected static libraries built from the locked vendored source")
    root = roots[0].resolve(strict=True)
    if not root.is_relative_to(build.resolve(strict=True)):
        raise ValueError("Native build escaped the campaign")
    return root


def inventory(root, freeze=False):
    files = {}
    for path in root.rglob("*"):
        if path.is_symlink():
            raise ValueError("Unexpected link in the native build")
        if path.is_dir():
            continue
        if freeze:
            path.chmod(0o444)
        if path.stat().st_mode & 0o222:
            raise ValueError("Writable native dependency")
        files[path.relative_to(root).as_posix()] = digest(path)
    if not {"include/openssl/opensslv.h", "lib/libssl.a", "lib/libcrypto.a"} <= files.keys():
        raise ValueError("Missing native library or header")
    return files


def with_native_build(work, run):
    # Single-package fixtures have no vendored dependencies.
    if not Path("scripts/native_dependency.py").is_file():
        return run({})
    if any(key.startswith("OPENSSL_") or "_OPENSSL_" in key for key in os.environ):
        raise ValueError("Remove OpenSSL overrides before mutation qualification")
    build = work / "native"
    build.mkdir()
    env = dict(os.environ, TMPDIR=str(work), CARGO_TARGET_DIR=str(build),
               CARGO_BUILD_BUILD_DIR=str(build), CARGO_PROFILE_TEST_DEBUG="0",
               RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="")
    subprocess.run(["cargo", "build", "--locked", "--profile", "test", "-p", "openssl-sys",
                    '--config=profile.test.package."*".opt-level=0'], env=env, check=True)
    root = install_root(build)
    expected = inventory(root, freeze=True)
    # Direct openssl-sys to this exact private installation. Never search the host.
    status = run({"OPENSSL_NO_VENDOR": "1", "OPENSSL_STATIC": "1", "OPENSSL_DIR": str(root),
                  "OPENSSL_LIB_DIR": str(root / "lib"), "OPENSSL_INCLUDE_DIR": str(root / "include")})
    if expected != inventory(root):
        raise ValueError("Native dependencies changed during mutation testing")
    return status
