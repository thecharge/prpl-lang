"""Private, untracked inputs must never enter recursive public site exports."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        for directory in ("scripts", "tests/wasm"):
            (base / directory).mkdir(parents=True)
        for name in ("site_sources.py", "verify_wasm_targets.sh"):
            shutil.copyfile(ROOT / "scripts" / name, base / "scripts" / name)
        for case in (ROOT / "tests/wasm").glob("*.prpl"):
            if case.stem != "bas_strings":
                shutil.copyfile(case, base / "tests/wasm" / case.name)
        (base / "tests/language").symlink_to(ROOT / "tests/language")
        result = subprocess.run(
            ["bash", "scripts/verify_wasm_targets.sh"], cwd=base,
            env={**os.environ, "PRPL_BIN": sys.executable}, capture_output=True, text=True,
        )
        assert result.returncode and "Missing WASM fixture: tests/wasm/bas_strings.prpl" in result.stderr, result
        subprocess.run(["git", "init", "-q"], cwd=base, check=True)
        (base / "examples").mkdir()
        (base / "examples/demo.prpl").write_text("print(1)")
        (base / "examples/local.prpl").write_text("private fixture")
        (base / "examples/.gitignore").write_text("local.prpl")
        (base / "examples/link.prpl").symlink_to("local.prpl")
        subprocess.run(["git", "add", "examples/demo.prpl", "examples/link.prpl"], cwd=base, check=True)
        sys.path.insert(0, str(base / "scripts"))
        from site_sources import public_file
        assert public_file(base / "examples/demo.prpl")
        assert not public_file(base / "examples/local.prpl")
        try:
            public_file(base / "examples/link.prpl")
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted symlink into ignored inputs")
        print("Rejected missing WASM fixture, ignored site input and tracked symlink.")


if __name__ == "__main__":
    main()
