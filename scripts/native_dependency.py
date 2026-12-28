"""Build the locked vendored Z3 once and expose only a verified static archive."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

PURPOSE = "vendored-z3"
INPUTS = (
    "Cargo.toml",
    ".cargo/config.toml",
    "scripts/native_dependency.py",
    "scripts/build_release_cli.sh",
    "scripts/release_toolchain.sh",
)


def scratch_parent():
    shm = Path("/dev/shm")
    if shm.is_dir() and os.access(shm, os.W_OK):
        return shm
    return None


def locked_dependencies(tree, lock):
    """Include every resolved Z3 feature and checksum, excluding unrelated workspace crates."""
    selected = {}
    for line in tree.splitlines():
        name, version, *_ = line.split()
        (record,) = (p for p in lock["package"] if p["name"] == name and "v" + p["version"] == version)
        if not record.get("checksum") or not record.get("source", "").startswith("registry+"):
            raise ValueError(f"Unverified native dependency {name}")
        selected[line] = record
    if not any(k.startswith("z3-sys ") for k in selected):
        raise ValueError("Missing Z3 dependency")
    return selected


def identity():
    files = {name: digest(ROOT / name) for name in INPUTS}
    tree = subprocess.check_output(
        [
            "cargo",
            "tree",
            "--locked",
            "--offline",
            "-p",
            "z3-sys",
            "--prefix",
            "none",
            "--format",
            "{p} {f}",
            "--no-dedupe",
        ],
        cwd=ROOT,
        text=True,
    )
    files["locked"] = locked_dependencies(tree, tomllib.loads((ROOT / "Cargo.lock").read_text()))
    for tool in ("cc", "c++", "ar", "cmake", "make"):
        files[tool] = digest(Path(shutil.which(tool)).resolve())
    for tool in ("cargo", "rustc"):
        files[tool] = subprocess.check_output([tool, "-vV"], text=True)
    return fingerprint(files)


def verify(folder):
    receipt = load(folder / "result.json", PURPOSE)
    archive = folder / "libz3.a"
    if folder.is_symlink() or archive.stat().st_mode & 0o222:
        raise ValueError("Expected read-only vendored Z3")
    if receipt != {"inputs": identity(), "archive": digest(archive)}:
        raise ValueError("Changed vendored Z3 inputs or bytes")
    return folder


def prepare(folder):
    start = time.monotonic()
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="prpl-z3-", dir=scratch_parent()) as temp:
        build = Path(temp)
        subprocess.run(
            [
                "bash",
                "-ec",
                'ROOT=$PWD; source scripts/build_release_cli.sh; build_native_dependency "$1"',
                "prepare",
                str(build),
            ],
            cwd=ROOT,
            check=True,
        )
        (archive,) = (build / "release/build").glob("z3-sys-*/out/lib*/libz3.a")
        if folder.name != identity():
            raise ValueError("Native build inputs changed")
        folder.mkdir(exist_ok=True)
        if folder.is_symlink():
            raise ValueError("Unsafe dependency destination")
        with tempfile.TemporaryDirectory(dir=folder) as incoming:
            staged = Path(incoming) / "libz3.a"
            shutil.copyfile(archive, staged)
            if digest(staged) != digest(archive):
                raise ValueError("Native archive copy mismatch")
            staged.chmod(0o444)
            staged.replace(folder / "libz3.a")
        seal(folder / "result.json", PURPOSE, {"inputs": folder.name, "archive": digest(folder / "libz3.a")})
    for stale in folder.parent.iterdir():
        if stale != folder and stale.is_dir() and not stale.is_symlink():
            shutil.rmtree(stale, ignore_errors=True)
    print(f"Prepared vendored Z3 in {time.monotonic() - start:.2f}s", file=sys.stderr)


if __name__ == "__main__":
    directory = CACHE / PURPOSE / identity()
    if sys.argv[1:] == ["prepare"]:
        prepare(directory)
    elif sys.argv[1:] != ["verify"]:
        raise SystemExit("Expected prepare or verify")
    print(verify(directory))
