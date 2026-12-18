"""Bind a successful local site check to its source, tools, policy and published files."""

import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

from verify_release_assets import digest

GATE = ("scripts/build_pages.py", "--check-drift")
SUCCESS = "GitHub Pages site/ matches fresh build (0 drift, 0 broken links)."


def checksum(data):
    return hashlib.sha256(data).hexdigest()


def inventory(root, files):
    rows = []
    for path in sorted(files):
        if path.is_symlink():
            value = ["link", os.readlink(path)]
        elif path.is_file():
            value = ["file", digest(path)]
        else:
            value = ["missing"]
        rows.append([str(path.relative_to(root)), *value])
    return checksum(json.dumps(rows, ensure_ascii=True).encode())


def identity(root):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root)

    tracked = {root / os.fsdecode(name) for name in git("ls-files", "-z").split(b"\0") if name}
    inputs = {path for path in tracked if not path.is_relative_to(root / "site")}
    artifacts = {p for p in (root / "site").rglob("*") if p.is_file() or p.is_symlink()}
    if not artifacts:
        raise ValueError("Missing published site artifacts")
    python = Path(sys.executable).resolve(strict=True)
    git_binary = Path(shutil.which("git")).resolve(strict=True)
    return {
        "commit": git("rev-parse", "HEAD").decode().strip(),
        "index": checksum(git("ls-files", "--stage", "-z")),
        "sources": inventory(root, inputs),
        "artifacts": inventory(root, artifacts),
        "policy": inventory(root, (root / x for x in ("AGENTS.md", ".githooks/pre-push", "scripts/verify_delivery.sh"))),
        "command": list(GATE),
        "toolchain": {str(python): digest(python), "git": digest(git_binary), "python": sys.version},
    }


class SiteVerification:
    """Only reuse the check executed by this invocation."""

    def __init__(self, root):
        self.root = root
        self.receipt = None
        self.executions = 0

    def run(self):
        before = identity(self.root)
        self.executions += 1
        self.receipt = None
        result = subprocess.run([sys.executable, "-B", *GATE], cwd=self.root, text=True,
                                capture_output=True, check=True)
        if SUCCESS not in result.stdout.splitlines() or identity(self.root) != before:
            raise ValueError("Incomplete site check or changed inputs")
        self.receipt = {"inputs": before, "exit": result.returncode, "result": SUCCESS}
        print(result.stdout.strip())

    def reuse(self):
        expected = {"inputs": identity(self.root), "exit": 0, "result": SUCCESS}
        if self.receipt != expected:
            recorded = (self.receipt or {}).get("inputs", {})
            changed = [key for key, value in expected["inputs"].items() if recorded.get(key) != value]
            raise ValueError(f"Incomplete site result or different verification inputs: {changed}")


def site_key(root):
    """Fingerprint a local check. Only the parent that saw success may reuse it."""
    tools = {name: digest(Path(shutil.which(name))) for name in ("vale", "node", "bash")}
    inputs = [identity(root), tools, sorted(os.environ.items())]
    return checksum(json.dumps(inputs, sort_keys=True).encode())


if __name__ == "__main__":
    print(site_key(Path(__file__).resolve().parents[1]))
