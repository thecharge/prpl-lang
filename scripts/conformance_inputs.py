"""Bind a compiler run to its executable, test inventory and private working files."""

import csv
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
from contextlib import contextmanager

SUITE = Path(__file__).resolve().parents[1] / "tests/language/conformance"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inventory(tree):
    with (tree / "inventory.csv").open(newline="", encoding="utf-8") as stream:
        rows = list(csv.DictReader(stream))
    expected = {row["source"]: row["command"] for row in rows}
    if not expected or len(expected) != len(rows):
        raise ValueError("Missing or duplicate conformance case")
    paths = [*(tree / "cases").glob("*.prpl"), *(tree / "pkgs").rglob("*.prpl")]
    actual = {p.relative_to(tree).as_posix() for p in paths if p.read_text().startswith("// covers:")}
    if actual != expected.keys():
        raise ValueError(f"Conformance inventory differs: {sorted(actual ^ expected.keys())}")
    return expected


def identity(path):
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_ctime_ns


class Candidate:
    def __init__(self, path, expected):
        self.path = path
        self.signature = identity(path)
        self.expected = expected
        self.verify()

    def verify(self):
        if digest(self.path) != self.expected:
            raise ValueError("Compiler digest differs from the selected build")
        self.check_identity()

    def check_identity(self):
        if self.path.is_symlink() or identity(self.path) != self.signature:
            raise ValueError("Compiler changed during verification")


@contextmanager
def isolated_suite(candidate, suite=SUITE):
    with tempfile.TemporaryDirectory(prefix="prpl-conformance-") as directory:
        root = Path(directory)
        tree = root / "conformance"
        shutil.copytree(suite, tree)
        cache = root / "native-cache"
        cache.mkdir()
        scratch = root / "scratch"
        scratch.mkdir()
        env = dict(os.environ, TMPDIR=str(scratch), TMP=str(scratch), TEMP=str(scratch),
                   PRPL_REGISTRY=str(tree / "registry"), PRPL_NO_CACHE="1",
                   PRPL_CACHE_DIR=str(cache))
        print(f"Compiler SHA-256 {candidate.expected}. Native cache disabled. Test files: {root}", flush=True)
        try:
            yield tree, env
        finally:
            candidate.verify()
            if any(cache.iterdir()):
                raise ValueError("Conformance wrote to the disabled native cache")

def paired_tests(candidate, tree, env, path, args):
    """Run each engine from identical inputs and a stable absolute path."""
    import subprocess

    results = []
    effects = []
    with tempfile.TemporaryDirectory(prefix="prpl-paired-tests-", dir=tree.parent) as temp:
        folder = Path(temp) / "conformance"
        entry = folder / path.relative_to(tree)
        for engine, mode in (("vm", ["--vm"]), ("c11", [])):
            candidate.check_identity()
            shutil.copytree(tree, folder)
            results.append(subprocess.run(
                [candidate.path, "test", *mode, entry, *args], cwd=entry.parent,
                env=dict(env, PRPL_REGISTRY=str(folder / "registry")),
                text=True, capture_output=True, timeout=180,
            ))
            candidate.check_identity()
            effects.append({p.relative_to(folder): digest(p)
                            for p in folder.rglob("*") if p.is_file()})
            folder.rename(Path(temp) / engine)
    if effects[0] != effects[1]:
        raise ValueError("VM and native tests left different fixture files")
    return results
