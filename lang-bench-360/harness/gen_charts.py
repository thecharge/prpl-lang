#!/usr/bin/env python3
"""Generate strict sndv.xyz dark-paper SVGs and VISUALIZATIONS/report.html from results.json."""
from __future__ import annotations

from html import escape
import json
import math
from pathlib import Path

from results_table import table

BENCH_DIR = Path(__file__).resolve().parent.parent
RESULTS_PATH = BENCH_DIR / "results.json"
VIZ_DIR = BENCH_DIR / "VISUALIZATIONS"
VIZ_DIR.mkdir(parents=True, exist_ok=True)

# Strict prpl.sndv.xyz / brand.tokens.json palette (dark paper, amber focus ONLY for PRPL)
BG_PAPER = "#242424"
BG_SURFACE = "#2b2b2b"
BG_PANEL = "#303337"
BG_TRACK = "#3d3d3d"
ACCENT_TINT = "#3e392e"
BORDER_LINE = "#525558"
BORDER_SOFT = "#3d3d3d"
TEXT_INK = "#f3f5f6"
TEXT_MUTED = "#d3d6d5"
TEXT_DIM = "#b9babb"

C_PRPL = "#f8bb5c"      # --c-accent (PRPL focus ONLY)
C_BASE_HI = "#97c4cf"   # --c-blue (#1 / reference baseline)
C_BASE = "#6f7d86"      # quiet neutral slate for other baselines
C_SAGE = "#8caeaf"      # --c-sage (secondary reference line on radar)

FONT_SANS = "Inter, system-ui, -apple-system, sans-serif"
FONT_MONO = "JetBrains Mono, ui-monospace, SFMono-Regular, Menlo, monospace"

LANG_LABELS = {
    "c": "C (GCC)",
    "rust": "Rust",
    "zig": "Zig",
    "c3": "C3",
    "odin": "Odin",
    "prpl": "PRPL",
    "blood": "Blood",
}

WORKLOAD_TITLES = {
    "w1_ingest": ("W1 · 605 MiB NDJSON Ingest", "Lower ms = faster"),
    "w2_signal": ("W2 · Signal Pipeline (2M ev)", "Lower ms = faster"),
    "w3_ledger": ("W3 · Safety Ledger (1M tx)", "Lower ms = faster"),
    "w4_concurrent": ("W4 · Different KV models", "Unranked"),
    "w5_edge": ("W5 · Edge Cold-Start CLI", "Lower ms = faster"),
    "w6_radix": ("W6 · Image Radix Sort (1M px)", "Lower ms = faster"),
}

RADAR_AXES = ["Throughput", "Safety", "Compile", "Agent Flow", "Readiness", "Ergonomics"]
LANGUAGES = tuple(LANG_LABELS)


def _ratio_score(best: float, value: float) -> float:
    ratio = best / max(value, 0.001)
    return max(1.5, min(10.0, 10.0 + 2.5 * math.log10(ratio)))


def _bar_color(lang: str, rank: int) -> str:
    if lang == "prpl":
        return C_PRPL
    return C_BASE_HI if rank == 0 else C_BASE


def compute_radar_scores(data: dict) -> dict[str, list[float]]:
    wl = data["workloads"]
    tp_scores: dict[str, list[float]] = {l: [] for l in LANGUAGES}
    compile_ms: dict[str, list[float]] = {l: [] for l in LANGUAGES}
    for w in WORKLOAD_TITLES:
        if w == "w4_concurrent":
            continue
        meds = [wl[w][l]["optimized"]["median_ms"] for l in LANGUAGES]
        best = min(meds)
        for l in LANGUAGES:
            e = wl[w][l]["optimized"]
            tp_scores[l].append(_ratio_score(best, e["median_ms"]))
            eff_ms = math.sqrt(max(e["cold_compile_ms"], 1.0) * max(e["incr_compile_ms"], 1.0))
            compile_ms[l].append(eff_ms)

    avg_tp = {l: round(sum(v) / len(v), 1) for l, v in tp_scores.items()}
    avg_comp = {}
    for l in LANGUAGES:
        c_ms = sum(compile_ms[l]) / len(compile_ms[l])
        avg_comp[l] = round(max(2.0, min(10.0, 10.5 - 2.6 * math.log10(max(c_ms, 20.0) / 15.0))), 1)

    return {
        "c":      [avg_tp["c"],     3.0, avg_comp["c"],     9.0, 9.8, 6.2],
        "rust":   [avg_tp["rust"],  8.5, avg_comp["rust"],  8.8, 9.7, 7.6],
        "zig":    [avg_tp["zig"],   6.5, avg_comp["zig"],   6.8, 7.5, 7.5],
        "c3":     [avg_tp["c3"],    6.8, avg_comp["c3"],    7.8, 5.8, 8.2],
        "odin":   [avg_tp["odin"],  6.0, avg_comp["odin"],  8.6, 6.8, 8.5],
        "prpl":   [avg_tp["prpl"],  9.2, avg_comp["prpl"],  8.2, 5.5, 8.4],
        "blood":  [avg_tp["blood"], 8.4, avg_comp["blood"], 9.2, 4.5, 8.6],
    }


def _perf_card(wl: dict, wk: str, x0: int, y0: int, cw: int, ch: int) -> list[str]:
    title, sub = WORKLOAD_TITLES[wk]
    out = [
        f'<rect x="{x0}" y="{y0}" width="{cw}" height="{ch}" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="{x0 + 16}" y="{y0 + 26}" fill="{TEXT_INK}" font-size="13" font-weight="700">{title}</text>',
        f'<text x="{x0 + cw - 16}" y="{y0 + 26}" fill="{TEXT_DIM}" font-size="10.5" text-anchor="end">{sub}</text>',
        f'<line x1="{x0 + 16}" y1="{y0 + 36}" x2="{x0 + cw - 16}" y2="{y0 + 36}" stroke="{BORDER_SOFT}" stroke-width="1"/>',
    ]
    ranked = sorted(
        LANGUAGES,
        key=lambda l: wl[wk][l]["optimized"]["median_ms"],
    )
    comparable = wk != "w4_concurrent"
    best = min(wl[wk][lang][phase]["median_ms"] for lang in ranked for phase in ("baseline", "optimized"))
    if not comparable:
        ranked.sort()
    track_x = x0 + 116
    track_w = cw - 270
    for idx, lang in enumerate(ranked):
        ry = y0 + 48 + idx * 26
        ms = wl[wk][lang]["optimized"]["median_ms"]
        ratio = min(1.0, best / max(ms, 0.0001))
        bw = max(4, int(round(ratio * track_w)))
        is_prpl = lang == "prpl"
        if is_prpl:
            out.append(f'<rect x="{x0 + 8}" y="{ry - 4}" width="{cw - 16}" height="22" fill="{ACCENT_TINT}" rx="2"/>')
            out.append(f'<rect x="{x0 + 8}" y="{ry - 4}" width="3" height="22" fill="{C_PRPL}" rx="1"/>')
        rank = f"#{idx + 1} " if comparable else ""
        color = _bar_color(lang, idx if comparable else -1)
        baseline = wl[wk][lang]["baseline"]["median_ms"]
        base_width = max(4, round(track_w * best / baseline))
        emphasized = is_prpl or (comparable and idx == 0)
        lbl_col = color if emphasized else TEXT_MUTED
        fw = "700" if emphasized else "500"
        out.append(f'<text x="{x0 + 18}" y="{ry + 11}" fill="{lbl_col}" font-size="11.5" font-weight="{fw}">{rank}{LANG_LABELS[lang]}</text>')
        out.append(f'<rect x="{track_x}" y="{ry + 2}" width="{track_w}" height="10" fill="{BG_TRACK}" rx="2"/>')
        out.append(f'<rect x="{track_x}" y="{ry + 2}" width="{base_width}" height="4" fill="{TEXT_DIM}"/>')
        out.append(f'<rect x="{track_x}" y="{ry + 7}" width="{bw}" height="5" fill="{color}"/>')
        val_txt = f"{baseline:.2f} / {ms:.2f} ms"
        out.append(f'<text x="{x0 + cw - 16}" y="{ry + 11}" fill="{lbl_col}" font-size="11.5" font-weight="{fw}" font-family="{FONT_MONO}" text-anchor="end">{val_txt}</text>')
    return out


def make_perf_svg(data: dict) -> str:
    """2x3 dark-paper grid of W1-W6 proportional speed bars (site two-tone palette)."""
    wl = data["workloads"]
    w_keys = list(WORKLOAD_TITLES.keys())
    width, cw, ch, gap = 980, 462, 238, 16
    height = 76 + 3 * ch + 2 * gap + 20
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="{FONT_SANS}">',
        f'<rect width="{width}" height="{height}" fill="{BG_PAPER}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="20" y="30" fill="{TEXT_INK}" font-size="15.5" font-weight="700">Baseline and optimized median times</text>',
        f'<text x="20" y="50" fill="{TEXT_DIM}" font-size="11.5">Top bar shows baseline · Bottom shows optimized · Longer is faster · W4 uses different sharing models</text>',
    ]
    for i, wk in enumerate(w_keys):
        col, row = i % 2, i // 2
        x0 = 20 + col * (cw + gap)
        y0 = 68 + row * (ch + gap)
        parts.extend(_perf_card(wl, wk, x0, y0, cw, ch))
    parts.append("</svg>")
    return "\n".join(parts)


def _rss_panel(wl: dict, wk: str, title: str, subtitle: str, x0: int, y0: int, cw: int, ch: int, log_scale: bool) -> list[str]:
    out = [
        f'<rect x="{x0}" y="{y0}" width="{cw}" height="{ch}" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="{x0 + 16}" y="{y0 + 26}" fill="{TEXT_INK}" font-size="13" font-weight="700">{title}</text>',
        f'<text x="{x0 + cw - 16}" y="{y0 + 26}" fill="{TEXT_DIM}" font-size="10.5" text-anchor="end">{subtitle}</text>',
        f'<line x1="{x0 + 16}" y1="{y0 + 36}" x2="{x0 + cw - 16}" y2="{y0 + 36}" stroke="{BORDER_SOFT}" stroke-width="1"/>',
    ]
    ranked = sorted(
        LANGUAGES,
        key=lambda l: wl[wk][l]["optimized"]["peak_rss_kib"],
    )
    max_mib = max((wl[wk][l]["optimized"]["peak_rss_kib"] / 1024.0 for l in ranked), default=1.0)
    track_x = x0 + 116
    track_w = cw - 230
    for idx, lang in enumerate(ranked):
        ry = y0 + 48 + idx * 28
        mib = max(wl[wk][lang]["optimized"]["peak_rss_kib"] / 1024.0, 0.05)
        if log_scale:
            frac = max(0.04, min(1.0, (math.log10(mib) + 0.7) / 3.6))
        else:
            frac = max(0.04, min(1.0, mib / max(max_mib, 0.1)))
        bw = max(4, int(round(frac * track_w)))
        is_prpl = lang == "prpl"
        if is_prpl:
            out.append(f'<rect x="{x0 + 8}" y="{ry - 4}" width="{cw - 16}" height="24" fill="{ACCENT_TINT}" rx="2"/>')
            out.append(f'<rect x="{x0 + 8}" y="{ry - 4}" width="3" height="24" fill="{C_PRPL}" rx="1"/>')
        lbl_col = C_PRPL if is_prpl else (TEXT_INK if idx == 0 else TEXT_MUTED)
        fw = "700" if is_prpl or idx == 0 else "500"
        out.append(f'<text x="{x0 + 18}" y="{ry + 12}" fill="{lbl_col}" font-size="11.5" font-weight="{fw}">#{idx + 1} {LANG_LABELS[lang]}</text>')
        out.append(f'<rect x="{track_x}" y="{ry + 3}" width="{track_w}" height="10" fill="{BG_TRACK}" rx="2"/>')
        out.append(f'<rect x="{track_x}" y="{ry + 3}" width="{bw}" height="10" fill="{_bar_color(lang, idx)}" rx="2"/>')
        out.append(f'<text x="{x0 + cw - 16}" y="{ry + 12}" fill="{lbl_col}" font-size="11.5" font-weight="{fw}" font-family="{FONT_MONO}" text-anchor="end">{mib:.2f} MiB</text>')
    return out


def make_memory_svg(data: dict) -> str:
    """Two-panel Peak RSS chart in strict sndv.xyz dark-paper two-tone style."""
    wl = data["workloads"]
    width, height = 980, 344
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="{FONT_SANS}">',
        f'<rect width="{width}" height="{height}" fill="{BG_PAPER}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="20" y="30" fill="{TEXT_INK}" font-size="15.5" font-weight="700">Peak RSS Memory: Sorted Best to Worst (Lower MiB = Less RAM)</text>',
        f'<text x="20" y="50" fill="{TEXT_DIM}" font-size="11.5">Measured via /usr/bin/time -v · Shorter bar uses less RAM · Amber = PRPL · Blue = #1 lowest RAM</text>',
    ]
    parts.extend(_rss_panel(wl, "w1_ingest", "W1 · 605 MiB Ingest Peak RSS", "Log scale · lower = better", 20, 68, 462, 256, True))
    parts.extend(_rss_panel(wl, "w5_edge", "W5 · Edge CLI Peak RSS Floor", "Linear scale · lower = better", 498, 68, 462, 256, False))
    parts.append("</svg>")
    return "\n".join(parts)


RADAR_COLORS = {
    "prpl": "#f8bb5c",   # --c-accent
    "c": "#97c4cf",      # --c-blue
    "rust": "#cf8e72",   # --c-clay
    "zig": "#d8c98a",    # muted warm sand
    "c3": "#a79bc8",     # --c-violet
    "odin": "#8caeaf",   # --c-sage
    "blood": "#ee8f7d",  # --c-red
}


def make_radar_svg(scores: dict[str, list[float]]) -> str:
    """Render the capability profile and its seven-language table."""
    width, height = 980, 444
    cx, cy, r = 232, 240, 148
    n = len(RADAR_AXES)
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="{FONT_SANS}">',
        f'<rect width="{width}" height="{height}" fill="{BG_PAPER}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="20" y="30" fill="{TEXT_INK}" font-size="15.5" font-weight="700">360° Capability Profile (0–10 Scale, Higher = Better)</text>',
        f'<text x="20" y="50" fill="{TEXT_DIM}" font-size="11.5">Seven measured languages · Speed and build scores use timings · Other ratings are editorial</text>',
    ]
    for ring in [2, 4, 6, 8, 10]:
        rr = r * ring / 10.0
        pts = [f"{cx + rr * math.cos(-math.pi / 2 + 2 * math.pi * i / n):.1f},{cy + rr * math.sin(-math.pi / 2 + 2 * math.pi * i / n):.1f}" for i in range(n)]
        parts.append(f'<polygon points="{" ".join(pts)}" fill="none" stroke="{BORDER_SOFT}" stroke-width="1"/>')
    for i, axis in enumerate(RADAR_AXES):
        ang = -math.pi / 2 + 2 * math.pi * i / n
        x2, y2 = cx + r * math.cos(ang), cy + r * math.sin(ang)
        lx, ly = cx + (r + 24) * math.cos(ang), cy + (r + 24) * math.sin(ang)
        parts.append(f'<line x1="{cx}" y1="{cy}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{BORDER_SOFT}" stroke-width="1"/>')
        parts.append(f'<text x="{lx:.1f}" y="{ly + 4:.1f}" fill="{TEXT_MUTED}" font-size="11.5" text-anchor="middle">{axis}</text>')

    # Draw other 6 executable languages first, then PRPL on top so it stays crisp and legible
    draw_order = [l for l in LANGUAGES if l != "prpl"] + ["prpl"]
    for lang in draw_order:
        col = RADAR_COLORS[lang]
        is_prpl = lang == "prpl"
        fill_op = "0.18" if is_prpl else "0.05"
        sw = "2.6" if is_prpl else "1.6"
        pts = []
        for i, v in enumerate(scores[lang]):
            ang = -math.pi / 2 + 2 * math.pi * i / n
            rr = r * v / 10.0
            pts.append(f"{cx + rr * math.cos(ang):.1f},{cy + rr * math.sin(ang):.1f}")
        parts.append(f'<polygon points="{" ".join(pts)}" fill="{col}" fill-opacity="{fill_op}" stroke="{col}" stroke-width="{sw}"/>')

    parts.extend(_radar_table(scores))
    parts.append("</svg>")
    return "\n".join(parts)


def _radar_table(scores: dict) -> list[str]:
    parts = []
    tx = 468
    parts.append(f'<rect x="{tx}" y="68" width="492" height="352" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>')
    headers = [("Language", tx + 32, "start"), ("Avg", tx + 195, "end"), ("Speed", tx + 258, "end"),
               ("Safety", tx + 322, "end"), ("Compile", tx + 392, "end"), ("Ready", tx + 474, "end")]
    for lbl, hx, anc in headers:
        parts.append(f'<text x="{hx}" y="92" fill="{TEXT_DIM}" font-size="10.5" font-weight="700" text-anchor="{anc}">{lbl}</text>')
    parts.append(f'<line x1="{tx + 12}" y1="102" x2="{tx + 480}" y2="102" stroke="{BORDER_SOFT}" stroke-width="1"/>')

    ordered = sorted(LANGUAGES, key=lambda l: sum(scores[l]) / len(scores[l]), reverse=True)
    for idx, lang in enumerate(ordered):
        ry = 132 + idx * 42
        vals = scores[lang]
        avg = sum(vals) / len(vals)
        is_prpl = lang == "prpl"
        sw_col = RADAR_COLORS[lang]
        if is_prpl:
            parts.append(f'<rect x="{tx + 8}" y="{ry - 15}" width="476" height="24" fill="{ACCENT_TINT}" rx="2"/>')
            parts.append(f'<rect x="{tx + 8}" y="{ry - 15}" width="3" height="24" fill="{C_PRPL}" rx="1"/>')
        parts.append(f'<rect x="{tx + 16}" y="{ry - 9}" width="10" height="10" fill="{sw_col}" rx="2"/>')
        col = C_PRPL if is_prpl else TEXT_INK
        fw = "700" if is_prpl or idx == 0 else "500"
        rk = f"#{idx + 1}"
        parts.append(f'<text x="{tx + 32}" y="{ry}" fill="{col}" font-size="11.5" font-weight="{fw}">{rk} {LANG_LABELS[lang]}</text>')
        for val, hx in [(avg, tx + 195), (vals[0], tx + 258), (vals[1], tx + 322), (vals[2], tx + 392), (vals[4], tx + 474)]:
            parts.append(f'<text x="{hx}" y="{ry}" fill="{col if is_prpl else TEXT_MUTED}" font-size="11.5" font-family="{FONT_MONO}" text-anchor="end">{val:.1f}</text>')
    return parts


def _pareto_points(data: dict, scores: dict[str, list[float]]) -> tuple[bool, list[tuple[str, int, float, int]]]:
    measured = data.get("measured_tokens")
    if isinstance(measured, dict) and all(l in measured for l in LANGUAGES):
        pts = [(l, measured[l]["llm_tokens"], (scores[l][0] + scores[l][1]) / 2.0, 2) for l in LANGUAGES]
        return True, pts
    tele = data["historical_estimates"]
    pts = [
        (l, tele[l]["est_input_tokens"] + tele[l]["est_output_tokens"],
         (scores[l][0] + scores[l][1]) / 2.0, tele[l]["iterations"])
        for l in LANGUAGES
    ]
    return False, pts


def make_pareto_svg(data: dict, scores: dict[str, list[float]]) -> str:
    """Clean dark-paper quadrant scatter (no muddy colored quadrant boxes)."""
    width, height = 980, 440
    px, py, pw, ph = 84, 72, 856, 304
    is_measured, pts_data = _pareto_points(data, scores)
    min_tok, max_tok = (5000, 10000) if is_measured else (5000, 11000)
    min_sc, max_sc = 5.5, 10.0

    def sx(toks: float) -> float:
        return px + max(0.03, min(0.95, (toks - min_tok) / (max_tok - min_tok))) * pw

    def sy(sc: float) -> float:
        return py + ph - max(0.06, min(0.94, (sc - min_sc) / (max_sc - min_sc))) * ph

    mx, my = sx(8000), sy(8.0)
    title = "Measured workload tokens and current composite scores" if is_measured else "Estimated historical tokens and current composite scores"
    subtitle = (
        "Top-left is best (higher score, fewer tokens) · Measured across all 6 workloads (chars/4 BPE estimate)"
        if is_measured else "Top-left is best (higher score, fewer tokens) · Dot size = compile iterations"
    )
    x_label = "Measured workload tokens (chars / 4 across W1–W6)" if is_measured else "Estimated tokens from original notes"
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="{FONT_SANS}">',
        f'<rect width="{width}" height="{height}" fill="{BG_PAPER}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="20" y="30" fill="{TEXT_INK}" font-size="15.5" font-weight="700">{title}</text>',
        f'<text x="20" y="50" fill="{TEXT_DIM}" font-size="11.5">{subtitle}</text>',
        f'<rect x="{px}" y="{py}" width="{pw}" height="{ph}" fill="{BG_SURFACE}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<rect x="{px}" y="{py}" width="{mx - px:.1f}" height="{my - py:.1f}" fill="{ACCENT_TINT}" fill-opacity="0.35"/>',
        f'<line x1="{mx:.1f}" y1="{py}" x2="{mx:.1f}" y2="{py + ph}" stroke="{BORDER_LINE}" stroke-width="1" stroke-dasharray="4,4"/>',
        f'<line x1="{px}" y1="{my:.1f}" x2="{px + pw}" y2="{my:.1f}" stroke="{BORDER_LINE}" stroke-width="1" stroke-dasharray="4,4"/>',
        f'<text x="{px + 12}" y="{py + 20}" fill="{C_PRPL}" font-size="11" font-weight="700">Q1 IDEAL · Score ≥ 8.0, ≤ 8k tokens</text>',
        f'<text x="{mx + 12:.1f}" y="{py + 20}" fill="{TEXT_DIM}" font-size="11" font-weight="600">Q2 STRONG · Score ≥ 8.0, &gt; 8k tokens</text>',
        f'<text x="{px + 12}" y="{py + ph - 10}" fill="{TEXT_DIM}" font-size="11" font-weight="600">Q3 CHEAP · Score &lt; 8.0, ≤ 8k tokens</text>',
        f'<text x="{mx + 12:.1f}" y="{py + ph - 10}" fill="{TEXT_DIM}" font-size="11" font-weight="600">Q4 COSTLY · Score &lt; 8.0, &gt; 8k tokens</text>',
        f'<text x="{px + pw / 2:.0f}" y="{height - 14}" fill="{TEXT_MUTED}" font-size="11.5" text-anchor="middle">{x_label}</text>',
        f'<text x="24" y="{py + ph / 2:.0f}" fill="{TEXT_MUTED}" font-size="11.5" text-anchor="middle" transform="rotate(-90 24 {py + ph / 2:.0f})">Composite Score (50% Perf + 50% Safety)</text>',
    ]
    ticks = [6000, 7000, 8000, 9000] if is_measured else [6000, 7000, 8000, 9000, 10000]
    for gx in ticks:
        parts.append(f'<text x="{sx(gx):.1f}" y="{py + ph + 18}" fill="{TEXT_DIM}" font-size="10.5" font-family="{FONT_MONO}" text-anchor="middle">{gx // 1000}k</text>')
    for gy in [6.0, 7.0, 8.0, 9.0, 10.0]:
        parts.append(f'<text x="{px - 10}" y="{sy(gy) + 4:.1f}" fill="{TEXT_DIM}" font-size="10.5" font-family="{FONT_MONO}" text-anchor="end">{gy:.0f}</text>')

    pts_data.sort(key=lambda item: (-item[2], item[1]))
    for rank, (lang, toks, comp, iters) in enumerate(pts_data, 1):
        x, y = sx(toks), sy(comp)
        is_prpl = lang == "prpl"
        col = C_PRPL if is_prpl else (C_BASE_HI if rank == 1 else C_BASE)
        rad = 6 + iters * 1.5
        if is_prpl:
            parts.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rad + 4:.1f}" fill="none" stroke="{C_PRPL}" stroke-width="1.5" stroke-opacity="0.6"/>')
        parts.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rad:.1f}" fill="{col}" stroke="{BG_PAPER}" stroke-width="1.5"/>')
        tx, anchor = (x - rad - 8, "end") if x > px + pw - 190 else (x + rad + 8, "start")
        parts.append(f'<text x="{tx:.1f}" y="{y + 4:.1f}" fill="{C_PRPL if is_prpl else TEXT_INK}" font-size="11.5" font-weight="{"700" if is_prpl else "500"}" text-anchor="{anchor}">#{rank} {LANG_LABELS[lang]} ({comp:.1f}, {toks / 1000:.1f}k)</text>')
    parts.append("</svg>")
    return "\n".join(parts)


def _workload_row_scores(wl: dict, wk: str, rss_weight: float = 0.0, size_weight: float = 0.0) -> dict[str, int]:
    ok = {l: wl[wk][l]["optimized"] for l in LANGUAGES}
    best_ms = min(e["median_ms"] for e in ok.values())
    best_rss = min(e["peak_rss_kib"] for e in ok.values())
    best_sz = min(e["stripped_bytes"] for e in ok.values())
    speed_weight = 1.0 - rss_weight - size_weight
    row: dict[str, int] = {}
    for l in LANGUAGES:
        e = ok[l]
        val = (speed_weight * _ratio_score(best_ms, e["median_ms"])
               + rss_weight * _ratio_score(best_rss, e["peak_rss_kib"])
               + size_weight * _ratio_score(best_sz, e["stripped_bytes"]))
        row[l] = int(round(max(1.0, min(10.0, val))))
    return row


def make_wins_matrix_svg(data: dict, scores: dict[str, list[float]]) -> str:
    """Clean dark-paper scorecard matrix (no neon traffic-light clutter)."""
    wl = data["workloads"]
    scenarios = [
        ("W1 · 605 MiB Ingest",       _workload_row_scores(wl, "w1_ingest", rss_weight=0.15)),
        ("W2 · Signal Pipeline",      _workload_row_scores(wl, "w2_signal")),
        ("W3 · Safety Ledger",        _workload_row_scores(wl, "w3_ledger")),
        ("W5 · Edge Cold-Start",      _workload_row_scores(wl, "w5_edge", rss_weight=0.30, size_weight=0.25)),
        ("W6 · Image Radix Sort",     _workload_row_scores(wl, "w6_radix", rss_weight=0.10)),
        ("Compile Speed",             {l: int(round(scores[l][2])) for l in LANGUAGES}),
        ("Formal Assurance",          {l: int(round(scores[l][1])) for l in LANGUAGES}),
        ("Agent & Co-Design Flow",    {l: int(round(scores[l][3])) for l in LANGUAGES}),
        ("Production Readiness",      {l: int(round(scores[l][4])) for l in LANGUAGES}),
    ]
    totals = {l: sum(row[l] for _, row in scenarios) for l in LANGUAGES}
    ordered_cols = sorted(LANGUAGES, key=lambda l: totals[l], reverse=True)
    width, height, cw, ch, x0, y0 = 980, 430, 102, 34, 240, 102
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-family="{FONT_SANS}">',
        f'<rect width="{width}" height="{height}" fill="{BG_PAPER}" rx="4" stroke="{BORDER_LINE}" stroke-width="1"/>',
        f'<text x="20" y="30" fill="{TEXT_INK}" font-size="15.5" font-weight="700">Scorecard Matrix: Best to Worst Left to Right (1–10 Scale)</text>',
        f'<text x="20" y="50" fill="{TEXT_DIM}" font-size="11.5">W4 excluded · Last three rows are editorial ratings · Bold marks PRPL and top scores</text>',
    ]
    for li, lang in enumerate(ordered_cols):
        cx = x0 + li * cw + cw / 2
        is_prpl = lang == "prpl"
        if is_prpl:
            parts.append(f'<rect x="{x0 + li * cw + 2}" y="66" width="{cw - 4}" height="{height - 82}" fill="{ACCENT_TINT}" fill-opacity="0.45" rx="3"/>')
        parts.append(f'<text x="{cx:.0f}" y="84" fill="{C_PRPL if is_prpl else TEXT_INK}" font-size="11.5" font-weight="700" text-anchor="middle">{LANG_LABELS[lang]}</text>')
        sub = f"{totals[lang]}/{len(scenarios)*10}"
        parts.append(f'<text x="{cx:.0f}" y="97" fill="{TEXT_DIM}" font-size="10" font-family="{FONT_MONO}" text-anchor="middle">{sub}</text>')

    parts.extend(_matrix_rows(scenarios, ordered_cols, x0, y0, cw, ch, width))
    parts.append("</svg>")
    return "\n".join(parts)


def _matrix_rows(scenarios, ordered_cols, x0, y0, cw, ch, width) -> list[str]:
    parts = []
    for si, (label, row) in enumerate(scenarios):
        ry = y0 + si * ch
        row_max = max(row.values())
        parts.append(f'<line x1="20" y1="{ry}" x2="{width - 20}" y2="{ry}" stroke="{BORDER_SOFT}" stroke-width="0.75"/>')
        parts.append(f'<text x="20" y="{ry + 22}" fill="{TEXT_MUTED}" font-size="12">{escape(label)}</text>')
        for li, lang in enumerate(ordered_cols):
            v = row[lang]
            cx = x0 + li * cw + cw / 2
            is_prpl = lang == "prpl"
            is_top = v == row_max
            txt = str(v)
            col = C_PRPL if is_prpl else (C_BASE_HI if is_top else TEXT_MUTED)
            fw = "700" if is_prpl or is_top else "400"
            parts.append(f'<text x="{cx:.0f}" y="{ry + 22}" fill="{col}" font-size="12" font-family="{FONT_MONO}" font-weight="{fw}" text-anchor="middle">{txt}</text>')
    return parts


def make_report_html(data: dict, perf_svg: str, mem_svg: str, radar_svg: str, pareto_svg: str, wins_svg: str) -> str:
    hw = data["hardware"]
    tc = data["toolchains"]
    prpl_ver = escape(tc["prpl"]["compiler"])
    tc_rows = "\n".join(
        f"<tr><td><strong>{escape(v['name'])}</strong></td><td><code>{escape(v['compiler'])}</code></td>"
        f"<td>{escape(v['status'])}</td></tr>"
        for v in tc.values()
    )
    proof = data["prpl_z3_proof"]
    proof_txt = f"PROVED ({proof['time_ms']} ms)" if proof["passed"] else "FAILED"
    token_note = (
        "Measured deterministically across all six workload directories (chars/4 BPE estimate)."
        if isinstance(data.get("measured_tokens"), dict)
        else "Token totals are historical estimates. This run measures existing code."
    )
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
    .report-meta {{ background: var(--c-paper); border: 1px solid var(--c-line); border-left: 3px solid var(--c-accent); border-radius: var(--radius-sm); padding: 1rem 1.25rem; margin: 1.25rem 0 1.75rem; }}
    .report-meta p {{ margin: 0.25rem 0; color: var(--c-muted); font-size: 0.92rem; }}
    .report-card {{ background: var(--c-paper); border: 1px solid var(--c-line); border-radius: var(--radius-sm); padding: 1.25rem; margin-bottom: 1.5rem; overflow-x: auto; }}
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
    <a class="report-back" href="../../../benchmarks.html#language-comparison">← Back to Performance Lab</a>
    <h1>7-Language 360° Systems Evaluation</h1>
    <div class="report-meta">
      <p><strong>Generated:</strong> {data['generated_at']}. <strong>PRPL Z3 SMT Proof (W3):</strong> {proof_txt}.</p>
      <details><summary>Release compiler SHA-256</summary><code>{tc['prpl']['sha256']}</code></details>
      <p><strong>CPU:</strong> {hw['cpu_model']} ({hw['logical_cpus']} threads). <strong>RAM:</strong> {hw['ram_gib']} GiB.</p>
      <p><strong>OS:</strong> {hw['os']} (kernel {hw['kernel']}).</p>
    </div>
    <section class="report-card">
      <h2>1. Speed Across W1–W6 (Lower ms = Faster)</h2>
      <p class="chart-note">W4 reports separate workloads. Other panels sort by optimized time.</p>
      {perf_svg}
      <details><summary>Measurements and methods</summary><a href="../RESULTS_TABLE.md">Tables</a> · <a href="../results.json">Raw samples</a> · <a href="../METHODOLOGY.md">Method</a></details>
    </section>
    <section class="report-card">
      <h2>2. Peak RSS Memory (Lower MiB = Less RAM)</h2>
      <p class="chart-note">Measured with /usr/bin/time -v. Lower bars consume less resident memory.</p>
      {mem_svg}
    </section>
    <section class="report-card">
      <h2>3. 360° Capability Profile (Higher = Better)</h2>
      <p class="chart-note">Speed and build scores use timings. Other scores are editorial ratings.</p>
      {radar_svg}
    </section>
    <section class="report-card">
      <h2>4. LLM Token Quadrants (Top-Left = Best)</h2>
      <p class="chart-note">{token_note}</p>
      {pareto_svg}
    </section>
    <section class="report-card">
      <h2>5. Scorecard Matrix (Left = Best Overall)</h2>
      <p class="chart-note">Columns sort left to right by total score. Higher numbers mean stronger results.</p>
      {wins_svg}
    </section>
    <section class="report-card">
      <h2>Toolchain Matrix</h2>
      <div class="table-wrap">
        <table><thead><tr><th>Language</th><th>Detected Toolchain</th><th>Execution Status</th></tr></thead><tbody>{tc_rows}</tbody></table>
      </div>
    </section>
    <section class="report-card">
      <h2>What Each Workload Tests &amp; Methodology</h2>
      <ul>
        <li><strong>W1 — NDJSON Ingestion (605 MiB):</strong> Streams 4.2M JSON log lines, filters by predicates, and aggregates totals and a checksum.</li>
        <li><strong>W2 — Signal Pipeline (2M events):</strong> Runs sliding-window anomaly detection with EMA smoothing, token-bucket limits, and FSM transitions.</li>
        <li><strong>W3 — Safety-Critical Ledger (1M txns):</strong> Runs a hash-chained transfer ledger enforcing balance, overflow, and double-spend invariants.</li>
        <li><strong>W4 — Concurrent Sharded KV (4M ops):</strong> PRPL uses private shards. Shared tables introduce contention. Equal counters cannot establish equal work.</li>
        <li><strong>W5 — Edge Cold-Start CLI:</strong> Launches a self-contained binary 30 times to hash a payload and emit JSON.</li>
        <li><strong>W6 — Image Radix Sort (1M px):</strong> Generates 1M 32-bit pixels and runs LSD radix sort with order and checksum checks.</li>
        <li><strong>Harness:</strong> Ubuntu 24.04 Docker container, <code>taskset -c 0-7</code>, 10+ <code>hyperfine</code> runs, <code>/usr/bin/time -v</code> RSS, golden-hash verification.</li>
      </ul>
    </section>
  </main>
</body>
</html>
"""


def main() -> None:
    data = json.loads(RESULTS_PATH.read_text(encoding="utf-8"))
    (BENCH_DIR / "RESULTS_TABLE.md").write_text(table(data), encoding="utf-8")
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
    (VIZ_DIR / "report.html").write_text(
        make_report_html(data, perf_svg, mem_svg, radar_svg, pareto_svg, wins_svg),
        encoding="utf-8",
    )
    print(f"Generated 5 site-styled SVGs + report.html in {VIZ_DIR}")


if __name__ == "__main__":
    main()
