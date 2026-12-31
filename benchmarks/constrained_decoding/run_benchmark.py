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


def build_report(
    mode: str,
    smoke: bool,
    results: list[dict[str, object]],
    gbnf_rules: int,
) -> dict[str, object]:
    """Assemble structured JSON benchmark report."""
    passed = sum(1 for r in results if r["passed"])
    total = len(results)
    rate = (passed / total) if total else 0.0
    by_cat: dict[str, dict[str, int]] = {}
    for row in results:
        cat = str(row.get("category", "unknown"))
        bucket = by_cat.setdefault(cat, {"passed": 0, "total": 0})
        bucket["total"] += 1
        if row["passed"]:
            bucket["passed"] += 1
    return {
        "benchmark": "prpl_constrained_decoding",
        "mode": mode,
        "smoke": smoke,
        "gbnf_path": str(GBNF_PATH.relative_to(ROOT)),
        "gbnf_rules": gbnf_rules,
        "tasks_total": total,
        "tasks_passed": passed,
        "pass_rate": round(rate, 4),
        "pass_threshold": PASS_THRESHOLD,
        "passed_gate": bool(total and rate >= PASS_THRESHOLD),
        "categories": by_cat,
        "results": results,
    }


def render_markdown_report(report: dict[str, object]) -> str:
    """Render concise plain-English Markdown report for constrained decoding."""
    lines = [
        "# PRPL Constrained-Decoding Benchmark Report",
        "",
        f"- Mode: `{report['mode']}` (smoke: `{report['smoke']}`)",
        f"- Grammar: `{report['gbnf_path']}` (`{report['gbnf_rules']}` GBNF rules)",
        f"- Result: `{report['tasks_passed']}/{report['tasks_total']}` passed (`{float(report['pass_rate']) * 100:.1f}%`)",
        "",
        "| Category | Passed | Total |",
        "| :--- | ---: | ---: |",
    ]
    cats = report.get("categories", {})
    if isinstance(cats, dict):
        for cat, stats in sorted(cats.items()):
            lines.append(f"| `{cat}` | {stats['passed']} | {stats['total']} |")
    lines.append("")
    return "\n".join(lines)


def write_reports(report: dict[str, object], json_out: Path | None, md_out: Path | None) -> None:
    if json_out is not None:
        json_out.parent.mkdir(parents=True, exist_ok=True)
        json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if md_out is not None:
        md_out.parent.mkdir(parents=True, exist_ok=True)
        md_out.write_text(render_markdown_report(report), encoding="utf-8")


def references(
    prpl_bin: Path,
    tasks: list[dict[str, str]],
    smoke: bool,
    gbnf_rules: int,
    json_out: Path | None,
    md_out: Path | None,
) -> int:
    def run(task: dict[str, str]) -> dict[str, object]:
        ok, detail = eval_program(prpl_bin, task["reference"], task["expected_stdout"])
        return dict(id=task["id"], category=task["category"], passed=ok, detail=detail)

    with ThreadPoolExecutor(max_workers=min(4, len(os.sched_getaffinity(0)))) as pool:
        results = list(pool.map(run, tasks))
    for row in results:
        if not row["passed"]:
            print(f"FAIL {row['id']}: {row['detail']}", file=sys.stderr)
    report = build_report("oracle", smoke, results, gbnf_rules)
    write_reports(report, json_out, md_out)
    folder = os.environ.get("PRPL_RELEASE_EVIDENCE")
    if folder:
        (Path(folder) / "oracle.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    passed = int(report["tasks_passed"])
    print(f"Reference programs: {passed}/{len(results)} passed. No model was run.")
    if smoke and json_out is None:
        print(json.dumps(report, indent=2))
    return int(not results or passed != len(results))


def _resolve_prpl_bin() -> Path:
    prpl_bin = Path(os.environ.get("PRPL_BIN", ROOT / "target" / "debug" / "prpl"))
    if prpl_bin.exists():
        return prpl_bin
    release_bin = ROOT / "target" / "release" / "prpl"
    if release_bin.exists():
        return release_bin
    subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    return prpl_bin


def _run_llama_cpp(
    prpl_bin: Path, selected: list[dict[str, str]], args: argparse.Namespace, gbnf_rules: int
) -> int:
    if not args.model:
        print("--model is required for llama-cpp mode", file=sys.stderr)
        return 2
    results: list[dict[str, object]] = []
    for task in selected:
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
        ok, detail = eval_program(prpl_bin, gen.stdout, task["expected_stdout"])
        results.append(dict(id=task["id"], category=task["category"], passed=ok, detail=detail))
        if not ok:
            print(f"FAIL {task['id']}: {detail}", file=sys.stderr)

    report = build_report(args.mode, args.smoke, results, gbnf_rules)
    write_reports(report, args.json_out, args.md_out)
    passed = int(report["tasks_passed"])
    rate = float(report["pass_rate"])
    print(f"Benchmark ({args.mode}): {passed}/{len(selected)} passed ({rate * 100:.1f}%, threshold {PASS_THRESHOLD * 100:.0f}%).")
    return 0 if rate >= PASS_THRESHOLD else 1


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["oracle", "llama-cpp"], default="oracle")
    parser.add_argument("--smoke", action="store_true", help="Run fast 8-task smoke slice and emit JSON summary")
    parser.add_argument("--write-tasks", action="store_true")
    parser.add_argument("--llama-bin", default="llama-cli")
    parser.add_argument("--model", default="")
    parser.add_argument("--json-out", type=Path, default=None, help="Write structured JSON report to path")
    parser.add_argument("--md-out", type=Path, default=None, help="Write Markdown summary report to path")
    args = parser.parse_args()

    tasks = generate_50_tasks() if args.write_tasks else json.loads(TASKS_PATH.read_text(encoding="utf-8"))
    if args.write_tasks:
        TASKS_PATH.write_text(json.dumps(tasks, indent=2) + "\n", encoding="utf-8")
    if tasks != generate_50_tasks() or [t["id"] for t in tasks] != [f"T{i:02}" for i in range(1, 51)]:
        raise ValueError("Missing or altered constrained decoding task")
    if not GBNF_PATH.is_file() or not GBNF_PATH.read_text(encoding="utf-8").strip():
        raise ValueError(f"missing grammar: {GBNF_PATH}")
    gbnf_rules = sum(1 for line in GBNF_PATH.read_text(encoding="utf-8").splitlines() if "::=" in line)

    selected = [t for t in tasks if t["id"] in {"T01", "T02", "T16", "T17", "T31", "T32", "T41", "T42"}] if args.smoke else tasks
    prpl_bin = _resolve_prpl_bin()
    if args.mode == "oracle":
        return references(prpl_bin, selected, args.smoke, gbnf_rules, args.json_out, args.md_out)
    return _run_llama_cpp(prpl_bin, selected, args, gbnf_rules)


if __name__ == "__main__":
    raise SystemExit(main())
