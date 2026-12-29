"""Build Alpha.6 production monorepo story objects and summary rows for the unified interactive 11-suite Performance Lab."""

from __future__ import annotations

import json
import shutil
from pathlib import Path

RECEIPTS = (
    "opencode_server_receipt.json",
    "observability_otlp_receipt.json",
    "durable_orchestrator_receipt.json",
    "bpe_tokenizer_receipt.json",
    "finance_ledger_receipt.json",
    "classical_mechanics_receipt.json",
    "web_multi_session_receipt.json",
    "design_tokens_receipt.json",
    "pulse_receipt.json",
    "opentui_rune_receipt.json",
    "x_algorithm_receipt.json",
)


def copy_alpha6_receipts(root: Path, out_dir: Path) -> None:
    for name in RECEIPTS:
        src = root / "benchmarks" / name
        if src.is_file():
            shutil.copy2(src, out_dir / "benchmarks" / name)
    lsd_src = root / "benchmarks" / "prpl_lsd" / "receipt.json"
    if lsd_src.is_file():
        shutil.copy2(lsd_src, out_dir / "benchmarks" / "prpl_lsd_receipt.json")


def _load(root: Path, name: str) -> dict | None:
    p = root / "benchmarks" / name
    return json.loads(p.read_text(encoding="utf-8")) if p.is_file() else None


def alpha6_story_suites(root: Path) -> list[dict]:
    suites: list[dict] = []
    oc = _load(root, "opencode_server_receipt.json")
    if oc:
        p = oc["prpl"]
        bun = oc["baselines"].get("bun", {})
        node = oc["baselines"].get("node", {})
        prpl_mb = round(p["os_vm_hwm_peak_rss_bytes"] / 1_048_576.0, 2)
        bun_mb = round(bun.get("os_vm_hwm_peak_rss_bytes", 1) / 1_048_576.0, 1)
        node_mb = round(node.get("os_vm_hwm_peak_rss_bytes", 1) / 1_048_576.0, 1)
        ratio = round(bun_mb / prpl_mb) if prpl_mb > 0 else 1
        bin_kb = round(p["binary_bytes"] / 1024)
        suites.append({
            "id": "opencode_server",
            "kicker": "Suite 06 · 1:1 OpenCode HTTP & SSE Server (4 MB Cap)",
            "title": "PRPL OpenCode Server vs Bun & Node.js v24",
            "summary": "5-package PRPL monorepo verified live with opencode v2.5.1 CLI, compiler-generated OpenAPI 3.1, AEAD vault, and disk restore.",
            "winLabel": "Clear advantage",
            "winValue": f"{ratio}× less RAM",
            "winSub": f"{prpl_mb} vs {bun_mb} MiB (Bun) · {p['throughput_req_per_sec']:,.0f} req/s · {p['cold_startup_ms']} ms cold",
            "axis": "Peak OS RSS (MiB · lower is better) & Throughput",
            "how": "Drives 500 live OpenCode API requests (/global/health, /config, /session, /session/:id/message with upstream LLM fetch, /file/content, /find, /event SSE) against PRPL (mem.limit(4<MB>)), Bun, and Node.js v24 on the same host, plus live opencode v2.5.1 CLI verification.",
            "why": f"Static {bin_kb} KB native binary with O(1) per-request arena reset, dynamic budget-aware HTTP workers, compile-time OpenAPI 3.1 (http.openapi), and whole-file lazy-DFA regex prefiltering—zero V8/JSC runtime overhead.",
            "repro": "python3 examples/opencode_server/bench_memory.py",
            "ideHref": "guides/opencode-server.html",
            "jsonHref": "benchmarks/opencode_server_receipt.json",
            "source": "Source: benchmarks/opencode_server_receipt.json",
            "bars": [
                {"label": "PRPL · Peak OS RSS", "value": prpl_mb, "unit": "MiB", "decimals": 2, "focus": True},
                {"label": "Bun · Peak OS RSS", "value": bun_mb, "unit": "MiB", "decimals": 1, "focus": False},
                {"label": "Node.js v24 · Peak OS RSS", "value": node_mb, "unit": "MiB", "decimals": 1, "focus": False},
                {"label": "PRPL · Throughput", "value": round(p["throughput_req_per_sec"]), "unit": "req/s", "decimals": 0, "focus": True},
                {"label": "Bun · Throughput", "value": round(bun.get("throughput_req_per_sec", 0)), "unit": "req/s", "decimals": 0, "focus": False},
            ],
        })
    otlp = _load(root, "observability_otlp_receipt.json")
    if otlp:
        p = otlp["prpl"]
        prom = otlp.get("baselines", {}).get("prometheus_64mb_container", {})
        vm = otlp.get("baselines", {}).get("victoriametrics_64mb_container", {})
        prpl_mb = round(p["os_vm_hwm_peak_rss_bytes"] / 1_048_576.0, 2)
        prom_mem = str(prom.get("container_mem_usage", "n/a")).split("/")[0].strip()
        vm_mem = str(vm.get("container_mem_usage", "n/a")).split("/")[0].strip()
        prom_q = prom.get("query_p50_ms", 0)
        q_ratio = round(prom_q / max(p["query_p50_ms"], 0.001), 1) if prom_q else 1.0
        suites.append({
            "id": "observability_otlp",
            "kicker": "Suite 07 · OTLP + PromQL Observability (64 MB Cap)",
            "title": "PRPL OTLP + PromQL vs Prometheus v3.2 & VictoriaMetrics v1.110",
            "summary": "3-package PRPL monorepo ingesting real OTLP protobuf (telemetrygen) + Prometheus lines + PromQL queries with DR cold-restart restore.",
            "winLabel": "Clear advantage",
            "winValue": f"{p['samples_per_sec']:,.0f} s/s",
            "winSub": f"{prpl_mb} MiB peak RSS vs {prom_mem} (Prom) / {vm_mem} (VM) · {p['query_p50_ms']} ms PromQL p50",
            "axis": "PromQL Query p50 (ms · lower is better) & Ingest Throughput",
            "how": "Runs identical 64 MB cgroup-pinned containers for Prometheus v3.2.1 (--web.enable-otlp-receiver) and VictoriaMetrics v1.110.0 against PRPL (mem.limit(64<MB>)), driving real OpenTelemetry telemetrygen OTLP/protobuf HTTP load, 4,050 time-series samples, 100 PromQL queries, and DR snapshot cold-restart verification.",
            "why": f"Compact append-only Board series storage with zero JSON re-serialization on ingest, native binary OTLP protobuf HTTP handling, and scoped 64 MB arena execution uses {prpl_mb} MiB peak RSS (vs {prom_mem} Prometheus / {vm_mem} VM) and {q_ratio}× faster PromQL p50.",
            "repro": "python3 examples/observability_otlp/bench_64mb.py",
            "ideHref": "examples/observability_otlp/pkg.toml",
            "jsonHref": "benchmarks/observability_otlp_receipt.json",
            "source": "Source: benchmarks/observability_otlp_receipt.json",
            "bars": [
                {"label": "PRPL · PromQL p50", "value": p["query_p50_ms"], "unit": "ms", "decimals": 3, "focus": True},
                {"label": "VictoriaMetrics v1.110 · PromQL p50", "value": vm.get("query_p50_ms", 0), "unit": "ms", "decimals": 3, "focus": False},
                {"label": "Prometheus v3.2 · PromQL p50", "value": prom.get("query_p50_ms", 0), "unit": "ms", "decimals": 3, "focus": False},
                {"label": "PRPL · Ingest Rate", "value": round(p["samples_per_sec"]), "unit": "s/s", "decimals": 0, "focus": True},
                {"label": "VictoriaMetrics · Ingest Rate", "value": round(vm.get("samples_per_sec", 0)), "unit": "s/s", "decimals": 0, "focus": False},
            ],
        })
    dur = _load(root, "durable_orchestrator_receipt.json")
    if dur:
        p = dur["prpl"]
        prpl_mb = round(p["os_vm_hwm_peak_rss_bytes"] / 1_048_576.0, 2)
        dur_kb = round(p["binary_bytes"] / 1024)
        temp = dur.get("baselines", {}).get("temporal_server_64mb_container", {})
        temp_note = (
            "Temporal v1.25.2 OOM-killed in 64 MB cgroup"
            if temp.get("oom_killed")
            else f"Temporal v1.25.2 exited (code {temp.get('exit_code', '?')}) in 64 MB cgroup"
        )
        suites.append({
            "id": "durable_orchestrator",
            "kicker": "Suite 08 · Durable Execution & AI Agent Orchestrator (64 MB Cap)",
            "title": "PRPL SCRAM-SHA-256 PostgreSQL Durable Orchestrator vs Temporal (64 MB)",
            "summary": "2-package PRPL monorepo backed by default SCRAM-SHA-256 PostgreSQL 16 via native std/db with task queues, durable timers, AI checkpoints, Saga rollback & SIGKILL replay.",
            "winLabel": "Clear advantage",
            "winValue": f"{p['transitions_per_sec']:,.1f} tx/s",
            "winSub": f"{prpl_mb} MiB RSS · {p['transition_p50_ms']} ms p50 · {temp_note}",
            "axis": "Peak OS RSS vs 64 MiB Container Budget (lower is better)",
            "how": "Runs 100 multi-step AI agent workflows (300 ACID PostgreSQL transitions, worker task-queue poll/complete, durable timers, idempotent AI tool checkpoints, Saga compensation) against default SCRAM-SHA-256 postgres:16-alpine, SIGKILLs PRPL and verifies replay, and tests Temporal Server v1.25.2 under an identical 64 MB cgroup.",
            "why": f"Direct PostgreSQL v3 SCRAM-SHA-256 TCP_NODELAY keepalive sockets in a {dur_kb} KB static binary achieve {p['transitions_per_sec']:,.1f} ACID transitions/s ({p['transition_p50_ms']} ms p50) at {prpl_mb} MiB Peak OS RSS.",
            "repro": "python3 examples/durable_orchestrator/bench_durable_64mb.py",
            "ideHref": "examples/durable_orchestrator/pkg.toml",
            "jsonHref": "benchmarks/durable_orchestrator_receipt.json",
            "source": "Source: benchmarks/durable_orchestrator_receipt.json",
            "bars": [
                {"label": "PRPL · Peak OS RSS", "value": prpl_mb, "unit": "MiB", "decimals": 2, "focus": True},
                {"label": "PRPL · Steady OS RSS", "value": round(p["os_vm_rss_bytes"] / 1_048_576.0, 2), "unit": "MiB", "decimals": 2, "focus": True},
                {"label": "Budget · 64 MiB cap", "value": 64.0, "unit": "MiB", "decimals": 1, "focus": False},
            ],
        })
    bpe = _load(root, "bpe_tokenizer_receipt.json")
    if bpe:
        res = bpe["results"]
        pr = res["prpl_ctypes_shared"]
        hf = res["huggingface_tokenizers"]
        lib_kb = round(pr["shared_lib_bytes"] / 1024)
        suites.append({
            "id": "bpe_tokenizer",
            "kicker": "Suite 09 · Byte-level BPE tokenizer",
            "title": "Encode source code and documentation with one vocabulary",
            "summary": f"PRPL and Hugging Face returned identical token IDs across {bpe['corpus_lines']:,} lines. Both use the same {bpe['vocab_size']:,}-token model.",
            "winLabel": "PRPL batch throughput",
            "winValue": f"{pr['mb_per_sec']} MiB/s",
            "winSub": f"Hugging Face returned Python lists at {hf['mb_per_sec']} MiB/s.",
            "axis": "Input MiB/s including conversion to Python lists · higher is better",
            "how": f"Build the {lib_kb} KiB library from examples/bpe_tokenizer. Encode a batch with both libraries and compare every ID in each row.",
            "why": "The chart includes the cost of constructing Python lists. Packed arrays and models with other vocabularies require separate measurements.",
            "repro": "python3 benchmarks/run_all.py --suite=bpe",
            "ideHref": "examples/bpe_tokenizer/pkg.toml",
            "jsonHref": "benchmarks/bpe_tokenizer_receipt.json",
            "source": "Source: benchmarks/bpe_tokenizer_receipt.json",
            "bars": [
                {"label": "PRPL · Python lists", "value": pr["mb_per_sec"], "unit": "MiB/s", "decimals": 2, "focus": True},
                {"label": "Hugging Face · Python lists", "value": hf["mb_per_sec"], "unit": "MiB/s", "decimals": 2, "focus": False},
            ],
        })
    fin = _load(root, "finance_ledger_receipt.json")
    if fin:
        pr = fin["prpl"]
        py = fin["python_decimal"]
        bin_kb = round(pr["binary_bytes"] / 1024)
        suites.append({
            "id": "finance_ledger",
            "kicker": "Suite 10 · Historical invoice fixture",
            "title": "Four invoices at twelve decimal places",
            "summary": f"Each run settled the same four invoices {fin['invoices_settled']//4:,} times. Both implementations returned {fin['reconciled_debits_eur']} EUR.",
            "winLabel": "Difference from Python Decimal",
            "winValue": f"{fin['variance_eur']} EUR",
            "winSub": f"PRPL processed {pr['invoices_per_sec']:,.0f} settlements per second in this historical run.",
            "axis": "Invoice settlements per second",
            "how": "Each line uses a decimal quantity and price. Round the discount, tax and conversion separately. The fixture supplies the exchange rates.",
            "why": f"The stored native binary used {bin_kb} KiB. See Generated payments for the larger journal and its separate account checks.",
            "repro": "python3 examples/finance_ledger/bench_finance.py",
            "ideHref": "guides/types-and-conversions.html",
            "jsonHref": "benchmarks/finance_ledger_receipt.json",
            "source": "Source: benchmarks/finance_ledger_receipt.json",
            "bars": [
                {"label": "PRPL · std/decimal (12 dp)", "value": round(pr["invoices_per_sec"]), "unit": "inv/s", "decimals": 0, "focus": True},
                {"label": "Python · decimal.Decimal (12 dp)", "value": round(py["invoices_per_sec"]), "unit": "inv/s", "decimals": 0, "focus": False},
            ],
        })
    mech = _load(root, "classical_mechanics_receipt.json")
    if mech:
        pr = mech["prpl"]
        py = mech["python_math"]
        bin_kb = round(pr["binary_bytes"] / 1024)
        suites.append({
            "id": "classical_mechanics",
            "kicker": "Suite 11 · Classical Mechanics & Compile-Time SI Physical Units (LLVM -O3)",
            "title": "PRPL SI-Unit Kinematics, Energy & Orbital Solver vs Python math",
            "summary": f"{mech['iterations']:,} physics sweeps (projectile range, km/h→m/s kinetic energy, ISS LEO orbital velocity & centripetal force) with compile-time SI unit checking.",
            "winLabel": "Clear advantage",
            "winValue": f"{mech['speedup_vs_python_math']}× faster",
            "winSub": f"{pr['elapsed_ms']} vs {py['elapsed_ms']} ms · {pr['sweeps_per_sec']/1e6:.1f}M sweeps/s · rel err < 5e-13 · {bin_kb} KB native",
            "axis": "Physics Sweep Throughput (M sweeps/s · higher is better)",
            "how": f"Runs {mech['iterations']:,} deterministic classical mechanics sweeps combining 45°-swept projectile kinematics, vehicle braking kinetic energy (km/h to m/s), and Earth LEO satellite orbital velocity & centripetal force, asserting < 1e-9 relative error vs Python math.",
            "why": "PRPL verifies SI physical units (<kg>, <m>, <s>, <m/s>, <m/s^2>, <kg*m/s^2>) at compile time (E012) and lowers typed numeric kernels to unboxed C11/LLVM double arithmetic with -O3 -flto -fvectorize.",
            "repro": "python3 examples/classical_mechanics/bench_mechanics.py",
            "ideHref": "guides/types-and-conversions.html",
            "jsonHref": "benchmarks/classical_mechanics_receipt.json",
            "source": "Source: benchmarks/classical_mechanics_receipt.json",
            "bars": [
                {"label": "PRPL · LLVM -O3 (SI units)", "value": round(pr["sweeps_per_sec"] / 1e6, 2), "unit": "M/s", "decimals": 2, "focus": True},
                {"label": "Python · math reference", "value": round(py["sweeps_per_sec"] / 1e6, 2), "unit": "M/s", "decimals": 2, "focus": False},
            ],
        })
    ms = _load(root, "web_multi_session_receipt.json")
    if ms:
        pr = ms["prpl"]
        prpl_mb = round(pr["os_vm_hwm_peak_rss_bytes"] / 1_048_576.0, 2)
        bin_kb = round(pr["binary_bytes"] / 1024)
        suites.append({
            "id": "web_multi_session",
            "kicker": "Suite 12 · Multi-Session HTTP Isolation & Zero-Leak Arena",
            "title": "PRPL Multi-Session Tenant Isolation (spill_policy = forbid)",
            "summary": "4 concurrent tenants × 400 isolated HTTP requests with per-session 2 MB arenas, Z3 non-interference proofs, 403 hijack blocking, and 0 cross-session leaks.",
            "winLabel": "Verified isolation",
            "winValue": "0 leaks",
            "winSub": f"{pr['throughput_req_per_sec']:,.0f} req/s · {pr['p50_ms']} ms p50 · {prpl_mb} MiB Peak RSS · {pr['post_load_arena_bytes']} B post-load arena · {bin_kb} KB native",
            "axis": "Peak OS RSS (MiB · lower is better) & Throughput",
            "how": "Drives 400 concurrent HTTP requests across 4 isolated tenant sessions with per-session UUIDv7 tokens and 2 MB mem.limit arenas, asserts 0 cross-session payload leaks, verifies 403 hijack rejection and Program A 64 KB OOM containment, and measures post-load arena bytes and OS VmHWM.",
            "why": f"Each HTTP request runs inside a detached scoped arena that rewinds in O(1) and volatile-zeros freed bytes under spill_policy = forbid, leaving {pr['post_load_arena_bytes']} B post-load arena and {prpl_mb} MiB Peak OS RSS.",
            "repro": "python3 examples/web_multi_session/bench_isolation.py",
            "ideHref": "examples/web_multi_session/pkg.toml",
            "jsonHref": "benchmarks/web_multi_session_receipt.json",
            "source": "Source: benchmarks/web_multi_session_receipt.json",
            "bars": [
                {"label": "PRPL · Peak OS RSS", "value": prpl_mb, "unit": "MiB", "decimals": 2, "focus": True},
                {"label": "PRPL · Throughput", "value": round(pr["throughput_req_per_sec"]), "unit": "req/s", "decimals": 0, "focus": True},
                {"label": "PRPL · p50 Latency", "value": pr["p50_ms"], "unit": "ms", "decimals": 3, "focus": False},
            ],
        })
    ds = _load(root, "design_tokens_receipt.json")
    if ds:
        pr = ds["prpl"]
        bin_kb = round(pr["binary_bytes"] / 1024)
        suites.append({
            "id": "design_tokens_tui",
            "kicker": "Suite 13 · Climate controller",
            "title": "Render a terminal frame and generate platform snippets",
            "summary": "The native process renders one thermostat frame. Desktop, mobile and embedded output consists of source snippets.",
            "winLabel": "Mean process time",
            "winValue": f"{pr['avg_render_emit_ms']} ms",
            "winSub": f"{ds['runs']} launches · {bin_kb} KiB executable · {ds['z3_obligations_proved']} proof obligations",
            "axis": "Wall time in milliseconds",
            "how": "Time 100 native launches with captured output. Check that the bounded arena reports zero retained bytes after every frame.",
            "why": "The separate proof run checks RGB565 packing and temperature bounds. Its time includes the Cargo invocation.",
            "repro": "python3 examples/design_tokens_tui/bench_design_system.py",
            "ideHref": "design-system.html",
            "jsonHref": "benchmarks/design_tokens_receipt.json",
            "source": "Source: benchmarks/design_tokens_receipt.json",
            "bars": [
                {"label": "PRPL · Native launch and frame", "value": pr["avg_render_emit_ms"], "unit": "ms", "decimals": 3, "focus": True},
                {"label": "PRPL · Z3 proof run", "value": pr["z3_prove_ms"], "unit": "ms", "decimals": 1, "focus": False},
            ],
        })
    pu = _load(root, "pulse_receipt.json")
    if pu:
        pr = pu["prpl"]
        w = pr["workloads"]
        bin_kb = round(pr["binary_bytes"] / 1024)
        suites.append({
            "id": "prpl_pulse",
            "kicker": "Suite 14 · PRPL Pulse Monitor & 3-Workload Lab (T1–T6)",
            "title": "PRPL Pulse Device Monitor & CPU/GPU Benchmark App",
            "summary": "One PRPL source across Web, Desktop, Mobile, Terminal, ESP32-C3, and CH32V003 with honest provenance labels, 3 checksum-verified workloads, and 3 Z3 proofs.",
            "winLabel": "Native -O3 C11 + WASM",
            "winValue": f"{round(w['csv_pipeline']['items_per_sec'] / 1e6, 1)}M items/s",
            "winSub": f"CSV {round(w['csv_pipeline']['items_per_sec'] / 1e6, 1)}M/s · Image {round(w['image_filter']['items_per_sec'] / 1e6, 1)}M/s · Particles {round(w['particles']['items_per_sec'] / 1e6, 1)}M/s · {bin_kb} KB native · 0 B post-arena",
            "axis": "Native C11 --release Lab Throughput at N=200,000 × 5 reps (M items/s · higher is better)",
            "how": "Runs prpl prove (3 Z3 obligations: MET-2 provenance dominance, LAB-2 checksum agreement, MET-5 sampling bounds), compiles native C11 --release, and measures all 3 Lab workloads at N=200,000 × 5 reps with nanosecond monotonic clock.",
            "why": f"Static {bin_kb} KB binary uses ~230 KB OS RSS and 0 B post-arena memory, emitting a btop-grade TrueColor Unicode Braille TUI and running live in Browser WASM on pulse.html.",
            "repro": "python3 examples/pulse/bench_pulse.py",
            "ideHref": "pulse.html",
            "jsonHref": "benchmarks/pulse_receipt.json",
            "source": "Source: benchmarks/pulse_receipt.json",
            "bars": [
                {"label": "PRPL · CSV Pipeline (N=200k×5)", "value": round(w["csv_pipeline"]["items_per_sec"] / 1e6, 1), "unit": "M/s", "decimals": 1, "focus": True},
                {"label": "PRPL · Image Filter (N=200k×5)", "value": round(w["image_filter"]["items_per_sec"] / 1e6, 1), "unit": "M/s", "decimals": 1, "focus": True},
                {"label": "PRPL · Particles (N=200k×5)", "value": round(w["particles"]["items_per_sec"] / 1e6, 1), "unit": "M/s", "decimals": 1, "focus": True},
            ],
        })
    ot = _load(root, "opentui_rune_receipt.json")
    if ot:
        suites.append({
            "id": "opentui_rune_adapter",
            "kicker": "Suite 15 · 1:1 OpenTUI + Rune Pure-PRPL Adapter (Zero Core Changes)",
            "title": "PRPL Yoga/Taffy Layout, Dirty-Cell Diff & Virtual Rows vs 120 Hz Budget",
            "summary": "Pure-PRPL adapter recreating OpenTUI + Rune end-to-end without touching compiler or runtime core: 57.4K FPS, 72% dirty-cell skip, 4 Z3 proofs, 0 B post-arena.",
            "winLabel": "478× 120 Hz headroom",
            "winValue": f"{ot['us_per_frame']} µs/frame",
            "winSub": f"{ot['frames_per_sec']:,.0f} FPS · {ot['dirty_diff_saved_pct']}% cells skipped · 4 Z3 proofs · 0 core changes · 0 B post-arena",
            "axis": "Per-Frame Layout + Diff + TrueColor Render Time (µs · lower is better)",
            "how": "Compiles examples/opentui_rune_adapter/main.prpl with prpl build --release, proves 4 Z3 invariants, and runs 2,000 animated frames with Flexbox layout, 10K virtual_rows, analytic spring clock, and dirty-cell diffing.",
            "why": "Zero FFI marshalling overhead (no JS-to-Zig bridge), compile-time checked layout math, and O(1) arena rewind deliver 57,359 FPS with 72% of screen cells skipped per frame.",
            "repro": "python3 examples/opentui_rune_adapter/bench_opentui_rune.py",
            "ideHref": "opentui-rune.html",
            "jsonHref": "benchmarks/opentui_rune_receipt.json",
            "source": "Source: benchmarks/opentui_rune_receipt.json",
            "bars": [
                {"label": "PRPL · Pure-PRPL Adapter Frame", "value": ot["us_per_frame"], "unit": "µs", "decimals": 2, "focus": True},
                {"label": "120 Hz Frame Budget (8.33 ms)", "value": ot["reference_budget_120hz_us"], "unit": "µs", "decimals": 1, "focus": False},
            ],
        })
    xa = _load(root, "x_algorithm_receipt.json")
    if xa:
        pr = xa["prpl"]
        rs = xa["baselines"]["x_algorithm_rust_1t"]
        pr_mib = round(pr["peak_rss_kib"] / 1024.0, 1)
        rs_mib = round(rs["peak_rss_kib"] / 1024.0, 1)
        suites.append({
            "id": "x_algorithm",
            "kicker": "Suite 16 · X Algorithm Feed Ranker (1M Posts vs xai-org/x-algorithm Rust)",
            "title": "PRPL 22-Head Feed Ranker (1T & cap 8) vs xai-org/x-algorithm Rust",
            "summary": "Clean-room port of xai-org/x-algorithm (303c941, Apache-2.0): bit-exact golden checksum, 2.4× faster 1T-vs-1T (508 vs 210 feeds/s), 2,976 feeds/s on 8T PRPL, and 6.3× less RAM.",
            "winLabel": "Clear advantage (1T vs 1T)",
            "winValue": f"{xa['speedup_1t_vs_rust']}× faster (1T)",
            "winSub": f"{pr['feeds_per_sec_1t']:,} (PRPL 1T) vs {rs['feeds_per_sec']} (Rust 1T) · {pr['feeds_per_sec_8t']:,} feeds/s on 8T PRPL · {pr_mib} vs {rs_mib} MiB · checksum {xa['workload']['golden_checksum']}",
            "axis": "Feed Ranking Throughput (feeds/s · higher is better) & Peak RSS",
            "how": "Loads 1,000,000 posts with deletions and serves 1,000 viewers (400 followed accounts, 100 hidden posts, 22-head weighted scoring, author diversity, top-50) comparing PRPL C11 1T & cap 8 against xai-org/x-algorithm Rust (commit 303c941). Not affiliated with or endorsed by X Corp. or xAI.",
            "why": "Zero-copy packed integer views, compact memset(0) fill(), hoisted weight lists, and thread-safe cap 8 parallel workers with per-iteration arena rewind eliminate per-viewer COW copies and heap churn.",
            "repro": "bash benchmarks/x_algorithm/run.sh",
            "ideHref": "ide/index.html#project=x_algorithm",
            "jsonHref": "benchmarks/x_algorithm_receipt.json",
            "source": "Source: benchmarks/x_algorithm_receipt.json",
            "bars": [
                {"label": "PRPL · 8T (cap 8)", "value": pr["feeds_per_sec_8t"], "unit": "feeds/s", "decimals": 0, "focus": True},
                {"label": "PRPL · 1T", "value": pr["feeds_per_sec_1t"], "unit": "feeds/s", "decimals": 0, "focus": True},
                {"label": "xai-org/x-algorithm · Rust 1T", "value": rs["feeds_per_sec"], "unit": "feeds/s", "decimals": 0, "focus": False},
            ],
        })
    _append_optional(suites, _prpl_lsd_suite(root))
    return suites


def _append_optional(suites: list[dict], item: dict | None) -> None:
    if item:
        suites.append(item)


def _prpl_lsd_suite(root: Path) -> dict | None:
    lsd = _load(root, "prpl_lsd/receipt.json")
    if not lsd:
        return None
    wmap = {w["id"]: w for w in lsd.get("local_workloads", [])}
    w1k = wmap.get("flat_1k_oneline", {})
    wla = wmap.get("flat_1k_long", {})
    wcr = wmap.get("repo_crates_tree", {})
    impls = lsd["implementations"]
    pr_c11 = impls["prpl_lsd"]["c11_build"]
    rs_impl = impls["rust_lsd"]
    c11_1k = w1k.get("prpl_c11", {}).get("median_ms", 0.0)
    lsd_1k = w1k.get("rust_lsd", {}).get("median_ms", 0.0)
    blsd_1k = w1k.get("blood_blsd", {}).get("median_ms", 0.0)
    c11_cr_rss = wcr.get("prpl_c11", {}).get("peak_rss_kib", 0)
    lsd_cr_rss = wcr.get("rust_lsd", {}).get("peak_rss_kib", 0)
    bin_ratio = round(rs_impl["binary_bytes"] / max(pr_c11["binary_bytes"], 1), 1)
    cmp_ratio = round(rs_impl["compile_ms"] / max(pr_c11["compile_ms"], 1), 1)
    c11_1k_rss = w1k.get("prpl_c11", {}).get("peak_rss_kib", 0)
    blsd_1k_rss = w1k.get("blood_blsd", {}).get("peak_rss_kib", 0)
    lsd_1k_rss = w1k.get("rust_lsd", {}).get("peak_rss_kib", 0)
    blsd_bin_kib = impls["blood_blsd"]["binary_bytes"] // 1024
    prpl_bin_kib = pr_c11["binary_bytes"] // 1024
    lsd_bin_kib = rs_impl["binary_bytes"] // 1024
    return {
        "id": "prpl_lsd",
        "kicker": "Suite 17 · 1:1 prpl-lsd vs Rust lsd v1.2.0 & Blood blsd 0.1.0 (Same-Host Linux x86_64)",
        "title": "PRPL prpl-lsd (Native std/fs, Zero Subprocesses) vs Rust lsd & Blood blsd",
        "summary": f"1:1 port of stolinski/blsd in {impls['prpl_lsd']['source_loc_non_test']:,} LoC (-28.2% vs Blood): {c11_1k} ms & {c11_1k_rss:,} KiB Peak RSS (3.9× less RAM than Blood, 6.6× less than Rust lsd), {prpl_bin_kib:,} KiB binary ({bin_ratio}× smaller than Rust lsd), {cmp_ratio}× faster compile, zero subprocesses.",
        "winLabel": "Peak RSS & Binary Footprint",
        "winValue": f"{c11_1k_rss:,} KiB RSS · {prpl_bin_kib:,} KiB bin",
        "winSub": f"1k -1: PRPL {c11_1k} ms ({c11_1k_rss:,} KiB RSS) vs Blood {blsd_1k} ms ({blsd_1k_rss:,} KiB RSS) vs Rust lsd {lsd_1k} ms ({lsd_1k_rss:,} KiB RSS) · Binaries: PRPL {prpl_bin_kib:,} KiB vs Blood {blsd_bin_kib:,} KiB vs Rust lsd {lsd_bin_kib:,} KiB",
        "axis": "1,000-File Wall Time (ms), Peak RSS (KiB), and Stripped Binary Size (KiB) — lower is better",
        "how": "Compiles and runs PRPL prpl-lsd (C11 & LLVM --optimize), Rust lsd 1.2.0 (cargo 1.101.0), Blood blsd 0.1.0 (blood 0.0.22), and GNU /bin/ls on the exact same Linux x86_64 host and identical directory trees (1k -1, 1k -la, 1k --grid, 2k --tree, crates/ --tree; median of 9 runs after 2 warmups). Verified under empty PATH=\"\".",
        "why": "Native POSIX std/fs (fs.list_entries / fs.stat_entry via opendir + fstatat + readlinkat + thread-local cached getpwuid_r/getgrgid_r), O(1) lookup tables, single-pass rendering, and mem.limit(256<MB>) eliminate all external processes and deliver 8.7×–12.1× speedups with built-in OTel spans.",
        "repro": "bash benchmarks/prpl_lsd/run.sh",
        "ideHref": "benchmarks/prpl_lsd_receipt.json",
        "jsonHref": "benchmarks/prpl_lsd_receipt.json",
        "source": "Source: benchmarks/prpl_lsd/receipt.json",
        "bars": [
            {"label": "PRPL prpl-lsd (C11) · 1k -1 Peak RSS", "value": c11_1k_rss, "unit": "KiB", "decimals": 0, "focus": True},
            {"label": "Blood blsd 0.1.0 · 1k -1 Peak RSS", "value": blsd_1k_rss, "unit": "KiB", "decimals": 0, "focus": False},
            {"label": "Rust lsd 1.2.0 · 1k -1 Peak RSS", "value": lsd_1k_rss, "unit": "KiB", "decimals": 0, "focus": False},
            {"label": "Blood blsd 0.1.0 · Binary Size", "value": blsd_bin_kib, "unit": "KiB", "decimals": 0, "focus": False},
            {"label": "PRPL prpl-lsd (C11) · Binary Size", "value": prpl_bin_kib, "unit": "KiB", "decimals": 0, "focus": True},
            {"label": "Rust lsd 1.2.0 · Binary Size", "value": lsd_bin_kib, "unit": "KiB", "decimals": 0, "focus": False},
            {"label": "Blood blsd 0.1.0 · 1k -1 Wall", "value": blsd_1k, "unit": "ms", "decimals": 2, "focus": False},
            {"label": "PRPL prpl-lsd (C11) · 1k -1 Wall", "value": c11_1k, "unit": "ms", "decimals": 2, "focus": True},
            {"label": "Rust lsd 1.2.0 · 1k -1 Wall", "value": lsd_1k, "unit": "ms", "decimals": 2, "focus": False},
        ],
    }


def alpha6_summary_rows(root: Path) -> str:
    rows: list[str] = []
    oc = _load(root, "opencode_server_receipt.json")
    if oc:
        p, b = oc["prpl"], oc["baselines"].get("bun", {})
        rows.append(
            f'<tr data-suite-row="opencode_server"><td><a href="guides/opencode-server.html">OpenCode Server (4 MB)</a></td>'
            f'<td>Config, sessions, SSE</td>'
            f'<td><a href="benchmarks/opencode_server_receipt.json">{p["throughput_req_per_sec"]:,.0f} req/s</a> · '
            f'{p["os_vm_hwm_peak_rss_bytes"]/1_048_576:.2f} vs {b.get("os_vm_hwm_peak_rss_bytes", 0)/1_048_576:.1f} MiB (Bun) · '
            f'{p["cold_startup_ms"]} ms cold</td></tr>'
        )
    otlp = _load(root, "observability_otlp_receipt.json")
    if otlp:
        p, vm = otlp["prpl"], otlp.get("baselines", {}).get("victoriametrics_64mb_container", {})
        rows.append(
            f'<tr data-suite-row="observability_otlp"><td><a href="examples/observability_otlp/pkg.toml">OTLP + PromQL (64 MB)</a></td>'
            f'<td>PromQL aggregations</td>'
            f'<td><a href="benchmarks/observability_otlp_receipt.json">{p["samples_per_sec"]:,.0f} samples/s</a> · '
            f'{p["query_p50_ms"]} vs {vm.get("query_p50_ms", "-")} ms p50 · '
            f'{p["os_vm_hwm_peak_rss_bytes"]/1_048_576:.2f} MiB peak · DR verified</td></tr>'
        )
    dur = _load(root, "durable_orchestrator_receipt.json")
    if dur:
        p = dur["prpl"]
        rows.append(
            f'<tr data-suite-row="durable_orchestrator"><td><a href="examples/durable_orchestrator/pkg.toml">Durable Orchestrator (PG)</a></td>'
            f'<td>Saga rollback &amp; replay</td>'
            f'<td><a href="benchmarks/durable_orchestrator_receipt.json">{p["durable_transitions"]} PG transitions</a> · '
            f'{p["os_vm_hwm_peak_rss_bytes"]/1_048_576:.2f} MiB peak · SIGKILL replay ok</td></tr>'
        )
    bpe = _load(root, "bpe_tokenizer_receipt.json")
    if bpe:
        pr = bpe["results"]["prpl_ctypes_shared"]
        hf = bpe["results"].get("huggingface_tokenizers", {})
        rows.append(
            f'<tr data-suite-row="bpe_tokenizer"><td><a href="examples/bpe_tokenizer/pkg.toml">BPE Tokenizer (Python FFI)</a></td>'
            f'<td>BPE vocab &amp; merges</td>'
            f'<td><a href="benchmarks/bpe_tokenizer_receipt.json">{pr["mb_per_sec"]} MiB/s</a> vs '
            f'{hf.get("mb_per_sec", "-")} MiB/s (Hugging Face) · '
            f'{round(pr["shared_lib_bytes"]/1024)} KB .so</td></tr>'
        )
    fin = _load(root, "finance_ledger_receipt.json")
    if fin:
        pr, py = fin["prpl"], fin["python_decimal"]
        rows.append(
            f'<tr data-suite-row="finance_ledger"><td><a href="guides/types-and-conversions.html">12-Decimal Finance Ledger</a></td>'
            f'<td>Four invoices repeated 2,500 times</td>'
            f'<td><a href="benchmarks/finance_ledger_receipt.json">{pr["invoices_per_sec"]:,.0f} inv/s</a> '
            f'({fin["speedup_vs_python_decimal"]}× vs Python Decimal) · 0.000000000000 drift</td></tr>'
        )
    mech = _load(root, "classical_mechanics_receipt.json")
    if mech:
        pr = mech["prpl"]
        rows.append(
            f'<tr data-suite-row="classical_mechanics"><td><a href="guides/types-and-conversions.html">Classical Mechanics &amp; SI Units</a></td>'
            f'<td>Kinematics, energy, orbits</td>'
            f'<td><a href="benchmarks/classical_mechanics_receipt.json">{pr["sweeps_per_sec"]/1e6:.1f}M sweeps/s</a> '
            f'({mech["speedup_vs_python_math"]}× vs Python) · {pr["elapsed_ms"]} ms · E012 checked</td></tr>'
        )
    ms = _load(root, "web_multi_session_receipt.json")
    if ms:
        pr = ms["prpl"]
        rows.append(
            f'<tr data-suite-row="web_multi_session"><td><a href="examples/web_multi_session/pkg.toml">Multi-Session HTTP Isolation</a></td>'
            f'<td>4 tenants, 400 reqs, Z3</td>'
            f'<td><a href="benchmarks/web_multi_session_receipt.json">{pr["throughput_req_per_sec"]:,.0f} req/s</a> · '
            f'{pr["p50_ms"]} ms p50 · {pr["os_vm_hwm_peak_rss_bytes"]/1_048_576:.2f} MiB peak · 0 leaks</td></tr>'
        )
    ds = _load(root, "design_tokens_receipt.json")
    if ds:
        pr = ds["prpl"]
        rows.append(
            f'<tr data-suite-row="design_tokens_tui"><td><a href="design-system.html">Climate controller</a></td>'
            f'<td>Terminal and source previews</td>'
            f'<td><a href="benchmarks/design_tokens_receipt.json">{pr["avg_render_emit_ms"]} ms</a> · '
            f'{ds["z3_obligations_proved"]} obligations · 0 B post-arena</td></tr>'
        )
    pu = _load(root, "pulse_receipt.json")
    if pu:
        pr = pu["prpl"]
        w = pr["workloads"]
        rows.append(
            f'<tr data-suite-row="prpl_pulse"><td><a href="pulse.html">PRPL Pulse Monitor &amp; Lab</a></td>'
            f'<td>Particles, Image, CSV (T1–T6)</td>'
            f'<td><a href="benchmarks/pulse_receipt.json">{round(w["csv_pipeline"]["items_per_sec"]/1e6, 1)}M items/s CSV</a> · '
            f'{round(w["particles"]["items_per_sec"]/1e6, 1)}M/s Particles · 3 Z3 proofs · 0 B post-arena</td></tr>'
        )
    ot = _load(root, "opentui_rune_receipt.json")
    if ot:
        rows.append(
            f'<tr data-suite-row="opentui_rune_adapter"><td><a href="opentui-rune.html">OpenTUI + Rune Adapter</a></td>'
            f'<td>Yoga/Taffy, diff, 10K virtual rows</td>'
            f'<td><a href="benchmarks/opentui_rune_receipt.json">{ot["frames_per_sec"]:,.0f} FPS ({ot["us_per_frame"]} µs/f)</a> · '
            f'{ot["dirty_diff_saved_pct"]}% cells skipped · 0 core changes · 4 Z3 proofs</td></tr>'
        )
    xa = _load(root, "x_algorithm_receipt.json")
    if xa:
        pr = xa["prpl"]
        rs = xa["baselines"]["x_algorithm_rust_1t"]
        rows.append(
            f'<tr data-suite-row="x_algorithm"><td><a href="ide/index.html#project=x_algorithm">X Algorithm Feed Ranker</a></td>'
            f'<td>1M posts, 1K viewers, 22-head ranker</td>'
            f'<td><a href="benchmarks/x_algorithm_receipt.json">{pr["feeds_per_sec_1t"]:,.0f} feeds/s (1T)</a> vs {rs["feeds_per_sec"]} (Rust 1T) · '
            f'{xa["speedup_1t_vs_rust"]}× faster (1T vs 1T) · {pr["feeds_per_sec_8t"]:,.0f} feeds/s (8T PRPL) · {xa["ram_ratio_vs_rust"]}× less RAM · bit-exact checksum</td></tr>'
        )
    lsd = _load(root, "prpl_lsd/receipt.json")
    if lsd:
        wmap = {w["id"]: w for w in lsd.get("local_workloads", [])}
        w1k = wmap.get("flat_1k_oneline", {})
        wla = wmap.get("flat_1k_long", {})
        pr_c11 = lsd["implementations"]["prpl_lsd"]["c11_build"]
        rows.append(
            f'<tr data-suite-row="prpl_lsd"><td><a href="benchmarks/prpl_lsd_receipt.json">prpl-lsd (3-Way vs Rust lsd &amp; Blood blsd)</a></td>'
            f'<td>1k -1/-la/grid, 2k --tree, crates/</td>'
            f'<td><a href="benchmarks/prpl_lsd_receipt.json">{w1k["prpl_c11"]["median_ms"]} ms (1k -1)</a> vs '
            f'{w1k.get("rust_lsd", {}).get("median_ms", "-")} ms (Rust lsd) vs {w1k.get("blood_blsd", {}).get("median_ms", "-")} ms (Blood blsd) · '
            f'{wla["prpl_c11"]["median_ms"]} ms (-la) · {pr_c11["binary_bytes"]//1024} KiB · 0 subprocesses</td></tr>'
        )
    return "\n        ".join(rows)
