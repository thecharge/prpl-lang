#!/usr/bin/env python3
"""50-task PRPL constrained-decoding benchmark harness (`Task 9.8`, `B-PER-2`).

Pinned target models:
  - Qwen2.5-1.5B-Instruct (llama.cpp + llguidance + prpl.gbnf)
  - Llama-3.2-1B-Instruct (llama.cpp + llguidance + prpl.gbnf)

Usage:
  python3 benchmarks/constrained_decoding/run_benchmark.py --mode oracle
  python3 benchmarks/constrained_decoding/run_benchmark.py --mode llama-cpp --llama-bin llama-cli --model /path/to/model.gguf
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
GBNF_PATH = ROOT / "tests" / "grammar" / "prpl.gbnf"
TASKS_PATH = Path(__file__).resolve().parent / "tasks_50.json"
PASS_THRESHOLD = 0.80


def generate_50_tasks() -> list[dict[str, str]]:
    """Build deterministic 50-task benchmark suite covering core PRPL idioms."""
    tasks: list[dict[str, str]] = []
    # 1..15: arithmetic & function tasks
    for i in range(1, 16):
        tasks.append(
            {
                "id": f"T{i:02d}",
                "category": "functions",
                "prompt": f"Write a PRPL program with fn f(x: int): int returning x * {i} + 1 and print f(4).",
                "reference": f"fn f(x: int): int {{\n    return x * {i} + 1\n}}\nprint(f(4))\n",
                "expected_stdout": f"{4 * i + 1}\n",
            }
        )
    # 16..30: counted loops
    for idx, n in enumerate(range(3, 18), start=16):
        total = sum(range(1, n + 1))
        tasks.append(
            {
                "id": f"T{idx:02d}",
                "category": "loops",
                "prompt": f"Sum integers from 1 to {n} inclusive in PRPL and print the total.",
                "reference": (
                    f"let mut total = 0\nfor i in 1..{n + 1} {{\n    total += i\n}}\nprint(total)\n"
                ),
                "expected_stdout": f"{total}\n",
            }
        )
    # 31..40: conditionals & bounds guards
    for idx, x in enumerate(range(-4, 6), start=31):
        clamped = max(0, x)
        tasks.append(
            {
                "id": f"T{idx:02d}",
                "category": "guards",
                "prompt": f"Clamp {x} to at least 0 using a PRPL function and print the result.",
                "reference": (
                    "fn clamp0(v: int): int {\n    if v < 0 {\n        return 0\n    }\n    return v\n}\n"
                    f"print(clamp0({x}))\n"
                ),
                "expected_stdout": f"{clamped}\n",
            }
        )
    # 41..50: string interpolation & assertions
    for idx, k in enumerate(range(1, 11), start=41):
        val = k * k
        tasks.append(
            {
                "id": f"T{idx:02d}",
                "category": "strings_asserts",
                "prompt": f"Compute {k} squared, assert it equals {val}, and print 'sq={val}'.",
                "reference": (
                    f'let v = {k} * {k}\nassert(v == {val}, `square`)\nprint(`sq={{v}}`)\n'
                ),
                "expected_stdout": f"sq={val}\n",
            }
        )
    return tasks


def eval_program(prpl_bin: Path, source: str, expected: str) -> tuple[bool, str]:
    with tempfile.TemporaryDirectory(prefix="prpl_bench_") as tmp:
        p = Path(tmp) / "task.prpl"
        p.write_text(source, encoding="utf-8")
        chk = subprocess.run([str(prpl_bin), "check", str(p)], capture_output=True, text=True, check=False)
        if chk.returncode != 0:
            return False, f"check failed: {chk.stderr or chk.stdout}"
        run = subprocess.run([str(prpl_bin), "run", "--vm", str(p)], capture_output=True, text=True, check=False)
        if run.returncode != 0:
            return False, f"run failed: {run.stderr or run.stdout}"
        if run.stdout != expected:
            return False, f"stdout mismatch: got {run.stdout!r}, want {expected!r}"
        return True, "ok"


def references(prpl_bin, tasks):
    def run(task):
        ok, detail = eval_program(prpl_bin, task["reference"], task["expected_stdout"])
        return dict(id=task["id"], passed=ok, detail=detail)

    with ThreadPoolExecutor(max_workers=min(4, len(os.sched_getaffinity(0)))) as pool:
        results = list(pool.map(run, tasks))
    for row in results:
        if not row["passed"]:
            print(f"FAIL {row['id']}: {row['detail']}", file=sys.stderr)
    folder = os.environ.get("PRPL_RELEASE_EVIDENCE")
    if folder:
        (Path(folder) / "oracle.json").write_text(json.dumps(results, indent=2) + "\n")
    passed = sum(row["passed"] for row in results)
    print(f"Reference programs: {passed}/{len(results)} passed. No model was run.")
    return int(not results or passed != len(results))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["oracle", "llama-cpp"], default="oracle")
    parser.add_argument("--write-tasks", action="store_true")
    parser.add_argument("--llama-bin", default="llama-cli")
    parser.add_argument("--model", default="")
    args = parser.parse_args()

    if args.write_tasks:
        tasks = generate_50_tasks()
        TASKS_PATH.write_text(json.dumps(tasks, indent=2) + "\n", encoding="utf-8")
    else:
        tasks = json.loads(TASKS_PATH.read_text(encoding="utf-8"))

    if tasks != generate_50_tasks() or [t["id"] for t in tasks] != [f"T{i:02}" for i in range(1, 51)]:
        raise ValueError("Missing or altered constrained decoding task")
    if not GBNF_PATH.is_file() or not GBNF_PATH.read_text().strip():
        raise ValueError(f"missing grammar: {GBNF_PATH}")

    prpl_bin = Path(os.environ.get("PRPL_BIN", ROOT / "target" / "debug" / "prpl"))
    if not prpl_bin.exists():
        subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)

    if args.mode == "oracle":
        return references(prpl_bin, tasks)
    passed = 0
    for task in tasks:
        if not args.model:
            print("--model is required for llama-cpp mode", file=sys.stderr)
            return 2
        gen = subprocess.run(
            [
                args.llama_bin,
                "-m",
                args.model,
                "--grammar-file",
                str(GBNF_PATH),
                "-p",
                task["prompt"],
                "-n",
                "160",
                "--temp",
                "0.0",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        code = gen.stdout
        ok, detail = eval_program(prpl_bin, code, task["expected_stdout"])
        if ok:
            passed += 1
        else:
            print(f"FAIL {task['id']}: {detail}", file=sys.stderr)

    rate = passed / len(tasks)
    print(f"Benchmark ({args.mode}): {passed}/{len(tasks)} passed ({rate * 100:.1f}%, threshold {PASS_THRESHOLD * 100:.0f}%).")
    return 0 if rate >= PASS_THRESHOLD else 1


if __name__ == "__main__":
    raise SystemExit(main())
