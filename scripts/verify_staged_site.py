"""Rebuild the site from the proposed Git index, including newly staged examples."""

import os
from pathlib import Path
import subprocess
import sys

from staged_files import staged_files
from reviewed_pages import INVENTORY, review_errors

ROOT = Path(__file__).resolve().parents[1]
INPUTS = (INVENTORY, ".agents/skills/lang-bench-360/languages.toml", "Cargo.toml", "Cargo.lock", "README.md", "LICENSE", "crates",
          "runtime", "boards", "tests/hooks", "tests/language",
          "scripts", "examples", "docs", "benchmarks", "lang-bench-360", "web", "site")


def verify(checkout):
    git_dir = subprocess.check_output(
        ["git", "rev-parse", "--absolute-git-dir"], cwd=checkout, text=True
    ).strip()
    index = subprocess.check_output(
        ["git", "rev-parse", "--path-format=absolute", "--git-path", "index"], cwd=checkout, text=True
    ).strip()
    with staged_files(checkout, INPUTS) as staged:
        errors = list(review_errors(staged / "site", staged / INVENTORY))
        if errors:
            raise ValueError("\n".join(errors))
        env = dict(os.environ, GIT_DIR=git_dir, GIT_WORK_TREE=str(staged), GIT_INDEX_FILE=index)
        for script, option in (("generate_web_bundle_data.py", "--check"), ("build_pages.py", "--check-drift")):
            subprocess.run([sys.executable, "-B", staged / "scripts" / script, option],
                           cwd=staged, env=env, check=True)


if __name__ == "__main__":
    verify(ROOT)
