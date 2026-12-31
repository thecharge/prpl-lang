#!/usr/bin/env python3
"""Real Quint + Apalache (`quint typecheck`, `quint test`, `quint verify`) runner (`Task 12.1`).

Zero fake/Python-BFS fallback: runs real `quint 0.22.4` + Apache-2.0 Apalache `0.46.1`
either natively on PATH or offline inside `prpl-ci-toolchain:local` (`--network=none`).
"""

from __future__ import annotations

import shutil
import os
import subprocess
import sys
import time
from pathlib import Path

from reference import check_reference

DIR = Path(__file__).resolve().parent
ROOT = DIR.parent.parent
TOOLCHAIN_IMAGE = subprocess.check_output([ROOT / "docker/toolchain-image"], text=True).strip()

SPECS: list[tuple[str, str, int]] = [
    ("scheduler_cap.qnt", "prpl_scheduler_cap", 8),
    ("mvcc_board.qnt", "prpl_mvcc_board", 8),
    ("stage_checkpoint.qnt", "prpl_stage_checkpoint", 8),
]

PROTOCOL_SPECS: list[tuple[str, str, int]] = [
    ("stage_rpc_protocol.qnt", "stage_rpc_protocol", 8),
    ("policy_engine.qnt", "policy_engine", 8),
]

ALL_SPECS: list[tuple[str, str, int]] = [*SPECS, *PROTOCOL_SPECS]


def run_in_toolchain(cmd: str) -> subprocess.CompletedProcess[str]:
    if shutil.which("quint") and shutil.which("java"):
        return subprocess.run(["bash", "-c", cmd], capture_output=True, text=True, check=False)
    docker = shutil.which("docker")
    if not docker:
        raise RuntimeError(
            f"Quint and Java are missing. Docker is unavailable for {TOOLCHAIN_IMAGE}."
        )
    inspect = subprocess.run(
        [docker, "image", "inspect", TOOLCHAIN_IMAGE],
        capture_output=True,
        text=True,
        check=False,
    )
    if inspect.returncode != 0:
        raise RuntimeError(
            f"The {TOOLCHAIN_IMAGE} image is missing. "
            f"Run docker build --load -f docker/ci-toolchain.Dockerfile -t {TOOLCHAIN_IMAGE} ."
        )
    return subprocess.run(
        [
            docker,
            "run",
            "--rm",
            "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
            "--network=none",
            "-v",
            f"{ROOT}:/workspace:ro",
            TOOLCHAIN_IMAGE,
            "bash",
            "-c",
            cmd,
        ],
        capture_output=True,
        text=True,
        check=False,
    )


def main() -> int:
    t0 = time.monotonic()
    base = str(DIR) if (shutil.which("quint") and shutil.which("java")) else "/workspace/formal/quint"
    shell_lines = ["set -euo pipefail", "cd /tmp"]
    for fname, mod, max_steps in ALL_SPECS:
        assert (DIR / fname).is_file(), f"missing Quint spec: {fname}"
        fpath = f"{base}/{fname}"
        shell_lines.append(f'quint typecheck "{fpath}"')
        shell_lines.append(f'quint test --main="{mod}" "{fpath}"')
        shell_lines.append(
            f'quint verify --main="{mod}" --invariant=inv_all --max-steps={max_steps} --verbosity=1 "{fpath}"'
        )

    proc = run_in_toolchain("\n".join(shell_lines))
    if proc.returncode != 0:
        print(proc.stdout, file=sys.stderr)
        print(proc.stderr, file=sys.stderr)
        return proc.returncode

    elapsed = time.monotonic() - t0
    ok_count = proc.stdout.count("[ok] No violation found")
    if ok_count != len(ALL_SPECS):
        print(
            f"ERROR: expected {len(ALL_SPECS)} Apalache `[ok] No violation found` verdicts, got {ok_count}\n"
            f"{proc.stdout}\n{proc.stderr}",
            file=sys.stderr,
        )
        return 1

    check_reference(DIR, SPECS, "--write-docs" in sys.argv)
    print(
        f"Quint + Apalache formal verification passed: {len(ALL_SPECS)}/{len(ALL_SPECS)} specs "
        f"(typecheck, test, and bounded verification) in {elapsed:.2f}s."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
