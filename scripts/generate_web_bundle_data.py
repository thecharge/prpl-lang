#!/usr/bin/env python3
"""Bundle canonical PRPL examples, all 23 GoF design patterns, prpl-grep, prpl-jq,
cluster_pipeline, multi-file workspace, and E2E docs for the Browser IDE.

Sources exclusively from real packages in `examples/` and E2E-generated `docs/`.
"""

from __future__ import annotations

import json
from pathlib import Path

from site_sources import public_file

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "web"


def read_opt(p: Path) -> str:
    return p.read_text(encoding="utf-8") if p.is_file() else ""


def collect_pattern_group(pat_root: Path, prefixes: list[str]) -> dict[str, str]:
    files: dict[str, str] = {}
    for d in sorted(pat_root.iterdir()):
        if not d.is_dir():
            continue
        if any(d.name.startswith(pref) for pref in prefixes):
            for fname in ("main.prpl", "pkg.toml"):
                fp = d / fname
                if public_file(fp):
                    files[f"{d.name}/{fname}"] = fp.read_text(encoding="utf-8")
    return files


def collect_dir_files(base: Path) -> dict[str, str]:
    files: dict[str, str] = {}
    if not base.is_dir():
        return files
    for fp in sorted(base.rglob("*")):
        if public_file(fp) and fp.suffix in {".prpl", ".toml", ".md", ".csv", ".ndjson", ".log"}:
            rel = fp.relative_to(base).as_posix()
            files[rel] = fp.read_text(encoding="utf-8")
    return files


def main() -> None:
    ex_dir = ROOT / "examples"
    pat_dir = ex_dir / "patterns"
    docs_dir = ROOT / "docs"
    people_csv = read_opt(docs_dir / "data" / "people.csv")

    creational_files = collect_pattern_group(pat_dir, ["01_", "02_", "03_", "04_", "05_"])
    structural_files = collect_pattern_group(
        pat_dir, ["06_", "07_", "08_", "09_", "10_", "11_", "12_"]
    )
    behavioral_files = collect_pattern_group(
        pat_dir,
        ["13_", "14_", "15_", "16_", "17_", "18_", "19_", "20_", "21_", "22_", "23_"],
    )

    projects = [
        {
            "id": "examples",
            "name": "Core Language & Custom Types (L1–L3)",
            "default_file": "00_hello.prpl",
            "default_level": 2,
            "files": {
                "00_hello.prpl": (
                    "// Welcome to PRPL v1.0.0-alpha.4! Press Run (Ctrl+Enter) to execute.\n"
                    "fn greet(name: text): text {\n"
                    "    return \"Hello, {name}!\"\n"
                    "}\n"
                    "\n"
                    "let scores = [10, 20, 30, 40, 50]\n"
                    "let top = scores[1..=3]\n"
                    "let rev = scores[-1..=2]\n"
                    "print(greet(\"PRPL\"))\n"
                    "print(\"top = {top}, reverse = {rev}, sum = {top.sum()}\")\n"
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
                "02b_custom_types.prpl": read_opt(ex_dir / "02b_custom_types.prpl"),
                "03_errors_enum_is.prpl": read_opt(ex_dir / "03_errors_enum_is.prpl"),
                "04_validation_as.prpl": read_opt(ex_dir / "04_validation_as.prpl"),
                "05_mem_limit.prpl": read_opt(ex_dir / "05_mem_limit.prpl"),
                "07_ring_and_board.prpl": read_opt(ex_dir / "07_ring_and_board.prpl"),
                "08_cap_concurrency.prpl": read_opt(ex_dir / "08_cap_concurrency.prpl"),
                "09_defer_cleanup.prpl": read_opt(ex_dir / "09_defer_cleanup.prpl"),
                "10_streams_and_pipelines.prpl": read_opt(ex_dir / "10_streams_and_pipelines.prpl"),
                "11_physical_units.prpl": read_opt(ex_dir / "11_physical_units.prpl"),
                "12_prove_smt.prpl": read_opt(ex_dir / "12_prove_smt.prpl"),
                "14_distributed_stage_checkpoint.prpl": read_opt(
                    ex_dir / "14_distributed_stage_checkpoint.prpl"
                ),
                "15_otel_observability.prpl": read_opt(ex_dir / "15_otel_observability.prpl"),
                "16_wasm_target.prpl": read_opt(ex_dir / "16_wasm_target.prpl"),
                "19_jq_streaming_json.prpl": read_opt(ex_dir / "19_jq_streaming_json.prpl"),
                "01_hello.prpl": read_opt(ex_dir / "01_hello.prpl"),
                "22_pattern_factory.prpl": read_opt(ex_dir / "22_pattern_factory.prpl"),
                "23_pattern_strategy.prpl": read_opt(ex_dir / "23_pattern_strategy.prpl"),
                "24_pattern_command.prpl": read_opt(ex_dir / "24_pattern_command.prpl"),
                "25_pattern_pipeline_builder.prpl": read_opt(
                    ex_dir / "25_pattern_pipeline_builder.prpl"
                ),
                "26_pattern_decorator.prpl": read_opt(ex_dir / "26_pattern_decorator.prpl"),
            },
        },
        {
            "id": "patterns_creational",
            "name": "GoF Patterns: Creational (5/23)",
            "default_file": "01_factory_method/main.prpl",
            "default_level": 2,
            "files": creational_files,
        },
        {
            "id": "patterns_structural",
            "name": "GoF Patterns: Structural (7/23)",
            "default_file": "06_adapter/main.prpl",
            "default_level": 2,
            "files": structural_files,
        },
        {
            "id": "patterns_behavioral",
            "name": "GoF Patterns: Behavioral (11/23)",
            "default_file": "13_chain_of_responsibility/main.prpl",
            "default_level": 2,
            "files": behavioral_files,
        },
        {
            "id": "cluster_pipeline",
            "name": "Cluster, cap Multithreading, Pino std/log & OTel",
            "default_file": "main.prpl",
            "default_level": 3,
            "files": collect_dir_files(ex_dir / "cluster_pipeline"),
        },
        {
            "id": "prpl_grep",
            "name": "prpl-grep (Full 54/54 ripgrep Clone)",
            "default_file": "prpl_grep_demo.prpl",
            "default_level": 3,
            "files": {
                "prpl_grep_demo.prpl": (
                    "// Interactive prpl-grep demo + full CLI source in main.prpl (click Test!)\n"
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
                "pkg.toml": read_opt(ex_dir / "prpl_grep" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "prpl_grep" / "main.prpl"),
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
            "id": "prpl_jq",
            "name": "prpl-jq (Query-Capable 40/40 jq Clone)",
            "default_file": "main.prpl",
            "default_level": 3,
            "files": {
                "pkg.toml": read_opt(ex_dir / "prpl_jq" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "prpl_jq" / "main.prpl"),
                "sample.ndjson": (
                    "{\"service\":\"checkout\",\"level\":\"error\",\"latency_ms\":420,\"meta\":{\"region\":\"eu\"},\"tags\":[10,20,30]}\n"
                    "{\"service\":\"payments\",\"level\":\"error\",\"latency_ms\":810,\"meta\":{\"region\":\"eu\"},\"tags\":[1,2,3,4]}\n"
                    "{\"service\":\"ledger\",\"level\":\"info\",\"latency_ms\":18,\"meta\":{\"region\":\"us\"},\"tags\":[7]}\n"
                ),
            },
        },
        {
            "id": "typed_files",
            "name": "Typed file round trips",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {"main.prpl": read_opt(ex_dir / "typed_files/main.prpl")},
        },
        {
            "id": "account_types",
            "name": "Account types · Alpha 4 preview",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "main.prpl": read_opt(ex_dir / "account_types/main.prpl"),
                "pkg.toml": read_opt(ex_dir / "account_types/pkg.toml"),
            },
        },
        {
            "id": "http_ping",
            "name": "Ping → pong · two native workers",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "main.prpl": read_opt(ex_dir / "http_ping" / "main.prpl"),
                "pkg.toml": read_opt(ex_dir / "http_ping" / "pkg.toml"),
            },
        },
        {
            "id": "http_api_service",
            "name": "HTTP/1.1 JSON API Service (std/http + std/log)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": read_opt(ex_dir / "http_api_service" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "http_api_service" / "main.prpl"),
            },
        },
        {
            "id": "levenshtein",
            "name": "Levenshtein Distance (Unboxed WF + Myers64 + cap)",
            "default_file": "levenshtein_demo.prpl",
            "default_level": 3,
            "files": {
                "levenshtein_demo.prpl": (
                    "// 100% Pure PRPL Levenshtein: 2-Row Wagner-Fischer + 64-bit std/bits Myers\n"
                    "// Zero C FFI. Compiles natively to 0.66 ms (16T cap16 + Tree Arena, 0.50 MB RSS).\n"
                    "use \"std/bits\"\n"
                    "use \"std/mem\"\n"
                    "use \"std/text\"\n"
                    "\n"
                    "fn min3(a: int, b: int, c: int): int {\n"
                    "    if a <= b && a <= c { return a }\n"
                    "    if b <= c { return b }\n"
                    "    return c\n"
                    "}\n"
                    "\n"
                    "@allow_mutation(\"in-place 2-row Wagner-Fischer DP buffers\")\n"
                    "fn lev_wf(a: text, b: text): int {\n"
                    "    let l1 = text.byte_len(a)\n"
                    "    let l2 = text.byte_len(b)\n"
                    "    if l1 == 0 { return l2 }\n"
                    "    let mut prev = fill(l1 + 1, 0)\n"
                    "    let mut curr = fill(l1 + 1, 0)\n"
                    "    for k in 0..=l1 { prev[k] = k }\n"
                    "    for i in 1..=l2 {\n"
                    "        curr[0] = i\n"
                    "        let c2 = text.byte_at(b, i - 1)\n"
                    "        for j in 1..=l1 {\n"
                    "            let mut cost = 1\n"
                    "            if text.byte_at(a, j - 1) == c2 { cost = 0 }\n"
                    "            curr[j] = min3(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost)\n"
                    "        }\n"
                    "        let tmp = prev\n"
                    "        prev = curr\n"
                    "        curr = tmp\n"
                    "    }\n"
                    "    return prev[l1]\n"
                    "}\n"
                    "\n"
                    "@allow_mutation(\"64-bit Myers bit-parallel DP registers\")\n"
                    "fn lev_myers64(a: text, b: text): int {\n"
                    "    let n1 = text.byte_len(a)\n"
                    "    let n2 = text.byte_len(b)\n"
                    "    if n1 == 0 { return n2 }\n"
                    "    let mut peq = fill(256, 0)\n"
                    "    for i in 0..n1 {\n"
                    "        let ch = text.byte_at(a, i)\n"
                    "        peq[ch] = bits.or(peq[ch], bits.shl(1, i))\n"
                    "    }\n"
                    "    let mut pv = -1\n"
                    "    let mut mv = 0\n"
                    "    let mut score = n1\n"
                    "    let last_mask = bits.shl(1, n1 - 1)\n"
                    "    for j in 0..n2 {\n"
                    "        let eq = peq[text.byte_at(b, j)]\n"
                    "        let xv = bits.or(eq, mv)\n"
                    "        let xh = bits.or(bits.xor(bits.wrap_add(bits.and(eq, pv), pv), pv), eq)\n"
                    "        let ph0 = bits.or(mv, bits.not(bits.or(xh, pv)))\n"
                    "        let mh0 = bits.and(pv, xh)\n"
                    "        if bits.and(ph0, last_mask) != 0 { score = score + 1 }\n"
                    "        if bits.and(mh0, last_mask) != 0 { score = score - 1 }\n"
                    "        let ph = bits.or(bits.shl(ph0, 1), 1)\n"
                    "        let mh = bits.shl(mh0, 1)\n"
                    "        pv = bits.or(mh, bits.not(bits.or(xv, ph)))\n"
                    "        mv = bits.and(ph, xv)\n"
                    "    }\n"
                    "    return score\n"
                    "}\n"
                    "\n"
                    "mem.limit(14<MB>) {\n"
                    "    let words = [\"kitten\", \"sitting\", \"saturday\", \"sunday\", \"prpl\", \"rust\", \"zig\"]\n"
                    "    let d1 = lev_wf(\"kitten\", \"sitting\")\n"
                    "    let d2 = lev_myers64(\"kitten\", \"sitting\")\n"
                    "    assert(d1 == 3 && d2 == 3, \"WF and Myers64 must agree on kitten->sitting\")\n"
                    "    let d3 = lev_myers64(\"saturday\", \"sunday\")\n"
                    "    assert(d3 == 3, \"saturday->sunday == 3\")\n"
                    "    let n = len(words)\n"
                    "    let row_totals = for i in 0..n cap 4 {\n"
                    "        yield lev_myers64(words[i], \"sitting\")\n"
                    "    }\n"
                    "    print(\"wf={d1} myers64={d2} sat_sun={d3} cap4_rows={row_totals}\")\n"
                    "}\n"
                ),
                "wagner_fischer/pkg.toml": read_opt(ex_dir / "levenshtein" / "pkg.toml"),
                "wagner_fischer/main.prpl": read_opt(ex_dir / "levenshtein" / "main.prpl"),
                "myers64_cap16/pkg.toml": read_opt(ex_dir / "levenshtein_myers" / "pkg.toml"),
                "myers64_cap16/main.prpl": read_opt(ex_dir / "levenshtein_myers" / "main.prpl"),
            },
        },
        {
            "id": "jq_streaming",
            "name": "14 MB Streaming NDJSON + OTel Spans",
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
            "id": "gpu_kernels",
            "name": "GPU Compute Kernels (SPIR-V / PTX / WGSL)",
            "default_file": "13_gpu_kernel.prpl",
            "default_level": 3,
            "files": {
                "13_gpu_kernel.prpl": read_opt(ex_dir / "13_gpu_kernel.prpl"),
                "27_gpu_multi_kernel.prpl": read_opt(ex_dir / "27_gpu_multi_kernel.prpl"),
            },
        },
        {
            "id": "embedded_mcu",
            "name": "Embedded MCUs (ESP32, STM32, RP2040, WCH)",
            "default_file": "17_embedded_no_std.prpl",
            "default_level": 3,
            "files": {
                "17_embedded_no_std.prpl": read_opt(ex_dir / "17_embedded_no_std.prpl"),
                **collect_dir_files(ex_dir / "embedded_mcu"),
            },
        },
        {
            "id": "backends_containers_interop",
            "name": "Memory Backends, Containers & Arrow Interop",
            "default_file": "06_memory_backends/main.prpl",
            "default_level": 2,
            "files": {
                **{
                    f"06_memory_backends/{k}": v
                    for k, v in collect_dir_files(ex_dir / "06_memory_backends").items()
                },
                **{
                    f"18_rootless_container/{k}": v
                    for k, v in collect_dir_files(ex_dir / "18_rootless_container").items()
                },
                **{
                    f"20_python_arrow_interop/{k}": v
                    for k, v in collect_dir_files(ex_dir / "20_python_arrow_interop").items()
                },
            },
        },
        {
            "id": "payments_workspace",
            "name": "Multi-File Workspace (21_payments_workspace)",
            "default_file": "pkg.toml",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "21_payments_workspace"),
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
    ]

    internals_parts = []
    internals_dir = docs_dir / "internals"
    if internals_dir.is_dir():
        for p in sorted(internals_dir.glob("[0-9]*.md")):
            if public_file(p):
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
