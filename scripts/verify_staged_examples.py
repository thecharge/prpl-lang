"""Run the candidate formatter on staged examples, including deeply nested packages."""

from pathlib import Path
import subprocess
import sys

from staged_files import staged_files


def verify(cli, checkout):
    with staged_files(checkout, ["examples/*.prpl"]) as staged:
        subprocess.run([cli, "fmt", "--check", "--max-depth", "0", "examples"], cwd=staged, check=True)


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(strict=True), Path.cwd())
