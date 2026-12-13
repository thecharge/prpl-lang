#!/usr/bin/env python3
"""Run ALL 167 frozen P0 prototype conformance cases against the Rust `prpl` CLI (`--vm`).

Mirrors `prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance/run.py` without touching the
frozen prototype directory. Reports exact pass/fail counts and categorizes failures.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

from conformance_contracts import check_effects, compare_engines, reconcile

ROOT = Path(__file__).resolve().parent.parent
PROTO_CONF = ROOT / "prototype" / "PRPL-Draft-6-E2E-v7" / "PRPL" / "conformance"
PRPL_BIN = Path(os.environ.get("PRPL_BIN", ROOT / "target/debug/prpl")).resolve()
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


def run_case(path: Path, tree: Path, differential: bool) -> dict:
    src = path.read_text(encoding="utf-8")
    h = parse_headers(src)
    cmd = h.get("command", "run")
    env = dict(os.environ, PRPL_REGISTRY=str(tree / "registry"))
    for name in ("TRACEPARENT", "PRPL_TRACEPARENT", "PRPL_OTEL_MODE", "PRPL_OTEL_OUT",
                 "PRPL_NODE_ID", "PRPL_TRANSPORT"):
        env.pop(name, None)

    def invoke(*args):
        return subprocess.run([PRPL_BIN, *args], capture_output=True, text=True,
                              timeout=90, cwd=path.parent, env=env)

    reconcile(path, h, invoke)
    flags = ["--vm"] if cmd in ("run", "test") else []
    if cmd == "fmt":
        flags.append("--check")
    args = [path]
    if h.get("level"):
        args += ["--level", h["level"]]
    args += h.get("args", "").split()
    result = invoke(cmd, *flags, *args)
    problems = check_output(result, h, path, invoke)
    check_effects(path, src, result, invoke)
    comparison = None
    if differential and cmd == "run":
        comparison = compare_engines(path, result, invoke(cmd, *args))
    return {"file": str(path.relative_to(tree)), "command": cmd, "comparison": comparison,
            "pass": not problems, "problems": problems}


def check_output(result, h, path, invoke):
    out, err, code = result.stdout, result.stderr, result.returncode
    problems = []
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
            c = invoke(*cargv[1:])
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

    return problems


def main() -> int:
    if "PRPL_BIN" not in os.environ:
        subprocess.run(["cargo", "build", "--locked", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    differential = "--differential" in sys.argv
    results = []
    with tempfile.TemporaryDirectory(prefix="prpl-conformance-") as work:
        tree = Path(work) / "conformance"
        shutil.copytree(PROTO_CONF, tree)
        # Discard the prototype's old trace only in the scratch copy.
        (tree / "pkgs/settings_profile/spans.jsonl").unlink(missing_ok=True)
        files = sorted((tree / "cases").glob("*.prpl")) + sorted((tree / "pkgs").rglob("*.prpl"))
        for path in files:
            if not path.read_text().startswith("// covers:"):
                continue
            try:
                results.append(run_case(path, tree, differential))
            except (ValueError, KeyError, OSError, subprocess.TimeoutExpired) as exc:
                results.append({"file": str(path.relative_to(tree)), "pass": False,
                                "command": "contract", "problems": [str(exc)]})
    compared = Counter(r["comparison"] for r in results if r.get("comparison"))
    if differential:
        print(f"VM/C11 comparisons: {compared.total()}/127", dict(compared))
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
    return int(bool(failed) or len(results) != 167 or (differential and compared.total() != 127))


if __name__ == "__main__":
    raise SystemExit(main())
