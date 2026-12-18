"""Read selected files from the proposed Git commit in an isolated directory."""

from contextlib import contextmanager
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


@contextmanager
def staged_files(checkout, paths):
    with TemporaryDirectory(prefix="prpl-staged-") as work:
        tracked = subprocess.check_output(["git", "ls-files", "-z", "--", *paths], cwd=checkout)
        subprocess.run(["git", "checkout-index", "-z", "--stdin", f"--prefix={work}/"],
                       input=tracked, cwd=checkout, check=True)
        yield Path(work)
