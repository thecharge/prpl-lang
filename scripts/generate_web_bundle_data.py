#!/usr/bin/env python3
"""Bundle canonical PRPL examples, all 23 GoF design patterns, prpl-grep, prpl-jq,
cluster_pipeline, multi-file workspace, and E2E docs for the Browser IDE.

Sources exclusively from real packages in `examples/` and E2E-generated `docs/`.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from site_markdown import help_tables
from site_showcase import showcase_projects
from site_sources import public_file

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "web"


def read_opt(p: Path) -> str:
    if p.suffix == ".prpl":
        return p.read_text(encoding="utf-8")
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


def collect_root_files(base: Path) -> dict[str, str]:
    return {k: v for k, v in collect_dir_files(base).items() if "/" not in k}


def collect_gateway_files(base: Path) -> dict[str, str]:
    return {
        k: v
        for k, v in collect_dir_files(base).items()
        if k != "server.prpl" and not k.startswith("lookup/")
    }


def build_projects() -> list[dict]:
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

    csv_row_files = collect_dir_files(ex_dir / "typed_files/csv_rows")
    for required in ("main.prpl", "readings.csv"):
        if not csv_row_files.get(required):
            raise ValueError(f"Missing tracked typed CSV lesson input: {required}")

    starter = ROOT / "crates/prpl-config/templates/starter"
    greeting = "\n".join((starter / name).read_text() for name in
                         ["greeting.prpl", "main.prpl", "main_test.prpl"])
    projects = [
        {
            "id": "examples",
            "name": "Core Language & Custom Types (L1–L3)",
            "default_file": "00_hello.prpl",
            "default_level": 2,
            "file_levels": {"14_distributed_stage_checkpoint.prpl": 3},
            "files": {
                "00_hello.prpl": (ex_dir / "browser/examples/00_hello.prpl").read_text(),
                "01_adults.prpl": (ex_dir / "browser/examples/01_adults.prpl").read_text(),
                "orders_bounded.prpl": read_opt(ex_dir / "browser/examples/orders_bounded.prpl"),
                "adults_bounded.prpl": read_opt(ex_dir / "browser/examples/adults_bounded.prpl"),
                "data/people.csv": people_csv,
                "data/events.jsonl": read_opt(docs_dir / "data" / "events.jsonl"),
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
            "id": "greeting",
            "name": "Your first program",
            "default_file": "main.prpl",
            "default_level": 1,
            "files": {"main.prpl": greeting},
        },
        {
            "id": "web_multi_session",
            "default_args": "--demo",
            "name": "Web Multi-Session · Memory Isolation & Z3 Proofs",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": read_opt(ex_dir / "web_multi_session" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "web_multi_session" / "main.prpl"),
            },
        },
        {
            "id": "design_tokens_tui",
            "name": "Climate controller · Terminal and source previews",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": read_opt(ex_dir / "design_tokens_tui" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "design_tokens_tui" / "main.prpl"),
                "brand.tokens.json": read_opt(ex_dir / "design_tokens_tui" / "brand.tokens.json"),
                "brand.resolver.json": read_opt(ex_dir / "design_tokens_tui" / "brand.resolver.json"),
            },
        },
        {
            "id": "pulse",
            "name": "PRPL Pulse · Monitor & CPU/GPU Benchmark Lab (T1–T6)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": read_opt(ex_dir / "pulse" / "pkg.toml"),
                "main.prpl": read_opt(ex_dir / "pulse" / "main.prpl"),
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
            "run_targets": {"cli": {"entry": "cli/main.prpl", "args": "timeout logs/checkout.log"}},
            "name": "prpl-grep (ripgrep comparison)",
            "default_file": "demo/prpl_grep_demo.prpl",
            "default_level": 3,
            "files": {
                "demo/prpl_grep_demo.prpl": (ex_dir / "browser/prpl_grep/prpl_grep_demo.prpl").read_text(),
                "demo/pkg.toml": read_opt(ex_dir / "prpl_grep" / "pkg.toml"),
                "cli/main.prpl": read_opt(ex_dir / "prpl_grep" / "main.prpl"),
                "cli/pkg.toml": read_opt(ex_dir / "prpl_grep" / "pkg.toml"),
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
            "id": "prpl_task",
            "default_args": "--list",
            "run_targets": {".": {"entry": "main.prpl"}},
            "name": "prpl-task (list tasks in a Taskfile)",
            "default_file": "main.prpl",
            "default_level": 3,
            "files": {name: (ex_dir / "prpl_task" / name).read_text(encoding="utf-8")
                      for name in ("main.prpl", "types.prpl", "cli.prpl", "parser.prpl", "features.prpl", "runner.prpl", "cache.prpl", "messages.prpl", "ui.prpl", "report.prpl", "pkg.toml", "Taskfile.yml")},
        },
        {
            "id": "x_algorithm",
            "default_args": "1000 5 1798440416 0 1",
            "run_targets": {".": {"entry": "feed_test.prpl"}},
            "name": "X Algorithm Feed Ranker (22-head ranker)",
            "default_file": "feed_test.prpl",
            "default_level": 2,
            "files": {name: (ex_dir / "x_algorithm" / name).read_text(encoding="utf-8")
                      for name in ("feed_test.prpl", "main.prpl", "store.prpl", "feed.prpl", "score.prpl", "events.prpl", "pkg.toml")},
        },
        {
            "id": "hypergraph_flow",
            "name": "Hypergraph Flow (std/graph CSR & impact)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "hypergraph_flow"),
        },
        {
            "id": "fireflies_sync",
            "default_args": "16 10",
            "name": "Fireflies Sync (Kuramoto oscillators)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "fireflies_sync"),
        },
        {
            "id": "heartbeat_wave",
            "default_args": "10",
            "name": "Heartbeat Wave (coupled pulse grid)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "heartbeat_wave"),
        },
        {
            "id": "chaos_attractors",
            "default_args": "16 2",
            "run_targets": {".": {"entry": "main.prpl"}},
            "name": "Chaos Attractors (Galaxy & Halvorsen)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "chaos_attractors"),
        },
        {
            "id": "mandelbulb",
            "default_args": "8 8 1 1",
            "name": "Reaction-Diffusion Surface (Gray-Scott)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "mandelbulb"),
        },
        {
            "id": "missing_link_studio",
            "default_args": "4 4 2",
            "name": "Missing Link Studio (geometry & shapes)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "missing_link_studio"),
        },
        {
            "id": "prpl_jq",
            "default_args": ".service sample.ndjson",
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
            "id": "csv_rows",
            "name": "Read and validate a CSV row",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": csv_row_files,
        },
        {
            "id": "typed_files",
            "name": "Typed file round trips",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {"main.prpl": read_opt(ex_dir / "typed_files/main.prpl")},
        },
        {
            "id": "starter",
            "name": "First project · two files",
            "default_file": "main.prpl",
            "default_level": 1,
            "files": json.loads((ROOT / "scripts/pages_assets/lessons.json").read_text())["starter"]["files"],
        },
        {
            "id": "account_types",
            "name": "Account types · validation and tests",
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
            "default_args": "--demo",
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
                "levenshtein_demo.prpl": (ex_dir / "browser/levenshtein/levenshtein_demo.prpl").read_text(),
                "wagner_fischer/pkg.toml": read_opt(ex_dir / "levenshtein" / "pkg.toml"),
                "wagner_fischer/main.prpl": read_opt(ex_dir / "levenshtein" / "main.prpl"),
                "myers64_cap16/pkg.toml": read_opt(ex_dir / "levenshtein_myers" / "pkg.toml"),
                "myers64_cap16/main.prpl": read_opt(ex_dir / "levenshtein_myers" / "main.prpl"),
            },
        },
        {
            "id": "jq_streaming",
            "name": "Typed Streaming JSONL + 14 MB Arena & OTel",
            "default_file": "streaming_jq.prpl",
            "default_level": 2,
            "files": {
                "streaming_jq.prpl": (ex_dir / "browser/jq_streaming/streaming_jq.prpl").read_text(),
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
            "default_level": 1,
            "files": {
                "17_embedded_no_std.prpl": read_opt(ex_dir / "17_embedded_no_std.prpl"),
                **collect_root_files(ex_dir / "embedded_mcu"),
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
            "id": "gateway",
            "name": "Gateway · route and select upstreams",
            "default_file": "main.prpl",
            "default_level": 2,
            "default_args": "/items/12 /assets/logo /missing",
            "files": collect_gateway_files(ex_dir / "gateway"),
        },
        {
            "id": "redis_lite",
            "name": "Redis-Lite · in-memory commands",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                k: v
                for k, v in collect_dir_files(ex_dir / "redis_lite").items()
                if k != "server.prpl"
            },
        },
        {
            "id": "etl_1brc",
            "name": "Station temperatures · streaming ETL",
            "default_file": "main.prpl",
            "default_level": 3,
            "default_args": "small.txt log.csv",
            "files": {name: data for name, data in collect_dir_files(ex_dir / "etl_1brc").items()
                      if not name.startswith("analysis/")} | {"small.txt": read_opt(ex_dir / "etl_1brc/small.txt")},
        },
        {
            "id": "station_analysis",
            "name": "Station analysis · trend and residuals",
            "default_file": "main.prpl",
            "default_level": 3,
            "default_args": "stations.csv temperatures.csv",
            "files": collect_dir_files(ex_dir / "etl_1brc" / "analysis"),
        },
        {
            "id": "wasm_edge",
            "name": "Edge worker · JSON and quoted CSV",
            "default_file": "main.prpl",
            "default_level": 2,
            "default_args": "readings.json",
            "files": collect_dir_files(ex_dir / "wasm_edge") | {"readings.json": read_opt(ex_dir / "wasm_edge/readings.json")},
        },
        {
            "id": "vector_db",
            "run_targets": {
                "server": {"entry": "server/mini_qdrant_server.prpl", "args": "--demo"},
                "kernel": {"entry": "demo/main.prpl"},
            },
            "name": "Vector search · SQ8 and exact ranking",
            "default_file": "demo/main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "vector_db") | {"prpl.dict": read_opt(ex_dir / "vector_db/prpl.dict"), "config.json": read_opt(ex_dir / "vector_db/config.json")},
        },
        {
            "id": "payments_workspace",
            "name": "Payments · four local packages",
            "default_file": "app/main.prpl",
            "default_level": 2,
            "files": collect_dir_files(ex_dir / "21_payments_workspace"),
        },
        {
            "id": "shop",
            "name": "Checkout & Decimal Pricing · Test, Prove, Mutate",
            "default_file": "checkout_test.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": (ex_dir / "browser/shop/pkg.toml").read_text(),
                "checkout_test.prpl": read_opt(ex_dir / "browser/shop/checkout_test.prpl"),
                "shop_test.prpl": (ex_dir / "browser/shop/shop_test.prpl").read_text(),
            },
        },
        {
            "id": "wasm_jit",
            "name": "Browser WASM-JIT Demo",
            "default_file": "fib_jit.prpl",
            "default_level": 1,
            "default_engine": "wasm_jit",
            "files": {
                "fib_jit.prpl": (ex_dir / "browser/wasm_jit/fib_jit.prpl").read_text(),
            },
        },
    ]

    projects.extend(showcase_projects())
    return projects


def build_docs() -> dict:
    docs_dir = ROOT / "docs"
    internals_parts = []
    internals_dir = docs_dir / "internals"
    if internals_dir.is_dir():
        for p in sorted(internals_dir.glob("[0-9]*.md")):
            if public_file(p):
                internals_parts.append(help_tables(p.read_text(encoding="utf-8"), str(p)))
    internals_md = "\n\n---\n\n".join(internals_parts) or "# PRPL Compiler Internals\n"

    book_md = help_tables(read_opt(docs_dir / "language" / "book.md"), "docs/language/book.md")
    syntax_md = help_tables(read_opt(docs_dir / "PRPL-Syntax.md"), "docs/PRPL-Syntax.md")
    llms_txt = read_opt(docs_dir / "llms.txt")
    kb_json = read_opt(docs_dir / "kb.json") or "[]"

    return {"book": book_md, "syntax": syntax_md, "internals": internals_md, "llms": llms_txt, "kb_json": kb_json}


def bundle_file(destination: Path, contents: object, check: bool) -> None:
    rendered = json.dumps(contents, indent=2) + "\n"
    if check:
        if not destination.is_file() or destination.read_bytes() != rendered.encode("utf-8"):
            raise ValueError(f"Stale IDE bundle: {destination}")
    else:
        destination.write_text(rendered, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    projects = build_projects()
    for project in projects:
        if not project["files"].get(project["default_file"]):
            raise ValueError(f"Missing default file for {project['id']}")
    bundle_file(WEB / "projects.json", projects, args.check)
    bundle_file(WEB / "docs_data.json", build_docs(), args.check)
    print(f"{len(projects)} IDE projects and their documentation {'verified' if args.check else 'generated'}.")


if __name__ == "__main__":
    main()
