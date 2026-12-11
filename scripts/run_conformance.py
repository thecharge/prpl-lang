#!/usr/bin/env python3
"""Run ALL 167 frozen P0 prototype conformance cases against the Rust `prpl` CLI (`--vm`).

Mirrors `prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance/run.py` without touching the
frozen prototype directory. Reports exact pass/fail counts and categorizes failures.
"""

from __future__ import annotations

import glob
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROTO_CONF = ROOT / "prototype" / "PRPL-Draft-6-E2E-v7" / "PRPL" / "conformance"
PRPL_BIN = ROOT / "target" / "debug" / "prpl"
STATIC_CODES = {f"E{n:03d}" for n in range(1, 37)} | {"E043", "E045", "E046", "E047", "E048"}


def parse_headers(src: str) -> dict:
    h: dict = {"covers": [], "expect": [], "contains": [], "stderr": []}
    for line in src.splitlines():
        m = re.match(r"//\s*([a-z-]+):\s?(.*)$", line.strip())
        if not m:
            continue
        key, val = m.group(1), m.group(2)
        if key == "covers":
            h["covers"] += [x.strip() for x in val.split(",") if x.strip()]
        elif key == "expect":
            h["expect"].append(val)
        elif key == "expect-contains":
            h["contains"].append(val)
        elif key == "expect-stderr":
            h["stderr"].append(val)
        else:
            h[key] = val.strip()
    return h


def run_case(path: Path) -> dict | None:
    src = path.read_text(encoding="utf-8")
    if not src.startswith("// covers:"):
        return None
    h = parse_headers(src)
    cmd = h.get("command", "run")
    argv = [str(PRPL_BIN), cmd]
    if cmd in ("run", "test"):
        argv.append("--vm")
    argv.append(str(path))
    if h.get("level"):
        argv += ["--level", h["level"]]
    if h.get("args"):
        argv += h["args"].split()

    env = dict(os.environ, PRPL_REGISTRY=str(PROTO_CONF / "registry"))
    p = subprocess.run(
        argv,
        capture_output=True,
        text=True,
        check=False,
        timeout=30,
        cwd=str(path.parent),
        env=env,
    )
    out, err, code = p.stdout, p.stderr, p.returncode
    problems: list[str] = []

    if "expect-error" in h:
        want = h["expect-error"]
        if code != 3 or want not in (out + err):
            problems.append(
                f"expected error {want} (exit 3), got exit {code}: {(err or out).strip()[:220]}"
            )
        if want in STATIC_CODES:
            cargv = [str(PRPL_BIN), "check", str(path)] + (
                ["--level", h["level"]] if h.get("level") else []
            )
            c = subprocess.run(
                cargv,
                capture_output=True,
                text=True,
                check=False,
                timeout=30,
                cwd=str(path.parent),
                env=env,
            )
            if c.returncode != 3 or want not in (c.stdout + c.stderr):
                problems.append(
                    f"prpl check missed {want} (exit {c.returncode}): {(c.stderr or c.stdout).strip()[:180]}"
                )
    if "expect-fault" in h:
        want = h["expect-fault"]
        if code != 2 or want not in (out + err):
            problems.append(
                f"expected fault {want} (exit 2), got exit {code}: {(err or out).strip()[:220]}"
            )
    if "expect-exit" in h and code != int(h["expect-exit"]):
        problems.append(
            f"expected exit {h['expect-exit']}, got {code}: {(err or out).strip()[:220]}"
        )
    if not any(k in h for k in ("expect-error", "expect-fault", "expect-exit")) and code != 0:
        problems.append(f"expected exit 0, got {code}: {(err or out).strip()[:220]}")
    if h["expect"]:
        got = out.rstrip("\n").split("\n") if out else []
        if got[: len(h["expect"])] != h["expect"]:
            problems.append(f"stdout differs: want={h['expect']!r} got={got!r}")
    for text in h["contains"]:
        if text not in (out + err):
            problems.append(f"stdout lacks {text!r}; got={(out + err).strip()[:220]!r}")
    for text in h["stderr"]:
        if text not in err:
            problems.append(f"stderr lacks {text!r}; got={err.strip()[:220]!r}")

    return {
        "file": str(path.relative_to(PROTO_CONF)),
        "command": cmd,
        "pass": not problems,
        "problems": problems,
    }


def main() -> int:
    if not PRPL_BIN.exists():
        subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    files = sorted(Path(p) for p in glob.glob(str(PROTO_CONF / "cases" / "*.prpl")))
    files += sorted(
        Path(p) for p in glob.glob(str(PROTO_CONF / "pkgs" / "**" / "*.prpl"), recursive=True)
    )
    results = [r for r in (run_case(f) for f in files) if r]
    passed = [r for r in results if r["pass"]]
    failed = [r for r in results if not r["pass"]]
    by_cmd = Counter(r["command"] for r in failed)

    verbose = "--verbose" in sys.argv or "-v" in sys.argv
    for r in failed:
        if verbose or len(failed) <= 200:
            print(f"FAIL [{r['command']}] {r['file']}")
            for prob in r["problems"]:
                print(f"      {prob}")

    print(f"\n=== Rust prpl-vm Conformance Score: {len(passed)} / {len(results)} passed ({len(failed)} failed) ===")
    if by_cmd:
        print("Failures by command:", dict(by_cmd))
    return 0 if not failed else 1


if __name__ == "__main__":
    raise SystemExit(main())
