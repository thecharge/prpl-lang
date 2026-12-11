#!/usr/bin/env python3
"""Run the PRPL conformance suite on the VM (S-CNF-1 to S-CNF-3).

Each test file starts with `// covers: S-...`. Optional headers: `// level: N`, `// command: run|test|prove|check|ast|fmt|sec|profile`,
`// args: ...`. Expectations: `// expect: line` (exact stdout lines, in order), `// expect-contains: text`,
`// expect-error: E003`, `// expect-fault: F001`, `// expect-exit: N`, `// expect-stderr: text`.
"""

import glob
import json
import os
import re
import subprocess
import sys


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


HERE = os.path.dirname(os.path.abspath(__file__))
VM = os.path.join(HERE, "..", "vm", "prpl")


# Errors the checker must find before anything runs. The others come from tools (doc, test, mutate).
STATIC_CODES = {f"E{n:03d}" for n in range(1, 37)} | {"E043", "E045", "E046", "E047", "E048"}


def headers(src):
    h = {"covers": [], "expect": [], "contains": [], "stderr": []}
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


def run_case(path):
    src = read_text(path)
    if not src.startswith("// covers:"):
        return None
    h = headers(src)
    cmd = h.get("command", "run")
    argv = [sys.executable, VM, cmd, path]
    if h.get("level"):
        argv += ["--level", h["level"]]
    if h.get("args"):
        argv += h["args"].split()
    env = dict(os.environ, PRPL_REGISTRY=os.path.join(HERE, "registry"))
    p = subprocess.run(argv, capture_output=True, text=True, check=False, timeout=120, cwd=os.path.dirname(path), env=env)
    out, err, code = p.stdout, p.stderr, p.returncode
    problems = []
    if "expect-error" in h:
        want = h["expect-error"]
        if code != 3 or want not in (out + err):
            problems.append(f"expected compile error {want}, got exit {code}: {(err or out).strip()[:300]}")
        if want in STATIC_CODES:  # S-CNF-5: a static error must come from the checker, without running anything
            cargv = [sys.executable, VM, "check", path] + (["--level", h["level"]] if h.get("level") else [])
            c = subprocess.run(cargv, capture_output=True, text=True, check=False, timeout=120, cwd=os.path.dirname(path), env=env)
            if c.returncode != 3 or want not in (c.stdout + c.stderr):
                problems.append(f"prpl check did not find {want} without running the code (exit {c.returncode})")
    if "expect-fault" in h:
        want = h["expect-fault"]
        if code != 2 or want not in err:
            problems.append(f"expected fault {want}, got exit {code}: {err.strip()[:300]}")
    if "expect-exit" in h and code != int(h["expect-exit"]):
        problems.append(f"expected exit {h['expect-exit']}, got {code}: {err.strip()[:300]}")
    if not any(k in h for k in ("expect-error", "expect-fault", "expect-exit")) and code != 0:
        problems.append(f"expected exit 0, got {code}: {(err or out).strip()[:300]}")
    if h["expect"]:
        got = out.rstrip("\n").split("\n") if out else []
        if got[: len(h["expect"])] != h["expect"]:
            problems.append(f"stdout differs.\n      want: {h['expect']}\n      got:  {got}")
    for text in h["contains"]:
        if text not in out:
            problems.append(f"stdout lacks {text!r}. Got: {out.strip()[:400]}")
    for text in h["stderr"]:
        if text not in err:
            problems.append(f"stderr lacks {text!r}. Got: {err.strip()[:300]}")
    return {"file": os.path.relpath(path, HERE), "covers": h["covers"], "command": cmd, "pass": not problems, "problems": problems}


def main():
    files = sorted(glob.glob(os.path.join(HERE, "cases", "*.prpl")))
    files += sorted(p for p in glob.glob(os.path.join(HERE, "pkgs", "**", "*.prpl"), recursive=True))
    results = [r for r in (run_case(f) for f in files) if r]
    failed = [r for r in results if not r["pass"]]
    for r in results:
        print(("PASS " if r["pass"] else "FAIL ") + r["file"])
        for p in r["problems"]:
            print("      " + p)
    covered = sorted({c for r in results if r["pass"] for c in r["covers"]})
    with open(os.path.join(HERE, "results.json"), "w") as f:
        json.dump({"results": results, "covered": covered}, f, indent=2)
    print(f"\n{len(results) - len(failed)} of {len(results)} conformance tests pass. {len(covered)} rule IDs covered.")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
