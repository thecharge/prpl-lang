"""Check first-party C and C++ source with the repository's clang-format style."""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import tomllib

from check import POLICY, git_paths, read_source
from vendor import verified_git_files


NATIVE_EXTENSIONS = {".c", ".h", ".cc", ".hh", ".cpp", ".hpp", ".cxx", ".hxx"}


def check(staged):
    policy = tomllib.loads(read_source(POLICY, staged))["complexity"]
    paths = git_paths("ls-files", "--cached") if staged else git_paths(
        "ls-files", "--cached", "--others", "--exclude-standard"
    )
    native = [p for p in paths if Path(p).suffix.lower() in NATIVE_EXTENSIONS
              and not p.startswith(tuple(policy["copies"])) and (staged or Path(p).is_file())]
    if not native:
        return 0
    vendor = verified_git_files(policy["vendor"], staged)
    owned = sorted(set(native) - vendor)
    if not owned:
        return 0
    args = ["clang-format", "--dry-run", "--Werror", "--ferror-limit=1"]
    if not staged:
        return subprocess.run([*args, "--style=file:.clang-format", "--", *owned]).returncode
    # Use both the files and the formatting rules from the prospective commit.
    with TemporaryDirectory() as work:
        style = Path(work) / ".clang-format"
        style.write_text(read_source(".clang-format", True))
        for path in owned:
            result = subprocess.run([*args, f"--style=file:{style}", f"--assume-filename={path}"],
                                    input=read_source(path, True), text=True)
            if result.returncode:
                return result.returncode
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true")
    raise SystemExit(check(parser.parse_args().staged))
