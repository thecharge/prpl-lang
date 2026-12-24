"""Replay the published payments workspace through the actual native compiler."""

import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from verify_compatibility import require, sha

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "examples/21_payments_workspace"
GUIDE = ROOT / "docs/guides/incremental-native-builds.md"
BUILD = ("build", "--frozen", "--offline")
OBJECT = re.compile(r"build\.c11\.object\.(compile|hit)\.([^.]+)\.([0-9a-f]{64})")


class Workspace:
    def __init__(self, compiler, work):
        self.compiler = compiler
        self.work = work
        self.project = shutil.copytree(FIXTURE, work / "payments")
        self.cache = work / "cache"
        self.trace = work / "trace.jsonl"
        self.exe = work / "payment"
        self.relock()

    def relock(self):
        subprocess.run([self.compiler, "lock", "--offline", "."], cwd=self.project, check=True)

    def build(self, *flags, member=False, cold=False, env=None):
        self.trace.unlink(missing_ok=True)
        self.exe.unlink(missing_ok=True)
        config = dict(os.environ, PRPL_CACHE_DIR=str(self.cache), PRPL_NO_CACHE=str(int(cold)))
        config.update(env or {})
        cwd = self.project / "app" if member else self.project
        entry = "main.prpl" if member else "app/main.prpl"
        command = [*BUILD, *flags, "--otel", "file", "--otel-out", self.trace, entry, "-o", self.exe]
        start = time.perf_counter_ns()
        subprocess.run([self.compiler, *command], cwd=cwd, env=config, check=True)
        self.build_ns = time.perf_counter_ns() - start
        objects = {}
        for line in self.trace.read_text().splitlines():
            match = OBJECT.fullmatch(json.loads(line)["name"])
            if match:
                action, name, key = match.groups()
                require(name not in objects, f"duplicate object {name}")
                objects[name] = (action, key)
        require(objects, "missing native object events")
        return objects

    def execute(self):
        result = subprocess.run([self.exe], cwd=self.project, capture_output=True, timeout=30)
        return sha(self.exe), result.returncode, result.stdout, result.stderr

    def replace(self, module, old, new):
        path = self.project / module / "lib.prpl"
        source = path.read_text()
        require(source.count(old) == 1, f"expected one {old!r} in {path}")
        path.write_text(source.replace(old, new))
        self.relock()


def compiled(objects):
    return {name for name, (action, _) in objects.items() if action == "compile"}


def keys(objects):
    return {name: key for name, (_, key) in objects.items()}


def cache_state(cache):
    return {path.relative_to(cache): (sha(path), path.stat().st_mtime_ns)
            for path in cache.rglob("*") if path.is_file()}


def verify_bypass(case, expected, objects):
    before = cache_state(case.cache)
    require(before, "expected a populated native cache")
    cold = case.build(cold=True)
    require(compiled(cold) == set(objects), "disabled cache reused a native object")
    require(cache_state(case.cache) == before, "disabled cache changed an entry")
    require(case.execute() == expected, "repaired and fresh executables differ")


def workspace_edits(case):
    first = case.build()
    require(len(first) == 6 and compiled(first) == set(first), f"incomplete cold build: {first}")
    expected = case.execute()
    warm = case.build(member=True)
    require(not compiled(warm) and keys(warm) == keys(first), "unchanged member build missed an object")
    require(case.execute() == expected and expected[1] == 0 and b"score=65" in expected[2], "root/member differ")
    case.replace("risk", "let mut score = 5", "let mut score = 6")
    edited = case.build()
    risk, = [name for name in first if name.endswith("__risk_score")]
    ledger, = [name for name in first if name.endswith("__net_settlement")]
    require(compiled(edited) == {risk}, f"unexpected edit invalidation: {edited}")
    require({name for name in first if keys(first)[name] != keys(edited)[name]} == {risk}, "wrong changed keys")
    result = case.execute()
    require(result[1:] == (0, expected[2].replace(b"score=65", b"score=66"), b""), "stale edited output")
    damaged = case.cache / "cas" / (keys(edited)[ledger] + ".o")
    require(damaged.is_file(), "missing sibling object")
    damaged.write_bytes(b"incomplete native object")
    repaired = case.build()
    require(compiled(repaired) == {ledger} and keys(repaired) == keys(edited), "unexpected repair set")
    require(case.execute() == result, "recovery changed output")
    verify_bypass(case, result, repaired)
    return risk, ledger


def settings(case):
    entry = case.project / "app/main.prpl"
    entry.write_text(entry.read_text() + "\nfn unused_score(n: int): int { return n * 3 }\n")
    case.relock()
    original = keys(case.build())
    unoptimized = keys(case.build("--no-optimize"))
    optimized = keys(case.build("--optimize"))
    require(optimized["entry"] == original["entry"] and optimized["entry"] != unoptimized["entry"],
            "inlined calls reused stale entry code")
    unshaken = keys(case.build("--no-tree-shake"))
    shaken = keys(case.build("--tree-shake"))
    require("unused_score" in unshaken and "unused_score" not in original and "unused_score" not in shaken,
            "unused object survived default or explicit shaking")
    require(unshaken["entry"] != shaken["entry"], "entry retained the removed function")
    cross = keys(case.build("--target", "linux-aarch64"))
    require(set(original) == set(cross) and set(original.values()).isdisjoint(cross.values()),
            "foreign objects overlap host objects")
    require(case.exe.read_bytes()[18:20] == b"\xb7\x00", "expected an AArch64 executable")
    gcc_path = os.defpath
    require(shutil.which("gcc", path=gcc_path) and not shutil.which("zig", path=gcc_path),
            "expected the system GCC toolchain for the driver change")
    alternate = keys(case.build(env={"PATH": gcc_path}))
    require(set(original) == set(alternate) and set(original.values()).isdisjoint(alternate.values()),
            "compiler identity reused incompatible objects")
    require(case.execute()[1] == 0, "system compiler produced a broken executable")


def parity(case):
    for fault in (False, True):
        if fault:
            case.replace("money", "5000, 10000", "5000, amount - amount")
        for flags in ((), ("--optimize",), ("--tree-shake",), ("--optimize", "--tree-shake")):
            case.build(*flags, cold=True)
            expected = case.execute()
            if fault:
                require(expected[1] == 2 and b"F004" in expected[3], f"missing runtime fault: {expected[1:]}")
            else:
                require(expected[1] == 0 and b"score=66" in expected[2], "incorrect settlement")
            case.build(*flags)
            require(case.execute() == expected, f"incremental mismatch: {flags}, fault={fault}")
            repeated = case.build(*flags, member=True)
            require(not compiled(repeated) and case.execute() == expected, f"warm mismatch: {flags}")


def guide(risk, ledger):
    command = "prpl " + " ".join(BUILD)
    return f"""# Rebuild a native workspace

Open the payments workspace in `examples/21_payments_workspace`.
Create the lockfile and compile the application.

```sh
prpl lock --offline .
{command} app/main.prpl -o payment
./payment
```

You can also build from the application directory.

```sh
cd app
{command} main.prpl -o ../payment
cd ..
```

Both commands use the workspace lockfile.
The second build reuses all six objects.

Change the starting score from 5 to 6 in `risk/lib.prpl`.
Refresh the lockfile after editing the dependency.

```sh
prpl lock --offline .
{command} --otel file --otel-out build.jsonl app/main.prpl -o payment
./payment
```

The settlement now reports `score=66`.
Read `app/build.jsonl` to see which functions changed.

| Function | Build result |
| --- | --- |
| `{risk}` | Compiled |
| `{ledger}` | Reused |
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--write-guide", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="prpl-native-workspace-") as directory:
        case = Workspace(args.compiler.resolve(strict=True), Path(directory))
        rendered = guide(*workspace_edits(case))
        settings(case)
        parity(case)
    if args.write_guide:
        GUIDE.write_text(rendered)
    require(GUIDE.read_text() == rendered, "incremental workspace guide is stale")
    print("Verified cold, warm, edited, corrupted, and optimized native workspace builds.")


if __name__ == "__main__":
    main()
