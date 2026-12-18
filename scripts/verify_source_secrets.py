"""Scan the candidate source tree with the same Gitleaks policy as the commit hook."""

from pathlib import Path
import os
import shutil
import subprocess
from tempfile import TemporaryDirectory


def scan(checkout):
    paths = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=checkout,
    )
    with TemporaryDirectory(prefix="prpl-source-scan-") as work:
        count = 0
        for item in sorted(set(paths.split(b"\0")) - {b""}):
            relative = Path(os.fsdecode(item))
            path = checkout / relative
            target = Path(work) / relative
            if path.is_symlink():
                target.parent.mkdir(parents=True, exist_ok=True)
                target.symlink_to(os.readlink(path))
            elif path.is_file():
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, target)
            else:
                continue
            count += 1
        print(f"Scanning {count} candidate source files.", flush=True)
        subprocess.run(
            ["gitleaks", "dir", "--redact", "--no-banner", "--config", ".gitleaks.toml", "."],
            cwd=work,
            check=True,
        )


if __name__ == "__main__":
    scan(Path(__file__).resolve().parents[1])
