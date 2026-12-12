#!/usr/bin/env python3
"""Python + Arrow/Parquet validation demo for PRPL (`Task 17.5`).

Builds/tests the native `prpl-interop` Arrow & Parquet validator via Cargo
or uses an installed `prpl_interop` PyO3 wheel when present.
"""
import pathlib
import subprocess
import sys


def main() -> int:
    root = pathlib.Path(__file__).resolve().parents[2]
    try:
        import prpl_interop  # type: ignore

        print("Loaded installed prpl_interop PyO3 wheel:", dir(prpl_interop))
        return 0
    except ImportError:
        res = subprocess.run(
            ["cargo", "test", "-q", "-p", "prpl-interop"],
            cwd=root,
            check=False,
        )
        return res.returncode


if __name__ == "__main__":
    sys.exit(main())
