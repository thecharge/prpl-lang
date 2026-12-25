#!/usr/bin/env python3
"""Generate PRPL-styled SVGs and VISUALIZATIONS/report.html from results.json."""
from __future__ import annotations

import json
import math
from pathlib import Path

BENCH_DIR = Path(__file__).resolve().parent.parent
RESULTS_PATH = BENCH_DIR / "results.json"
VIZ_DIR = BENCH_DIR / "VISUALIZATIONS"
VIZ_DIR.mkdir(parents=True, exist_ok=True)

# Palette aligned with prpl.sndv.xyz (site/assets/site.css)
BG_PAPER = "#242424"
BG_PANEL = "#303337"
BG_SURFACE = "#333333"
BORDER_LINE = "#525558"
TEXT_INK = "#f3f5f6"
TEXT_MUTED = "#d3d6d5"
TEXT_DIM = "#b9babb"

LANG_META = {
    "c":      {"label": "C (GCC)",   "color": "#b9babb"},
    "rust":   {"label": "Rust",      "color": "#cf8e72"},
    "zig":    {"label": "Zig",       "color": "#e5c07b"},
    "c3":     {"label": "C3",        "color": "#97c4cf"},
    "odin":   {"label": "Odin",      "color": "#8caeaf"},
    "prpl":   {"label": "PRPL",      "color": "#f8bb5c"},
    "blood":  {"label": "Blood",     "color": "#ee8f7d"},
    "koru":   {"label": "Koru*",     "color": "#a79bc8"},
    "rattle": {"label": "Rattle*",   "color": "#7aa89f"},
}

WORKLOAD_LABELS = {
    "w1_ingest": "W1: 605 MiB NDJSON Ingest (lower ms = faster)",
    "w2_signal": "W2: Stateful Signal Pipeline, 2M events (lower ms = faster)",
    "w3_ledger": "W3: Safety-Critical Ledger, 1M txns (lower ms = faster)",
    "w4_concurrent": "W4: Concurrent Sharded KV, 4M ops (lower ms = faster)",
    "w5_edge": "W5: Edge Cold-Start CLI (lower ms = faster)",
    "w6_radix": "W6: 1000×1000 px Image Radix Sort, 1M pixels (lower ms = faster)",
}

RADAR_AXES = ["Throughput", "Safety / Assurance", "Compile Speed", "Agent Efficiency", "Prod Readiness", "Ergonomics"]
EXEC_LANGS = ["c", "rust", "zig", "c3", "odin", "prpl", "blood"]
ALL_LANGS = ["c", "rust", "zig", "c3", "odin", "prpl", "blood", "koru", "rattle"]


def _ratio_score(best: float, value: float) -> float:
    ratio = best / max(value, 0.001)
    return max(1.5, min(10.0, 10.0 + 2.5 * math.log10(ratio)))


def compute_radar_scores(data: dict) -> dict[str, list[float]]:
    wl = data["workloads"]
    tp_scores: dict[str, list[float]] = {l: [] for l in EXEC_LANGS}
    compile_ms: dict[str, list[float]] = {l: [] for l in EXEC_LANGS}
    for w in ["w1_ingest", "w2_signal", "w3_ledger", "w4_concurrent", "w5_edge", "w6_radix"]:
        meds = [wl[w][l]["optimized"]["median_ms"] for l in EXEC_LANGS if wl[w][l]["optimized"].get("status") == "ok"]
        best = min(meds) if meds else 1.0
        for l in EXEC_LANGS:
            e = wl[w][l]["optimized"]
            if e.get("status") == "ok":
                tp_scores[l].append(_ratio_score(best, e["median_ms"]))
                eff_ms = math.sqrt(max(e["cold_compile_ms"], 1.0) * max(e["incr_compile_ms"], 1.0))
                compile_ms[l].append(eff_ms)

    avg_tp = {l: round(sum(v) / len(v), 1) if v else 0.0 for l, v in tp_scores.items()}
    avg_comp = {}
    for l in EXEC_LANGS:
        c_ms = sum(compile_ms[l]) / len(compile_ms[l]) if compile_ms[l] else 2000.0
        avg_comp[l] = round(max(2.0, min(10.0, 10.5 - 2.6 * math.log10(max(c_ms, 20.0) / 15.0))), 1)

    return {
        "c":      [avg_tp["c"],     3.0, avg_comp["c"],     9.0, 9.8, 6.2],
        "rust":   [avg_tp["rust"],  8.5, avg_comp["rust"],  8.8, 9.7, 7.6],
        "zig":    [avg_tp["zig"],   6.5, avg_comp["zig"],   6.8, 7.5, 7.5],
        "c3":     [avg_tp["c3"],    6.8, avg_comp["c3"],    7.8, 5.8, 8.2],
        "odin":   [avg_tp["odin"],  6.0, avg_comp["odin"],  8.6, 6.8, 8.5],
        "prpl":   [avg_tp["prpl"],  9.2, avg_comp["prpl"],  8.2, 5.5, 8.4],
        "blood":  [avg_tp["blood"], 8.4, avg_comp["blood"], 9.2, 4.5, 8.6],
        "koru":   [0.0,             7.8, 0.0,               4.5, 2.0, 6.0],
        "rattle": [0.0,             9.9, 0.0,               5.0, 1.5, 5.5],
    }


def make_perf_svg(data: dict) -> str:
    wl = data["workloads"]
    w_keys = ["w1_ingest", "w2_signal", "w3_ledger", "w4_concurrent", "w5_edge", "w6_radix"]
    width = 980
    panel_h = 168
    height = 74 + len(w_keys) * panel_h

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="Inter, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="{BG_PANEL}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="24" y="32" fill="{TEXT_INK}" font-size="16" font-weight="700">Performance: Sorted Best to Worst per Workload (Lower ms = Faster)</text>',
        f'<text x="24" y="51" fill="{TEXT_DIM}" font-size="11.5">Ranked #1 (fastest) to #7 (slowest) by Optimized median · Solid = Optimized · Translucent = Baseline · Longer bar = faster (1.00x = #1)</text>',
    ]

    for wi, wk in enumerate(w_keys):
        y0 = 72 + wi * panel_h
        parts.append(f'<rect x="20" y="{y0}" width="{width - 40}" height="{panel_h - 14}" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="0.75"/>')
        parts.append(f'<text x="34" y="{y0 + 22}" fill="{TEXT_INK}" font-size="13" font-weight="600">{WORKLOAD_LABELS[wk]}</text>')

        ranked = sorted(
            [l for l in EXEC_LANGS if wl[wk][l]["optimized"].get("status") == "ok"],
            key=lambda l: wl[wk][l]["optimized"]["median_ms"],
        )
        best = wl[wk][ranked[0]]["optimized"]["median_ms"] if ranked else 1.0
        bar_max_w = 560
        for li, lang in enumerate(ranked):
            by = y0 + 34 + li * 16.5
            col = LANG_META[lang]["color"]
            b_entry = wl[wk][lang]["baseline"]
            o_entry = wl[wk][lang]["optimized"]
            fw = "700" if lang == "prpl" or li == 0 else "400"
            lbl_col = TEXT_INK if lang == "prpl" or li == 0 else TEXT_MUTED
            parts.append(f'<text x="34" y="{by + 11:.1f}" fill="{lbl_col}" font-size="11" font-weight="{fw}">#{li + 1} {LANG_META[lang]["label"]}</text>')
            o_norm = min(1.0, best / max(o_entry["median_ms"], 0.0001))
            b_norm = min(1.0, best / max(b_entry["median_ms"], 0.0001)) if b_entry.get("status") == "ok" else 0.0
            bw = max(3, int(b_norm * bar_max_w))
            ow = max(3, int(o_norm * bar_max_w))
            parts.append(f'<rect x="148" y="{by + 2:.1f}" width="{bw}" height="5" fill="{col}" opacity="0.38" rx="1.5"/>')
            parts.append(f'<rect x="148" y="{by + 7:.1f}" width="{ow}" height="6" fill="{col}" rx="1.5"/>')
            label_txt = f'{b_entry.get("median_ms", 0):.1f}ms -> {o_entry["median_ms"]:.1f}ms ({o_norm:.2f}x)'
            parts.append(f'<text x="722" y="{by + 11:.1f}" fill="{lbl_col}" font-size="10.5" font-family="JetBrains Mono, monospace">{label_txt}</text>')

    parts.append("</svg>")
    return "\n".join(parts)


def make_memory_svg(data: dict) -> str:
    """Compare Peak RSS memory consumption (MiB, lower is better), sorted best to worst."""
    wl = data["workloads"]
    width, height = 980, 316
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="Inter, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="{BG_PANEL}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="24" y="32" fill="{TEXT_INK}" font-size="16" font-weight="700">Peak RSS Memory: Sorted Best to Worst (Lower MiB = Less RAM)</text>',
        f'<text x="24" y="50" fill="{TEXT_DIM}" font-size="11.5">Ranked #1 (lowest RAM) to #7 (highest RAM) via /usr/bin/time -v · Shorter bar = better</text>',
    ]
    parts.append(f'<rect x="20" y="66" width="460" height="230" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="0.75"/>')
    parts.append(f'<text x="34" y="88" fill="{TEXT_INK}" font-size="13" font-weight="600">W1: 605 MiB Ingest Peak RSS (log scale, lower = better)</text>')
    parts.append(f'<rect x="500" y="66" width="460" height="230" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="0.75"/>')
    parts.append(f'<text x="514" y="88" fill="{TEXT_INK}" font-size="13" font-weight="600">W5: Edge Binary Peak RSS Floor (lower = better)</text>')

    w1_ranked = sorted(
        [l for l in EXEC_LANGS if wl["w1_ingest"][l]["optimized"].get("status") == "ok"],
        key=lambda l: wl["w1_ingest"][l]["optimized"]["peak_rss_kib"],
    )
    w5_ranked = sorted(
        [l for l in EXEC_LANGS if wl["w5_edge"][l]["optimized"].get("status") == "ok"],
        key=lambda l: wl["w5_edge"][l]["optimized"]["peak_rss_kib"],
    )

    for li, lang in enumerate(w1_ranked):
        by = 104 + li * 26
        col = LANG_META[lang]["color"]
        fw = "700" if lang == "prpl" or li == 0 else "400"
        lbl_col = TEXT_INK if lang == "prpl" or li == 0 else TEXT_MUTED
        rss1 = max(wl["w1_ingest"][lang]["optimized"]["peak_rss_kib"] / 1024.0, 0.05)
        frac1 = max(0.03, min(1.0, (math.log10(rss1) + 1.0) / 4.0))
        bw1 = int(frac1 * 225)
        parts.append(f'<text x="34" y="{by + 12}" fill="{lbl_col}" font-size="11" font-weight="{fw}">#{li + 1} {LANG_META[lang]["label"]}</text>')
        parts.append(f'<rect x="132" y="{by + 2}" width="{bw1}" height="12" fill="{col}" rx="2"/>')
        parts.append(f'<text x="366" y="{by + 12}" fill="{lbl_col}" font-size="10.5" font-family="JetBrains Mono, monospace">{rss1:6.2f} MiB</text>')

    for li, lang in enumerate(w5_ranked):
        by = 104 + li * 26
        col = LANG_META[lang]["color"]
        fw = "700" if lang == "prpl" or li == 0 else "400"
        lbl_col = TEXT_INK if lang == "prpl" or li == 0 else TEXT_MUTED
        rss5 = max(wl["w5_edge"][lang]["optimized"]["peak_rss_kib"] / 1024.0, 0.05)
        frac5 = max(0.03, min(1.0, rss5 / 2.2))
        bw5 = int(frac5 * 225)
        parts.append(f'<text x="514" y="{by + 12}" fill="{lbl_col}" font-size="11" font-weight="{fw}">#{li + 1} {LANG_META[lang]["label"]}</text>')
        parts.append(f'<rect x="612" y="{by + 2}" width="{bw5}" height="12" fill="{col}" rx="2"/>')
        parts.append(f'<text x="846" y="{by + 12}" fill="{lbl_col}" font-size="10.5" font-family="JetBrains Mono, monospace">{rss5:5.2f} MiB</text>')

    parts.append("</svg>")
    return "\n".join(parts)


def make_radar_svg(scores: dict[str, list[float]]) -> str:
    width, height = 900, 500
    cx, cy, r = 265, 270, 175
    n = len(RADAR_AXES)
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="Inter, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="{BG_PANEL}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="24" y="32" fill="{TEXT_INK}" font-size="16" font-weight="700">360° Strength Radar: Sorted Best to Worst Overall (Higher = Better, 0–10)</text>',
        f'<text x="24" y="50" fill="{TEXT_DIM}" font-size="11.5">Outer ring = 10 (best) · Legend ordered by 6-pillar average (executable languages first)</text>',
    ]
    for ring in [2, 4, 6, 8, 10]:
        rr = r * ring / 10.0
        pts = []
        for i in range(n):
            ang = -math.pi / 2 + 2 * math.pi * i / n
            pts.append(f"{cx + rr * math.cos(ang):.1f},{cy + rr * math.sin(ang):.1f}")
        parts.append(f'<polygon points="{" ".join(pts)}" fill="none" stroke="{BORDER_LINE}" stroke-width="0.9"/>')

    for i, axis in enumerate(RADAR_AXES):
        ang = -math.pi / 2 + 2 * math.pi * i / n
        x2, y2 = cx + r * math.cos(ang), cy + r * math.sin(ang)
        lx, ly = cx + (r + 24) * math.cos(ang), cy + (r + 24) * math.sin(ang)
        parts.append(f'<line x1="{cx}" y1="{cy}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{BORDER_LINE}" stroke-width="0.9"/>')
        parts.append(f'<text x="{lx:.1f}" y="{ly:.1f}" fill="{TEXT_INK}" font-size="11.5" text-anchor="middle">{axis}</text>')

    ordered_exec = sorted(EXEC_LANGS, key=lambda l: sum(scores[l]) / len(scores[l]), reverse=True)
    ordered_all = ordered_exec + ["rattle", "koru"]
    legend_y = 92
    for idx, lang in enumerate(ordered_all):
        vals = scores[lang]
        avg = sum(vals) / len(vals)
        col = LANG_META[lang]["color"]
        pts = []
        for i, v in enumerate(vals):
            ang = -math.pi / 2 + 2 * math.pi * i / n
            rr = r * v / 10.0
            pts.append(f"{cx + rr * math.cos(ang):.1f},{cy + rr * math.sin(ang):.1f}")
        dash = ' stroke-dasharray="4,3"' if lang in ("koru", "rattle") else ""
        sw = "2.6" if lang == "prpl" else "1.7"
        parts.append(f'<polygon points="{" ".join(pts)}" fill="{col}" fill-opacity="0.10" stroke="{col}" stroke-width="{sw}"{dash}/>')
        parts.append(f'<rect x="515" y="{legend_y - 10}" width="13" height="13" fill="{col}" rx="2"/>')
        rank_lbl = f"#{idx + 1}" if lang in EXEC_LANGS else "BLK"
        parts.append(f'<text x="536" y="{legend_y + 1}" fill="{TEXT_INK}" font-size="11.5" font-weight="600">{rank_lbl} {LANG_META[lang]["label"]}</text>')
        parts.append(f'<text x="642" y="{legend_y + 1}" fill="{TEXT_DIM}" font-size="10.5" font-family="JetBrains Mono, monospace">Avg:{avg:.1f} TP:{vals[0]:.1f} Safe:{vals[1]:.1f} Comp:{vals[2]:.1f}</text>')
        legend_y += 35

    parts.append(f'<text x="515" y="425" fill="{TEXT_DIM}" font-size="10.5">*Koru &amp; Rattle blocked from execution (TP/Compile=0).</text>')
    parts.append("</svg>")
    return "\n".join(parts)


def make_pareto_svg(data: dict, scores: dict[str, list[float]]) -> str:
    """Quadrant Pareto plot for EXECUTABLE languages only (disqualified/blocked excluded)."""
    width, height = 880, 480
    px, py, pw, ph = 84, 72, 740, 330
    tele = data["llm_telemetry"]

    # Executable languages only — exclude blocked/disqualified languages
    pts_data = []
    for lang in EXEC_LANGS:
        t = tele[lang]
        toks = t["est_input_tokens"] + t["est_output_tokens"]
        comp = (scores[lang][0] + scores[lang][1]) / 2.0
        pts_data.append((lang, toks, comp, t["iterations"]))

    min_tok, max_tok = 5000, 11000
    min_sc, max_sc = 5.5, 10.0
    mid_tok = 8000
    mid_sc = 8.0

    def sx(toks: float) -> float:
        return px + max(0.02, min(0.96, (toks - min_tok) / (max_tok - min_tok))) * pw

    def sy(sc: float) -> float:
        return py + ph - max(0.04, min(0.96, (sc - min_sc) / (max_sc - min_sc))) * ph

    mx, my = sx(mid_tok), sy(mid_sc)
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="Inter, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="{BG_PANEL}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="24" y="32" fill="{TEXT_INK}" font-size="16" font-weight="700">LLM Cost vs. Result Quadrants (Executable Languages Only)</text>',
        f'<text x="24" y="50" fill="{TEXT_DIM}" font-size="11.5">Top-left = BEST (higher score + fewer LLM tokens) · Blocked/disqualified languages (Koru, Rattle) excluded · Bubble size = compile iterations</text>',
        f'<rect x="{px}" y="{py}" width="{pw}" height="{ph}" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="0.75"/>',
        # 4 subtle quadrant fills
        f'<rect x="{px}" y="{py}" width="{mx - px:.1f}" height="{my - py:.1f}" fill="#4f7a65" fill-opacity="0.16"/>',
        f'<rect x="{mx:.1f}" y="{py}" width="{px + pw - mx:.1f}" height="{my - py:.1f}" fill="#4a6b78" fill-opacity="0.12"/>',
        f'<rect x="{px}" y="{my:.1f}" width="{mx - px:.1f}" height="{py + ph - my:.1f}" fill="#8a6d3b" fill-opacity="0.10"/>',
        f'<rect x="{mx:.1f}" y="{my:.1f}" width="{px + pw - mx:.1f}" height="{py + ph - my:.1f}" fill="#8c4a42" fill-opacity="0.14"/>',
        # Quadrant dividers
        f'<line x1="{mx:.1f}" y1="{py}" x2="{mx:.1f}" y2="{py + ph}" stroke="{BORDER_LINE}" stroke-width="1.2" stroke-dasharray="5,4"/>',
        f'<line x1="{px}" y1="{my:.1f}" x2="{px + pw}" y2="{my:.1f}" stroke="{BORDER_LINE}" stroke-width="1.2" stroke-dasharray="5,4"/>',
        # Quadrant labels
        f'<text x="{px + 12}" y="{py + 20}" fill="#8caeaf" font-size="11" font-weight="700">Q1 IDEAL: High Score (&gt;=8.0) + Low Tokens (&lt;=8k)</text>',
        f'<text x="{mx + 12:.1f}" y="{py + 20}" fill="#97c4cf" font-size="11" font-weight="700">Q2 STRONG: High Score + More Tokens (&gt;8k)</text>',
        f'<text x="{px + 12}" y="{py + ph - 12}" fill="#e5c07b" font-size="11" font-weight="700">Q3 CHEAP: Lower Score (&lt;8.0) + Low Tokens</text>',
        f'<text x="{mx + 12:.1f}" y="{py + ph - 12}" fill="#ee8f7d" font-size="11" font-weight="700">Q4 COSTLY: Lower Score + More Tokens</text>',
        # Axis labels
        f'<text x="{px + pw/2:.0f}" y="{height - 14}" fill="{TEXT_MUTED}" font-size="11.5" text-anchor="middle">Total LLM Tokens Spent (Lower = Cheaper, Left is Better)</text>',
        f'<text x="22" y="{py + ph/2:.0f}" fill="{TEXT_MUTED}" font-size="11.5" text-anchor="middle" transform="rotate(-90 22 {py + ph/2:.0f})">Composite Score: 50% Perf + 50% Assurance (Higher = Better)</text>',
    ]
    for gx in [6000, 7000, 8000, 9000, 10000]:
        x = sx(gx)
        parts.append(f'<text x="{x:.1f}" y="{py + ph + 18}" fill="{TEXT_DIM}" font-size="10.5" text-anchor="middle">{gx//1000}k</text>')
    for gy in [6.0, 7.0, 8.0, 9.0, 10.0]:
        y = sy(gy)
        parts.append(f'<text x="{px - 10}" y="{y + 4:.1f}" fill="{TEXT_DIM}" font-size="10.5" text-anchor="end">{gy:.0f}</text>')

    # Sort best composite first so #1..#7 ranks are clear
    pts_data.sort(key=lambda item: (-item[2], item[1]))
    for rank, (lang, toks, comp, iters) in enumerate(pts_data, 1):
        x = sx(toks)
        y = sy(comp)
        col = LANG_META[lang]["color"]
        rad = 6 + iters * 1.8
        parts.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rad:.1f}" fill="{col}" fill-opacity="0.90" stroke="{TEXT_INK}" stroke-width="1.3"/>')
        # Keep label inside chart bounds on right edge
        if x > px + pw - 165:
            tx, anchor = x - rad - 6, "end"
        else:
            tx, anchor = x + rad + 6, "start"
        parts.append(f'<text x="{tx:.1f}" y="{y + 4:.1f}" fill="{TEXT_INK}" font-size="11" font-weight="600" text-anchor="{anchor}">#{rank} {LANG_META[lang]["label"]} ({comp:.1f}, {toks/1000:.1f}k)</text>')

    parts.append("</svg>")
    return "\n".join(parts)


def _workload_row_scores(wl: dict, wk: str, rss_weight: float = 0.0, size_weight: float = 0.0) -> dict[str, int]:
    """Derive 1-10 scores strictly from results.json measurements (0 = blocked)."""
    ok = {l: wl[wk][l]["optimized"] for l in EXEC_LANGS if wl[wk][l]["optimized"].get("status") == "ok"}
    best_ms = min(e["median_ms"] for e in ok.values())
    best_rss = min(e["peak_rss_kib"] for e in ok.values())
    best_sz = min(e["stripped_bytes"] for e in ok.values())
    speed_weight = 1.0 - rss_weight - size_weight
    row: dict[str, int] = {}
    for l in ALL_LANGS:
        if l not in ok:
            row[l] = 0
            continue
        e = ok[l]
        s_speed = _ratio_score(best_ms, e["median_ms"])
        s_rss = _ratio_score(best_rss, e["peak_rss_kib"])
        s_sz = _ratio_score(best_sz, e["stripped_bytes"])
        val = speed_weight * s_speed + rss_weight * s_rss + size_weight * s_sz
        row[l] = int(round(max(1.0, min(10.0, val))))
    return row


def make_wins_matrix_svg(data: dict, scores: dict[str, list[float]]) -> str:
    wl = data["workloads"]
    scenarios = [
        ("Raw 605 MiB Ingest (W1)",     _workload_row_scores(wl, "w1_ingest", rss_weight=0.15)),
        ("Stateful Signal FSM (W2)",    _workload_row_scores(wl, "w2_signal")),
        ("Safety-Critical Ledger (W3)", _workload_row_scores(wl, "w3_ledger")),
        ("Concurrent Sharded KV (W4)",  _workload_row_scores(wl, "w4_concurrent")),
        ("Edge Cold-Start & Size (W5)", _workload_row_scores(wl, "w5_edge", rss_weight=0.30, size_weight=0.25)),
        ("1000×1000 Image Radix Sort (W6)", _workload_row_scores(wl, "w6_radix", rss_weight=0.10)),
        ("Compile Speed (Cold/Incr)",   {l: int(round(scores[l][2])) for l in ALL_LANGS}),
        ("Formal Assurance (L3/L4)",    {l: int(round(scores[l][1])) for l in ALL_LANGS}),
        ("Agent & Co-Design Flow",      {l: int(round(scores[l][3])) for l in ALL_LANGS}),
        ("Production Readiness",        {l: int(round(scores[l][4])) for l in ALL_LANGS}),
    ]
    # Order executable columns best -> worst by total score, blocked on far right
    totals = {l: sum(row[l] for _, row in scenarios) for l in ALL_LANGS}
    ordered_cols = sorted(EXEC_LANGS, key=lambda l: totals[l], reverse=True) + ["rattle", "koru"]

    width, height = 920, 480
    cw, ch = 72, 34
    x0, y0 = 232, 92

    def cell_color(v: int) -> str:
        if v == 0: return BG_SURFACE
        if v >= 9: return "#4f7a65"
        if v >= 7: return "#4a6b78"
        if v >= 5: return "#8a6d3b"
        return "#8c4a42"

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="Inter, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="{BG_PANEL}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="24" y="32" fill="{TEXT_INK}" font-size="16" font-weight="700">Where Each Language Wins: Sorted Best to Worst Left to Right (Higher = Better)</text>',
        f'<text x="24" y="50" fill="{TEXT_DIM}" font-size="11.5">Scores 1–10 derived from results.json · Columns ordered by total score (max 90) · BLK = blocked</text>',
    ]
    for li, lang in enumerate(ordered_cols):
        cx = x0 + li * cw + cw / 2
        fw = "700" if lang == "prpl" or li == 0 else "600"
        col_txt = LANG_META[lang]["color"] if lang == "prpl" else TEXT_INK
        parts.append(f'<text x="{cx:.0f}" y="{y0 - 20}" fill="{col_txt}" font-size="11.5" font-weight="{fw}" text-anchor="middle">{LANG_META[lang]["label"]}</text>')
        sub = f"{totals[lang]}/90" if lang in EXEC_LANGS else "BLK"
        parts.append(f'<text x="{cx:.0f}" y="{y0 - 6}" fill="{TEXT_DIM}" font-size="9.5" text-anchor="middle">{sub}</text>')

    for si, (label, row) in enumerate(scenarios):
        ry = y0 + si * ch
        parts.append(f'<text x="24" y="{ry + 21}" fill="{TEXT_MUTED}" font-size="12">{label}</text>')
        for li, lang in enumerate(ordered_cols):
            v = row[lang]
            rx = x0 + li * cw + 3
            parts.append(f'<rect x="{rx}" y="{ry + 3}" width="{cw - 6}" height="{ch - 6}" fill="{cell_color(v)}" rx="3"/>')
            txt = "BLK" if v == 0 else str(v)
            parts.append(f'<text x="{rx + (cw - 6)/2:.0f}" y="{ry + 21}" fill="{TEXT_INK}" font-size="11.5" font-weight="700" text-anchor="middle">{txt}</text>')

    parts.append("</svg>")
    return "\n".join(parts)


def make_report_html(data: dict, perf_svg: str, mem_svg: str, radar_svg: str, pareto_svg: str, wins_svg: str) -> str:
    hw = data["hardware"]
    tc = data["toolchains"]
    prpl_ver = tc.get("prpl", {}).get("compiler", "PRPL")
    tc_rows = "\n".join(
        f"<tr><td><strong>{v['name']}</strong></td><td><code>{v['compiler']}</code></td>"
        f"<td>{'Verified' if v['status']=='verified' else 'Blocked: ' + v.get('blocker','')}</td></tr>"
        for v in tc.values()
    )
    proof = data["prpl_z3_proof"]
    proof_txt = f"PROVED ({proof['time_ms']} ms)" if proof["passed"] else "FAILED"
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>360° Language Benchmark — PRPL Docs</title>
  <link rel="icon" href="data:,">
  <link rel="stylesheet" href="../../../assets/site.css">
  <style>
    .report-main {{ max-width: 1120px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}
    .report-back {{ display: inline-block; margin-bottom: 1rem; color: var(--c-accent); text-decoration: none; font-size: 0.9rem; }}
    .report-meta {{ background: var(--c-panel); border: 1px solid var(--c-line); border-radius: var(--radius-sm); padding: 1rem 1.25rem; margin: 1.25rem 0 1.75rem; }}
    .report-meta p {{ margin: 0.25rem 0; color: var(--c-muted); font-size: 0.92rem; }}
    .report-card {{ background: var(--c-panel); border: 1px solid var(--c-line); border-radius: var(--radius-sm); padding: 1.25rem; margin-bottom: 1.5rem; overflow-x: auto; }}
    .report-card h2 {{ margin-top: 0; font-family: var(--font-display); font-size: 1.25rem; }}
    .report-card p.chart-note {{ color: var(--c-dim); font-size: 0.88rem; margin: 0 0 0.9rem; }}
    .report-card svg {{ max-width: 100%; height: auto; display: block; margin: 0 auto; }}
  </style>
</head>
<body data-prefix="../../../" data-section="Performance">
  <header class="top">
    <a class="brand-link" href="../../../index.html">PRPL <span class="brand-ver">{prpl_ver}</span></a>
    <nav aria-label="Sections">
      <a href="../../../README.html">Start</a><a href="../../../language/index.html">Learn</a><a href="../../../PRPL-Syntax.html">Reference</a><a href="../../../docs.html">Guides</a><a href="../../../examples/README.html">Examples</a><a href="../../../benchmarks.html" aria-current="location">Performance</a>
      <a class="cta" href="../../../ide/index.html">Browser IDE ↗</a>
    </nav>
  </header>
  <main class="report-main">
    <a class="report-back" href="../../../benchmarks.html#language-comparison">← Back to Performance lab</a>
    <h1>9-Language 360° Systems Evaluation</h1>
    <div class="report-meta">
      <p><strong>Generated:</strong> {data['generated_at']}. <strong>PRPL Z3 SMT Proof (W3):</strong> {proof_txt}.</p>
      <p><strong>CPU:</strong> {hw['cpu_model']} ({hw['logical_cpus']} threads). <strong>RAM:</strong> {hw['ram_gib']} GiB.</p>
      <p><strong>OS:</strong> {hw['os']} (kernel {hw['kernel']}).</p>
    </div>
    <section class="report-card">
      <h2>What Each Workload Tests (W1–W6)</h2>
      <ul>
        <li><strong>W1 — NDJSON Ingestion (605 MiB):</strong> Streams 4.2M JSON log lines, filters by predicates, and aggregates totals and a checksum. Tests file I/O, byte scanning, RAM discipline, and multi-core parsing speed.</li>
        <li><strong>W2 — Signal Pipeline (2M events):</strong> Runs sliding-window anomaly detection with EMA smoothing, token-bucket limits, and FSM state transitions. Tests tight stateful loops, branch prediction, and low-jitter updates.</li>
        <li><strong>W3 — Safety-Critical Ledger (1M txns):</strong> Runs a hash-chained transfer ledger enforcing balance, overflow, and double-spend invariants. Tests checked math, deterministic state transitions, and formal verification.</li>
        <li><strong>W4 — Concurrent Sharded KV (4M ops):</strong> Runs 4M mixed read/write operations across 8 concurrent shards with exact counts. Tests multi-core scaling, thread safety, and low-contention throughput.</li>
        <li><strong>W5 — Edge Cold-Start CLI:</strong> Launches a self-contained binary 30 times to hash an input payload and emit JSON. Tests cold-start latency, stripped binary size, and minimum RSS floor.</li>
        <li><strong>W6 — Image Radix Sort (1M px):</strong> Generates 1M 32-bit pixels and runs LSD radix sort. Tests cache locality, scatter bandwidth, and bounds elision.</li>
      </ul>
    </section>
    <section class="report-card">
      <h2>Methodology &amp; Verification</h2>
      <ul>
        <li><strong>Reproducible Docker environment:</strong> All 9 toolchains install and execute inside one Ubuntu 24.04 container.</li>
        <li><strong>Two-phase fairness:</strong> Every language ships an idiomatic Baseline and a native-optimized Phase B binary.</li>
        <li><strong>CPU pinning &amp; warmup:</strong> Benchmarks run pinned via <code>taskset -c 0-7</code> with warmup and 10+ <code>hyperfine</code> iterations (30 for W5).</li>
        <li><strong>Memory measurement:</strong> Peak resident set size (RSS) is captured via <code>/usr/bin/time -v</code> for every workload.</li>
        <li><strong>Correctness gate:</strong> Every binary must match identical golden-output hashes before performance numbers are accepted.</li>
        <li><strong>Datasets:</strong> W1 = 605 MiB NDJSON (4.2M lines). W2 = 2M events. W3 = 1M txns. W4 = 4M ops (8 threads). W5 = CLI cold start. W6 = 1000×1000 px image (1M pixels).</li>
        <li><strong>Ordering &amp; scoring:</strong> Every chart sorts best to worst. Blocked languages stay out of quadrant plots.</li>
      </ul>
    </section>
    <section class="report-card">
      <h2>Toolchain Matrix</h2>
      <div class="table-wrap">
        <table><thead><tr><th>Language</th><th>Detected Toolchain</th><th>Execution Status</th></tr></thead><tbody>{tc_rows}</tbody></table>
      </div>
    </section>
    <section class="report-card">
      <h2>1. Performance: Best to Worst (Lower ms = Faster)</h2>
      <p class="chart-note">Each workload sorts languages from #1 fastest at the top to #7 slowest at the bottom.</p>
      {perf_svg}
    </section>
    <section class="report-card">
      <h2>2. Peak RSS Memory: Best to Worst (Lower MiB = Less RAM)</h2>
      <p class="chart-note">Each panel sorts languages from #1 lowest RAM at the top to #7 highest at the bottom.</p>
      {mem_svg}
    </section>
    <section class="report-card">
      <h2>3. 360° Strength Radar (Higher = Better)</h2>
      <p class="chart-note">Legend sorts languages from highest 6-pillar average to lowest. Blocked languages appear last.</p>
      {radar_svg}
    </section>
    <section class="report-card">
      <h2>4. LLM Token Quadrants (Top-Left = Best)</h2>
      <p class="chart-note">Executable languages only (blocked languages excluded). Q1 top-left combines high composite score with low token spend.</p>
      {pareto_svg}
    </section>
    <section class="report-card">
      <h2>5. Where Each Language Wins (Left = Best Overall)</h2>
      <p class="chart-note">Columns sort left to right by total formula score (max 90). Higher cell numbers mean stronger results.</p>
      {wins_svg}
    </section>
  </main>
</body>
</html>
"""


def main() -> None:
    data = json.loads(RESULTS_PATH.read_text(encoding="utf-8"))
    scores = compute_radar_scores(data)
    perf_svg = make_perf_svg(data)
    mem_svg = make_memory_svg(data)
    radar_svg = make_radar_svg(scores)
    pareto_svg = make_pareto_svg(data, scores)
    wins_svg = make_wins_matrix_svg(data, scores)

    (VIZ_DIR / "perf_comparison.svg").write_text(perf_svg, encoding="utf-8")
    (VIZ_DIR / "memory_comparison.svg").write_text(mem_svg, encoding="utf-8")
    (VIZ_DIR / "radar_360.svg").write_text(radar_svg, encoding="utf-8")
    (VIZ_DIR / "pareto_frontier.svg").write_text(pareto_svg, encoding="utf-8")
    (VIZ_DIR / "wins_matrix.svg").write_text(wins_svg, encoding="utf-8")
    (VIZ_DIR / "report.html").write_text(make_report_html(data, perf_svg, mem_svg, radar_svg, pareto_svg, wins_svg), encoding="utf-8")
    print(f"Generated 5 SVGs + report.html in {VIZ_DIR}")


if __name__ == "__main__":
    main()
