"""Build the locked vendored Z3 once and expose only a verified static archive."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

PURPOSE = "vendored-z3"
INPUTS = ("Cargo.toml", "Cargo.lock", "scripts/native_dependency.py", "scripts/build_release_cli.sh",
          "scripts/release_toolchain.sh")


def identity():
    files = {name: digest(ROOT / name) for name in INPUTS}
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
    with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
        build = Path(temp)
        subprocess.run(["bash", "-ec", 'ROOT=$PWD; source scripts/build_release_cli.sh; build_native_dependency "$1"',
                        "prepare", str(build)], cwd=ROOT, check=True)
        archive, = (build / "release/build").glob("z3-sys-*/out/lib*/libz3.a")
        if folder.name != identity():
            raise ValueError("Native build inputs changed")
        folder.mkdir(exist_ok=True)
        if folder.is_symlink():
            raise ValueError("Unsafe dependency destination")
        archive.chmod(0o444)
        archive.replace(folder / "libz3.a")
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
