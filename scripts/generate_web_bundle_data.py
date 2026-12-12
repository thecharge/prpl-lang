#!/usr/bin/env python3
"""Bundle canonical PRPL examples, multi-file projects, and E2E documentation for the Browser IDE.

Sources exclusively from canonical `examples/` and `docs/` (zero `prototype/` dependencies).
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "web"


def read_opt(p: Path) -> str:
    return p.read_text(encoding="utf-8") if p.is_file() else ""


def main() -> None:
    ex_dir = ROOT / "examples"
    docs_dir = ROOT / "docs"
    people_csv = read_opt(docs_dir / "data" / "people.csv")

    projects = [
        {
            "id": "examples",
            "name": "PRPL Examples (L1–L3)",
            "default_file": "00_hello.prpl",
            "default_level": 2,
            "files": {
                "00_hello.prpl": (
                    "// Welcome to PRPL v1.0.0-alpha.1! Press Run (Ctrl+Enter) to execute.\n"
                    "fn greet(name: text): text {\n"
                    "    return \"Hello, {name}!\"\n"
                    "}\n"
                    "\n"
                    "let scores = [10, 20, 30, 40]\n"
                    "let top = scores[1..=3]\n"
                    "print(greet(\"PRPL\"))\n"
                    "print(\"top scores = {top}, sum = {top.sum()}\")\n"
                ),
                "01_adults.prpl": (
                    "// One-pass CSV validation with typed schema limits & defaults\n"
                    "type Person = {\n"
                    "    name: text(1, 50)\n"
                    "    age: int(0, 150)\n"
                    "    city: text = \"unknown\"\n"
                    "}\n"
                    "\n"
                    "let people = read(\"data/people.csv\") as Person[] or exit \"Cannot read data/people.csv\"\n"
                    "let mut adults = 0\n"
                    "for p in people {\n"
                    "    if p.age >= 18 {\n"
                    "        adults += 1\n"
                    "        print(\"{p.name} ({p.city}) is {p.age}\")\n"
                    "    }\n"
                    "}\n"
                    "print(\"{adults} adults out of {people.len} people\")\n"
                ),
                "data/people.csv": people_csv,
                "02_types_strings_slices.prpl": read_opt(ex_dir / "02_types_strings_slices.prpl"),
                "03_errors_enum_is.prpl": read_opt(ex_dir / "03_errors_enum_is.prpl"),
                "05_mem_limit.prpl": read_opt(ex_dir / "05_mem_limit.prpl"),
                "07_ring_and_board.prpl": read_opt(ex_dir / "07_ring_and_board.prpl"),
                "08_cap_concurrency.prpl": read_opt(ex_dir / "08_cap_concurrency.prpl"),
                "09_defer_cleanup.prpl": read_opt(ex_dir / "09_defer_cleanup.prpl"),
                "10_streams_and_pipelines.prpl": read_opt(ex_dir / "10_streams_and_pipelines.prpl"),
                "11_physical_units.prpl": read_opt(ex_dir / "11_physical_units.prpl"),
                "12_prove_smt.prpl": read_opt(ex_dir / "12_prove_smt.prpl"),
            },
        },
        {
            "id": "jq_streaming",
            "name": "1 GB Streaming jq + OTel Spans",
            "default_file": "streaming_jq.prpl",
            "default_level": 2,
            "files": {
                "streaming_jq.prpl": (
                    "// Bounded-memory streaming NDJSON filter with @span OpenTelemetry instrumentation\n"
                    "use \"std/mem\"\n"
                    "use \"std/json\"\n"
                    "\n"
                    "@span(\"scan_ndjson_batch\")\n"
                    "fn scan_events(lines: text[]): int {\n"
                    "    let mut matched = 0\n"
                    "    for line in lines {\n"
                    "        if line.contains(\"error\") && line.contains(\"billing\") {\n"
                    "            matched += 1\n"
                    "        }\n"
                    "    }\n"
                    "    return matched\n"
                    "}\n"
                    "\n"
                    "@span(\"bounded_14mb_pipeline\")\n"
                    "fn run_pipeline(): int {\n"
                    "    let sample = [\n"
                    "        `{\"svc\":\"billing\",\"level\":\"error\",\"ms\":420}`,\n"
                    "        `{\"svc\":\"auth\",\"level\":\"info\",\"ms\":12}`,\n"
                    "        `{\"svc\":\"billing\",\"level\":\"error\",\"ms\":815}`,\n"
                    "        `{\"svc\":\"search\",\"level\":\"warn\",\"ms\":95}`,\n"
                    "        `{\"svc\":\"billing\",\"level\":\"error\",\"ms\":610}`,\n"
                    "    ]\n"
                    "    return mem.limit(14<MB>) {\n"
                    "        return scan_events(sample)\n"
                    "    } or -1\n"
                    "}\n"
                    "\n"
                    "let hits = run_pipeline()\n"
                    "assert(hits == 3, \"three billing errors matched inside 14<MB> ceiling\")\n"
                    "print(\"jq_streaming_hits={hits} peak_budget=14MB\")\n"
                ),
            },
        },
        {
            "id": "prpl_grep",
            "name": "prpl-grep (ripgrep Clone + Regex NFA)",
            "default_file": "prpl_grep_demo.prpl",
            "default_level": 2,
            "files": {
                "prpl_grep_demo.prpl": (
                    "// Interactive prpl-grep demo: linear-time Thompson NFA + std/fs + mem.limit(14<MB>)\n"
                    "use \"std/fs\"\n"
                    "use \"std/mem\"\n"
                    "use \"std/meta\"\n"
                    "use \"std/regex\"\n"
                    "\n"
                    "@span(\"grep_virtual_tree\")\n"
                    "fn search_logs(pattern: text): int {\n"
                    "    let files = fs.walk(\"logs\", \"*.log\", false, false)\n"
                    "    let mut total = 0\n"
                    "    for f in files {\n"
                    "        let res = regex.search_file(pattern, f, {\n"
                    "            fixed: false,\n"
                    "            ignore_case: false,\n"
                    "            invert: false,\n"
                    "            line_numbers: true,\n"
                    "            count_only: false,\n"
                    "            files_only: false,\n"
                    "            max_count: 0,\n"
                    "            print_direct: true,\n"
                    "            prefix: f,\n"
                    "        })\n"
                    "        total += res.matches\n"
                    "    }\n"
                    "    return total\n"
                    "}\n"
                    "\n"
                    "print(\"prpl-grep {meta.version()} ({meta.about()})\")\n"
                    "let hits = mem.limit(14<MB>) {\n"
                    "    return search_logs(\"(ERROR|WARN).*timeout=[0-9]+\")\n"
                    "} or 0\n"
                    "assert(hits == 3, \"three timeout alerts matched\")\n"
                    "let redos_safe = regex.is_match(\"(a+)+b\", \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaac\")\n"
                    "assert(!redos_safe, \"Thompson NFA rejects ReDoS input in linear time\")\n"
                    "print(\"matched_lines={hits} redos_blocked=true\")\n"
                ),
                "logs/payments.log": (
                    "2026-12-12T10:00:00Z INFO service=payments status=200\n"
                    "2026-12-12T10:00:01Z ERROR service=payments timeout=950ms code=GATEWAY_TIMEOUT\n"
                    "2026-12-12T10:00:02Z WARN service=payments retry=2 timeout=420ms\n"
                ),
                "logs/checkout.log": (
                    "2026-12-12T10:01:00Z INFO service=checkout order=ok\n"
                    "2026-12-12T10:01:05Z ERROR service=checkout timeout=1200ms code=DB_LOCK\n"
                ),
            },
        },
        {
            "id": "wasm_jit",
            "name": "Browser WASM-JIT Demo",
            "default_file": "fib_jit.prpl",
            "default_level": 1,
            "default_engine": "wasm_jit",
            "files": {
                "fib_jit.prpl": (
                    "// Compiles via Rust prpl-pir -> prpl-backend-wasm-lite -> live WebAssembly.compile!\n"
                    "fn fib(n: int): int {\n"
                    "    if n <= 1 {\n"
                    "        return n\n"
                    "    }\n"
                    "    return fib(n - 1) + fib(n - 2)\n"
                    "}\n"
                    "\n"
                    "fn sum_squares(limit: int): int {\n"
                    "    let mut acc = 0\n"
                    "    let mut i = 1\n"
                    "    for i <= limit {\n"
                    "        acc += i * i\n"
                    "        i += 1\n"
                    "    }\n"
                    "    return acc\n"
                    "}\n"
                    "\n"
                    "print(\"fib(20) = \", fib(20))\n"
                    "print(\"sum_squares(100) = \", sum_squares(100))\n"
                ),
            },
        },
        {
            "id": "shop",
            "name": "Testing, Coverage & Mutation Suite",
            "default_file": "shop_test.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": (
                    "[package]\n"
                    "name = \"shop_demo\"\n"
                    "version = \"1.0.0\"\n"
                    "level = 2\n"
                    "license = \"MIT\"\n"
                ),
                "shop_test.prpl": (
                    "// Run with Test, Coverage, or Mutate!\n"
                    "fn double(n: int): int {\n"
                    "    return n * 2\n"
                    "}\n"
                    "\n"
                    "fn grade(score: int): text {\n"
                    "    if score >= 50 {\n"
                    "        return \"pass\"\n"
                    "    }\n"
                    "    return \"fail\"\n"
                    "}\n"
                    "\n"
                    "test \"double is always even\" {\n"
                    "    let n: int(-1_000, 1_000) = any()\n"
                    "    assert(double(n) % 2 == 0, \"result stays even\")\n"
                    "}\n"
                    "\n"
                    "test \"grade {c.score} is {c.want}\" for c in [\n"
                    "    { score: 50, want: \"pass\" },\n"
                    "    { score: 49, want: \"fail\" },\n"
                    "    { score: 95, want: \"pass\" },\n"
                    "] {\n"
                    "    assert(grade(c.score) == c.want)\n"
                    "}\n"
                ),
            },
        },
    ]

    # Combine canonical Language Book, Syntax, Internals, llms.txt, and kb.json (zero prototype/ refs)
    internals_parts = []
    internals_dir = docs_dir / "internals"
    if internals_dir.is_dir():
        for p in sorted(internals_dir.glob("[0-9]*.md")):
            internals_parts.append(p.read_text(encoding="utf-8"))
    internals_md = "\n\n---\n\n".join(internals_parts) or "# PRPL Compiler Internals\n"

    book_md = read_opt(docs_dir / "language" / "book.md")
    syntax_md = read_opt(docs_dir / "PRPL-Syntax.md")
    llms_txt = read_opt(docs_dir / "llms.txt")
    kb_json = read_opt(docs_dir / "kb.json") or "[]"

    WEB.mkdir(parents=True, exist_ok=True)
    (WEB / "projects.json").write_text(
        json.dumps(projects, indent=2) + "\n", encoding="utf-8"
    )
    (WEB / "docs_data.json").write_text(
        json.dumps(
            {
                "book": book_md,
                "syntax": syntax_md,
                "internals": internals_md,
                "llms": llms_txt,
                "kb_json": kb_json,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(f"Generated {WEB / 'projects.json'} ({len(projects)} projects) and {WEB / 'docs_data.json'}")


if __name__ == "__main__":
    main()
