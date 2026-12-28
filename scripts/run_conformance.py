#!/usr/bin/env python3
"""Run the maintained language cases with the selected PRPL compiler."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from conformance_contracts import check_effects, compare_engines, check_controls, compare_tests
from conformance_inputs import Candidate, SUITE, digest, inventory, isolated_suite, paired_tests
from conformance_reference import verify_reference

ROOT = Path(__file__).resolve().parent.parent
PRPL_BIN = Path(os.environ.get("PRPL_BIN", ROOT / "target/debug/prpl")).absolute()


def parse_headers(src: str) -> dict:
    h: dict = {"covers": [], "expect": [], "contains": [], "stderr": [], "canonical": []}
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
        elif key == "canonical":
            h["canonical"].append(val)
        elif key == "expect-stderr":
            h["stderr"].append(val)
        else:
            h[key] = val.strip()
    return h


def run_case(path, tree, differential, candidate, environment, command) -> dict:
    src = path.read_text(encoding="utf-8")
    h = parse_headers(src)
    cmd = h.get("command", "run")
    if cmd != command:
        raise ValueError(f"Expected {command}, got {cmd}")
    env = environment.copy()
    for name in ("TRACEPARENT", "PRPL_TRACEPARENT", "PRPL_OTEL_MODE", "PRPL_OTEL_OUT",
                 "PRPL_NODE_ID", "PRPL_TRANSPORT"):
        env.pop(name, None)

    def invoke(*args):
        candidate.check_identity()
        return subprocess.run([candidate.path, *args], capture_output=True, text=True,
                              timeout=90, cwd=path.parent, env=env)

    check_controls(tree, h, invoke)
    h["contains"] = [line.replace("{package}", str(path.parent)) for line in h["contains"]]
    flags = ["--vm"] if cmd in ("run", "test") else []
    if cmd == "fmt":
        flags.append("--check")
    args = [path]
    if h.get("level"):
        args += ["--level", h["level"]]
    args += h.get("args", "").split()
    comparison = None
    if differential and cmd == "test":
        result, native = paired_tests(candidate, tree, env, path, args[1:])
        comparison = compare_tests(result, native)
    else:
        result = invoke(cmd, *flags, *args)
    problems = check_output(result, h, path, invoke)
    check_effects(path, src, result, invoke, h)
    if differential and cmd == "run":
        comparison = compare_engines(path, result, invoke(cmd, *args), h)
    return {"file": str(path.relative_to(tree)), "command": cmd, "comparison": comparison,
            "exit": result.returncode, "covers": h["covers"],
            "pass": not problems, "problems": problems}


def check_expected_error(result, h, path, invoke):
    out, err, code = result.stdout, result.stderr, result.returncode
    problems = []
    if "expect-error" in h:
        want = h["expect-error"]
        if code != 3 or want not in (out + err):
            problems.append(
                f"expected error {want} (exit 3), got exit {code}: {(err or out).strip()[:220]}"
            )
        if h.get("command", "run") == "run":
            cargv = ["check", str(path)] + (
                ["--level", h["level"]] if h.get("level") else []
            )
            c = invoke(*cargv)
            if c.returncode != 3 or want not in (c.stdout + c.stderr):
                problems.append(
                    f"prpl check missed {want} (exit {c.returncode}): {(c.stderr or c.stdout).strip()[:180]}"
                )
    return problems


def check_output(result, h, path, invoke):
    out, err, code = result.stdout, result.stderr, result.returncode
    problems = []
    problems.extend(check_expected_error(result, h, path, invoke))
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
    problems.extend(check_text_output(out, err, h))
    return problems


def check_text_output(out, err, h):
    problems = []
    if h["expect"]:
        got = out.rstrip("\n").split("\n") if out else []
        if got != h["expect"]:
            problems.append(f"stdout differs: want={h['expect']!r} got={got!r}")
    for text in h["contains"]:
        if text not in (out + err):
            problems.append(f"stdout lacks {text!r}; got={(out + err).strip()[:220]!r}")
    for text in h["stderr"]:
        if text not in err:
            problems.append(f"stderr lacks {text!r}; got={err.strip()[:220]!r}")

    return problems


def run_cases(differential, candidate):
    with isolated_suite(candidate) as (tree, environment):
        items = list(inventory(tree).items())
        workers = max(1, int(os.environ.get("PRPL_CONFORMANCE_WORKERS", "6")))

        def _one(pair):
            name, command = pair
            try:
                return run_case(tree / name, tree, differential, candidate, environment, command)
            except (ValueError, KeyError, OSError, subprocess.TimeoutExpired) as exc:
                return {"file": name, "pass": False, "command": command, "problems": [str(exc)]}

        if workers == 1 or len(items) <= 1:
            return [_one(item) for item in items]
        with ThreadPoolExecutor(max_workers=workers) as pool:
            return list(pool.map(_one, items))


def report_outcomes(results):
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
    return failed


def main() -> int:
    if "PRPL_BIN" not in os.environ:
        subprocess.run(["cargo", "build", "--locked", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    differential = "--differential" in sys.argv
    expected = os.environ.get("PRPL_COMPILER_SHA256") or digest(PRPL_BIN)
    cases = inventory(SUITE)
    paired = sum(command in {"run", "test"} for command in cases.values())
    results = run_cases(differential, Candidate(PRPL_BIN, expected))
    compared = Counter(r["comparison"] for r in results if r.get("comparison"))
    if differential:
        print(f"VM/C11 comparisons: {compared.total()}/{paired}", dict(compared))
    failed = report_outcomes(results)
    if failed or len(results) != len(cases) or (differential and compared.total() != paired):
        return 1
    if differential:
        verify_reference(results, "--write-docs" in sys.argv)
    elif "--write-docs" in sys.argv:
        raise ValueError("Writing the conformance guide requires --differential.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
