"""Reject runner edits and shadow modules before the adapter starts."""

from pathlib import Path
import shutil
import sys
import tempfile

from runner_integrity import verify


def reject(root):
    try:
        verify(root)
    except ValueError:
        return
    raise AssertionError("Accepted modified benchmark code")


def test(source):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work).resolve()
        for file in source.rglob("*.py"):
            name = file.relative_to(source)
            if name.parts[0] in {".venv", "client", ".git"}:
                continue
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, root / name)
        verify(root)
        driver = root / "run.py"
        driver.write_text("raise SystemExit(0)")
        reject(root)
        shutil.copyfile(source / "run.py", driver)
        shadow = root / "httpx.py"
        shadow.touch()
        reject(root)
        shadow.unlink()
        verify(root)


if __name__ == "__main__":
    test(Path(sys.argv[1]).resolve())
