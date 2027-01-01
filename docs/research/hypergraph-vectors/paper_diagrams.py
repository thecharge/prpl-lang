#!/usr/bin/env python3
"""Publication-grade offline inline SVG diagrams and data charts for HyperVec."""

from __future__ import annotations

import html


def _wrap_figure(svg: str, caption: str, css_class: str = "diagram-card") -> str:
    return (
        f'<figure class="{css_class}">\n'
        f"{svg}\n"
        f"<figcaption>{html.escape(caption)}</figcaption>\n"
        "</figure>"
    )


def _box(
    x: float,
    y: float,
    w: float,
    h: float,
    title: str,
    subtitle: str,
    fill: str,
    stroke: str,
    title_color: str = "#0f172a",
    sub_color: str = "#475569",
) -> str:
    cx = x + w / 2
    ty = y + (h / 2 - 5 if subtitle else h / 2 + 4)
    sub_el = (
        f'<text x="{cx:.1f}" y="{y + h / 2 + 12:.1f}" text-anchor="middle" '
        f'font-size="9.5" fill="{sub_color}">{html.escape(subtitle)}</text>'
        if subtitle
        else ""
    )
    return (
        f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="6" '
        f'fill="{fill}" stroke="{stroke}" stroke-width="1.4"/>'
        f'<text x="{cx:.1f}" y="{ty:.1f}" text-anchor="middle" font-size="11" '
        f'font-weight="600" fill="{title_color}">{html.escape(title)}</text>'
        f"{sub_el}"
    )


def _arrow(x1: float, y1: float, x2: float, y2: float, dashed: bool = False, color: str = "#475569") -> str:
    dash = ' stroke-dasharray="5,4"' if dashed else ""
    marker = "url(#arrow-red)" if color == "#991b1b" else "url(#arrow-slate)"
    return (
        f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" '
        f'stroke="{color}" stroke-width="1.5"{dash} marker-end="{marker}"/>'
    )


def _arrow_defs() -> str:
    return (
        "<defs>"
        '<marker id="arrow-slate" viewBox="0 0 10 10" refX="9" refY="5" '
        'markerWidth="6" markerHeight="6" orient="auto-start-reverse">'
        '<path d="M 0 1 L 10 5 L 0 9 z" fill="#475569"/></marker>'
        '<marker id="arrow-red" viewBox="0 0 10 10" refX="9" refY="5" '
        'markerWidth="6" markerHeight="6" orient="auto-start-reverse">'
        '<path d="M 0 1 L 10 5 L 0 9 z" fill="#991b1b"/></marker>'
        "</defs>"
    )


def svg_architecture() -> str:
    """Diagram 5.1: Unified AST + Vector Hypergraph Architecture."""
    parts = [
        '<svg viewBox="0 0 740 435" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        _arrow_defs(),
        '<rect x="14" y="138" width="340" height="284" rx="8" fill="#f8fafc" stroke="#cbd5e1" stroke-dasharray="4,3"/>',
        '<text x="26" y="156" font-size="9.5" font-weight="700" fill="#1e3a5f">EXACT HYPERGRAPH TRACK (PROVES &amp; BLOCKS)</text>',
        '<rect x="386" y="138" width="340" height="284" rx="8" fill="#f0fdfa" stroke="#99f6e4" stroke-dasharray="4,3"/>',
        '<text x="398" y="156" font-size="9.5" font-weight="700" fill="#0f766e">SQ8 VECTOR TRACK (RANKS &amp; TRIAGES)</text>',
        _box(160, 10, 420, 44, "Source Tree (Rust, C11, PRPL, JS, Python, Cargo.lock)", "3,246 scanned files in v1.0.3 (3,191 in v1.0.0 baseline)", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _box(160, 74, 420, 44, "Incremental Delta Walker & AST / Metrics Indexer", "file_sha delta check (350 ms v1.0.0) + prpl_syntax / Cargo", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _box(32, 168, 304, 52, "3-Table UUIDv7 SQLite Hypergraph", "nodes, edges, incidence (107,278 nodes; 108,577 edges)", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(32, 246, 304, 52, "Exact SQLite Recursive CTEs", "idx:dep closure, loop_leak, STRIDE, C11 sinks", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(32, 338, 304, 62, "Fail-Closed Quality & Security Gate", "Blocks CI on exact faults (Score 2.5 - 3.5)", "#fef2f2", "#991b1b", "#991b1b", "#7f1d1d"),
        _box(404, 168, 304, 52, "Deterministic 64-Dim Feature + SQ8 Quantizer", "AST 3-grams + Metrics + Risk -> int8 in [-127, 127]", "#ffffff", "#0f766e", "#115e59"),
        _box(404, 246, 304, 52, "node_vectors Sidecar & SQ8 Top-K Retriever", "16,783 fns v1.0.3 (1.11 MiB / <0.15 ms v1.0.0)", "#ffffff", "#0f766e", "#115e59"),
        _box(404, 338, 304, 62, "Clone, Mutation & Defect Triage", "Ranks candidates only (Score 1.0 - 2.0)", "#fffbeb", "#b45309", "#92400e", "#78350f"),
        _arrow(370, 54, 370, 72),
        '<path d="M 370 118 V 128 H 184 V 166" fill="none" stroke="#475569" stroke-width="1.5" marker-end="url(#arrow-slate)"/>',
        '<path d="M 370 118 V 128 H 556 V 166" fill="none" stroke="#475569" stroke-width="1.5" marker-end="url(#arrow-slate)"/>',
        _arrow(184, 220, 184, 244),
        _arrow(184, 298, 184, 336),
        _arrow(556, 220, 556, 244),
        _arrow(556, 298, 556, 336),
        _arrow(404, 369, 338, 369, dashed=True, color="#991b1b"),
        '<text x="370" y="357" text-anchor="middle" font-size="8.5" font-weight="600" fill="#991b1b">Escalates</text>',
        '<text x="370" y="384" text-anchor="middle" font-size="8.5" fill="#991b1b">Candidates Only</text>',
        "</svg>",
    ]
    return _wrap_figure("\n".join(parts), "Figure 1: Unified AST + SQ8 Vector Hypergraph architecture separating exact gates from heuristic triage.")


def _er_table(x: float, y: float, w: float, title: str, header_bg: str, rows: list[tuple[str, str, str]]) -> str:
    row_h = 22
    h = 28 + len(rows) * row_h + 6
    out = [
        f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="6" fill="#ffffff" stroke="{header_bg}" stroke-width="1.4"/>',
        f'<path d="M {x+6} {y} H {x+w-6} Q {x+w} {y} {x+w} {y+6} V {y+28} H {x} V {y+6} Q {x} {y} {x+6} {y} Z" fill="{header_bg}"/>',
        f'<text x="{x + 12}" y="{y + 18}" font-size="11" font-weight="700" fill="#ffffff">{html.escape(title)}</text>',
    ]
    for idx, (col, typ, note) in enumerate(rows):
        ry = y + 28 + idx * row_h
        if idx > 0:
            out.append(f'<line x1="{x}" y1="{ry}" x2="{x+w}" y2="{ry}" stroke="#e2e8f0" stroke-width="1"/>')
        out.append(f'<text x="{x+10}" y="{ry+15}" font-size="10" font-weight="600" fill="#0f172a">{html.escape(col)}</text>')
        out.append(f'<text x="{x+102}" y="{ry+15}" font-size="9.5" fill="#1d4ed8">{html.escape(typ)}</text>')
        out.append(f'<text x="{x+164}" y="{ry+15}" font-size="9" fill="#475569">{html.escape(note)}</text>')
    return "\n".join(out)


def svg_er_schema() -> str:
    """Diagram 5.2: 3-Table Hypergraph + Optional SQ8 Vector Sidecar Schema."""
    parts = [
        '<svg viewBox="0 0 740 305" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        _arrow_defs(),
        _er_table(16, 16, 326, "NODES (UUIDv7 Entities)", "#1e3a5f", [
            ("id", "TEXT PK", "UUIDv7 node identifier"),
            ("key", "BLOB UK", "file:, fn:, crate:, mut_id:"),
        ]),
        _er_table(16, 146, 326, "EDGES (Weighted Hyperedges)", "#1e3a5f", [
            ("id", "TEXT PK", "UUIDv7 edge identifier"),
            ("samples", "INTEGER", "Count or CC weight"),
            ("total_ns", "INTEGER", "Measured duration (ns)"),
        ]),
        _er_table(398, 16, 326, "INCIDENCE (Ordered Tuples)", "#334e68", [
            ("edge_id", "TEXT PK", "FK -> EDGES.id"),
            ("position", "INT PK", "0 = kind, 1..k = args"),
            ("node_id", "TEXT FK", "Indexed -> NODES.id"),
        ]),
        _er_table(398, 146, 326, "NODE_VECTORS (Optional 1:1 SQ8)", "#0f766e", [
            ("node_id", "TEXT PK", "FK -> NODES.id (cascade)"),
            ("vec_kind", "TEXT", "fn_struct_v1 | mut_site_v1"),
            ("dim", "INTEGER", "64 (default) or 128"),
            ("qvec", "BLOB", "Packed int8[dim] SQ8 bytes"),
            ("body_t2_hash", "TEXT", "Type-2 alpha SHA-256"),
        ]),
        _arrow(342, 52, 396, 52),
        '<text x="369" y="45" text-anchor="middle" font-size="9" font-weight="600" fill="#1e3a5f">1 : N</text>',
        '<path d="M 342 184 L 370 184 L 370 84 L 396 84" fill="none" stroke="#475569" stroke-width="1.5" marker-end="url(#arrow-slate)"/>',
        '<rect x="355" y="132" width="28" height="14" rx="3" fill="#ffffff"/>',
        '<text x="369" y="142" text-anchor="middle" font-size="9" font-weight="600" fill="#334e68">1 : N</text>',
        '<path d="M 179 94 L 179 124 L 560 124 L 560 144" fill="none" stroke="#0f766e" stroke-width="1.5" stroke-dasharray="5,3" marker-end="url(#arrow-slate)"/>',
        '<rect x="198" y="114" width="246" height="16" rx="3" fill="#ffffff"/>',
        '<text x="321" y="125" text-anchor="middle" font-size="9" font-weight="600" fill="#0f766e">Optional 1 : 0..1 SQ8 Sidecar (Zero Schema Break)</text>',
        "</svg>",
    ]
    return _wrap_figure("\n".join(parts), "Figure 2: 3-table UUIDv7 SQLite hypergraph schema with optional 1:1 SQ8 node_vectors sidecar.")


def svg_pipeline() -> str:
    """Diagram 5.3: Six-Pillar Traversal & Fail-Closed Falsification Pipeline."""
    parts = [
        '<svg viewBox="0 0 740 248" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        _arrow_defs(),
        _box(12, 92, 128, 56, "Changed File", "PR Diff / Local Edit", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _box(170, 22, 166, 54, "Exact idx:dep Closure", "Recursive CTE (Proof 02)", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(366, 22, 184, 54, "Exact Verification Gates", "Type Check, loop_leak, STRIDE, Z3", "#fef2f2", "#991b1b", "#991b1b", "#7f1d1d"),
        _box(580, 22, 148, 54, "Merge / Release", "Fail-Closed Verdict", "#991b1b", "#7f1d1d", "#ffffff", "#fecaca"),
        _box(170, 152, 166, 54, "SQ8 Vector Top-K", "64-dim int8 (Proof 01)", "#f0fdfa", "#0f766e", "#115e59"),
        _box(366, 108, 184, 34, "Clone & Drift Report (H1, H4)", "", "#fffbeb", "#b45309", "#92400e"),
        _box(366, 150, 184, 34, "Mutant Priority Queue (H5)", "", "#fffbeb", "#b45309", "#92400e"),
        _box(366, 192, 184, 34, "Risky C11/Loop Triage (H3, H6)", "", "#fffbeb", "#b45309", "#92400e"),
        '<path d="M 140 108 L 154 108 L 154 49 L 168 49" fill="none" stroke="#475569" stroke-width="1.5" marker-end="url(#arrow-slate)"/>',
        '<path d="M 140 132 L 154 132 L 154 179 L 168 179" fill="none" stroke="#475569" stroke-width="1.5" marker-end="url(#arrow-slate)"/>',
        _arrow(336, 49, 364, 49),
        _arrow(550, 49, 578, 49, color="#991b1b"),
        '<path d="M 336 179 L 350 179 L 350 125 L 364 125" fill="none" stroke="#475569" stroke-width="1.4" marker-end="url(#arrow-slate)"/>',
        _arrow(336, 179, 364, 167),
        '<path d="M 336 179 L 350 179 L 350 209 L 364 209" fill="none" stroke="#475569" stroke-width="1.4" marker-end="url(#arrow-slate)"/>',
        '<path d="M 550 209 L 654 209 L 654 102 L 458 102 L 458 78" fill="none" stroke="#991b1b" stroke-width="1.4" stroke-dasharray="5,3" marker-end="url(#arrow-red)"/>',
        '<text x="580" y="96" text-anchor="middle" font-size="8.8" font-weight="600" fill="#991b1b">Never Suppresses Exact Faults (Proof 03)</text>',
        "</svg>",
    ]
    return _wrap_figure("\n".join(parts), "Figure 3: Six-pillar traversal pipeline enforcing fail-closed dominance of exact gates over vector triage.")


def svg_ram_footprint() -> str:
    """Chart 4 (Section 5.4): Vector RAM Footprint f32 vs SQ8 Across Repository Scales."""
    data = [
        ("Fns d=64\n(16.2K)", 4.21, 1.11),
        ("Fns d=128\n(16.2K)", 8.17, 2.10),
        ("MutSites d=64\n(42.2K)", 10.95, 2.90),
        ("AllNodes d=64\n(61.2K)", 15.87, 4.20),
        ("AllNodes d=128\n(61.2K)", 30.80, 7.93),
    ]
    x0, y0, chart_w, chart_h, y_max = 62, 224, 646, 168, 35.0
    parts = [
        '<svg viewBox="0 0 740 282" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Vector RAM Footprint in MiB: f32 vs SQ8 (v1.0.0 Baseline Scales)</text>',
        '<rect x="498" y="34" width="12" height="10" rx="2" fill="#94a3b8"/>',
        '<text x="515" y="43" font-size="10" fill="#334155">f32 (4 B/dim)</text>',
        '<rect x="598" y="34" width="12" height="10" rx="2" fill="#0f766e"/>',
        '<text x="615" y="43" font-size="10" fill="#0f766e" font-weight="600">SQ8 (1 B/dim, 3.8x less)</text>',
    ]
    for tick in range(0, 36, 5):
        gy = y0 - (tick / y_max) * chart_h
        parts.append(f'<line x1="{x0}" y1="{gy:.1f}" x2="{x0+chart_w}" y2="{gy:.1f}" stroke="#e2e8f0" stroke-width="1"/>')
        parts.append(f'<text x="{x0-8}" y="{gy+3.5:.1f}" text-anchor="end" font-size="9.5" fill="#64748b">{tick}</text>')
    parts.append(f'<line x1="{x0}" y1="{y0}" x2="{x0+chart_w}" y2="{y0}" stroke="#475569" stroke-width="1.2"/>')
    parts.append(f'<text x="18" y="{y0 - chart_h/2:.1f}" transform="rotate(-90 18 {y0 - chart_h/2:.1f})" text-anchor="middle" font-size="10" fill="#475569">Memory (MiB)</text>')
    group_w = chart_w / len(data)
    for idx, (label, v_f32, v_sq8) in enumerate(data):
        gx = x0 + idx * group_w + 22
        h1 = (v_f32 / y_max) * chart_h
        h2 = (v_sq8 / y_max) * chart_h
        parts.append(f'<rect x="{gx:.1f}" y="{y0-h1:.1f}" width="36" height="{h1:.1f}" rx="3" fill="#94a3b8"/>')
        parts.append(f'<text x="{gx+18:.1f}" y="{y0-h1-4:.1f}" text-anchor="middle" font-size="9" fill="#475569">{v_f32:.2f}</text>')
        parts.append(f'<rect x="{gx+42:.1f}" y="{y0-h2:.1f}" width="36" height="{h2:.1f}" rx="3" fill="#0f766e"/>')
        parts.append(f'<text x="{gx+60:.1f}" y="{y0-h2-4:.1f}" text-anchor="middle" font-size="9" font-weight="700" fill="#0f766e">{v_sq8:.2f}</text>')
        l1, l2 = label.split("\n")
        parts.append(f'<text x="{gx+39:.1f}" y="{y0+16}" text-anchor="middle" font-size="9.5" font-weight="600" fill="#1e293b">{html.escape(l1)}</text>')
        parts.append(f'<text x="{gx+39:.1f}" y="{y0+29}" text-anchor="middle" font-size="9" fill="#64748b">{html.escape(l2)}</text>')
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Figure 4: Vector RAM footprint across PRPL v1.0.0 baseline scales (f32 vs SQ8).", "chart-card")


def svg_sq8_error_chart() -> str:
    """Chart 1: SQ8 Quantization Inner-Product Error vs Theoretical Bound (d = 64)."""
    bars = [
        ("Empirical Mean Error (d=64, 94,830 pairs)", 0.0026, "#0f766e", "0.0026"),
        ("Empirical Max Error (d=64, 94,830 pairs)", 0.0171, "#0284c7", "0.0171 (3.75x below bound)"),
        ("Proved Z3 Upper Bound (d=64, Proof 01)", 0.0640, "#b45309", "0.0640 (exact worst case)"),
        ("Proved Z3 Upper Bound (d=128, Proof 01)", 0.0911, "#64748b", "0.0911 (reference)"),
    ]
    x0, bar_w, max_v = 248, 355, 0.10
    parts = [
        '<svg viewBox="0 0 740 232" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Chart 1: SQ8 Inner-Product Error vs Proved Z3 Bound (d = 64)</text>',
        '<text x="370" y="38" text-anchor="middle" font-size="9.5" fill="#475569">Measured over 94,830 Rust function pairs in prpl-lang against Proof 01 theoretical ceiling</text>',
    ]
    for step in range(0, 6):
        val = step * 0.02
        gx = x0 + (val / max_v) * bar_w
        parts.append(f'<line x1="{gx:.1f}" y1="54" x2="{gx:.1f}" y2="196" stroke="#e2e8f0" stroke-width="1"/>')
        parts.append(f'<text x="{gx:.1f}" y="212" text-anchor="middle" font-size="9.5" fill="#64748b">{val:.2f}</text>')
    for idx, (label, val, color, tag) in enumerate(bars):
        by = 62 + idx * 33
        bw = max(6.0, (val / max_v) * bar_w)
        parts.append(f'<text x="{x0-10}" y="{by+15}" text-anchor="end" font-size="10" fill="#1e293b">{html.escape(label)}</text>')
        parts.append(f'<rect x="{x0}" y="{by}" width="{bw:.1f}" height="22" rx="4" fill="{color}"/>')
        parts.append(f'<text x="{x0+bw+7:.1f}" y="{by+15}" font-size="9.8" font-weight="600" fill="{color}">{html.escape(tag)}</text>')
    bx = x0 + (0.064 / max_v) * bar_w
    parts.append(f'<line x1="{bx:.1f}" y1="52" x2="{bx:.1f}" y2="198" stroke="#991b1b" stroke-width="1.3" stroke-dasharray="4,3"/>')
    parts.append(f'<line x1="{x0}" y1="54" x2="{x0}" y2="196" stroke="#475569" stroke-width="1.2"/>')
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Chart 1: Empirical SQ8 inner-product error (0.0171 max) remains 3.75x tighter than the Z3-proved 0.064 bound.", "chart-card")


def svg_triage_separation_chart() -> str:
    """Chart 2: Fail-Closed Triage Priority Separation (Proof 03)."""
    x0, scale_w = 60, 620
    to_x = lambda v: x0 + (v / 4.0) * scale_w
    parts = [
        '<svg viewBox="0 0 740 220" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Chart 2: Fail-Closed Triage Priority Separation (Proof 03)</text>',
        '<text x="370" y="38" text-anchor="middle" font-size="9.5" fill="#475569">Exact verification faults [2.5, 3.5] strictly dominate vector triage alerts [1.0, 2.0] with a 0.50 gap</text>',
        f'<rect x="{to_x(1.0):.1f}" y="68" width="{to_x(2.0)-to_x(1.0):.1f}" height="64" rx="6" fill="#fef3c7" stroke="#d97706" stroke-width="1.6"/>',
        f'<text x="{to_x(1.5):.1f}" y="94" text-anchor="middle" font-size="11" font-weight="700" fill="#92400e">vector_triage</text>',
        f'<text x="{to_x(1.5):.1f}" y="110" text-anchor="middle" font-size="9.5" fill="#78350f">Band [1.0, 2.0]</text>',
        f'<text x="{to_x(1.5):.1f}" y="124" text-anchor="middle" font-size="8.8" fill="#78350f">Clones, drift, risky C11 rank</text>',
        f'<rect x="{to_x(2.0):.1f}" y="68" width="{to_x(2.5)-to_x(2.0):.1f}" height="64" fill="#f1f5f9" stroke="#94a3b8" stroke-dasharray="4,3"/>',
        f'<text x="{to_x(2.25):.1f}" y="96" text-anchor="middle" font-size="9.5" font-weight="700" fill="#475569">GAP</text>',
        f'<text x="{to_x(2.25):.1f}" y="111" text-anchor="middle" font-size="9" fill="#475569">0.50</text>',
        f'<text x="{to_x(2.25):.1f}" y="124" text-anchor="middle" font-size="8.2" fill="#64748b">Unreachable</text>',
        f'<rect x="{to_x(2.5):.1f}" y="68" width="{to_x(3.5)-to_x(2.5):.1f}" height="64" rx="6" fill="#fee2e2" stroke="#991b1b" stroke-width="1.6"/>',
        f'<text x="{to_x(3.0):.1f}" y="94" text-anchor="middle" font-size="11" font-weight="700" fill="#991b1b">exact_gate (BLOCKS CI)</text>',
        f'<text x="{to_x(3.0):.1f}" y="110" text-anchor="middle" font-size="9.5" fill="#7f1d1d">Band [2.5, 3.5]</text>',
        f'<text x="{to_x(3.0):.1f}" y="124" text-anchor="middle" font-size="8.8" fill="#7f1d1d">loop_leak, STRIDE, type/Z3</text>',
        f'<line x1="{x0}" y1="158" x2="{x0+scale_w}" y2="158" stroke="#334155" stroke-width="1.5"/>',
    ]
    for i in range(9):
        val = i * 0.5
        tx = to_x(val)
        parts.append(f'<line x1="{tx:.1f}" y1="153" x2="{tx:.1f}" y2="163" stroke="#334155" stroke-width="1.2"/>')
        parts.append(f'<text x="{tx:.1f}" y="178" text-anchor="middle" font-size="9.5" fill="#475569">{val:.1f}</text>')
    parts.append(f'<text x="{x0 + scale_w/2:.1f}" y="198" text-anchor="middle" font-size="10" font-weight="600" fill="#1e293b">Triage Priority Score (Proof 03: min(exact_gate) = 2.5 &gt; 2.0 = max(vector_triage))</text>')
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Chart 2: Strict priority separation verified by Z3 Proof 03 guarantees fail-closed blocking.", "chart-card")


def svg_c11_sinks_chart() -> str:
    """Chart 3: Live Supply-Chain C11 Boundary Sink Distribution."""
    rows = [
        ("file_window.c", 16),
        ("std_db.c", 15),
        ("http_client.c", 12),
        ("std_sort.c", 12),
        ("rt_core.c", 11),
        ("std_crypto.c", 11),
        ("bpe_model.c", 10),
        ("promote.c", 10),
    ]
    x0, bar_w, max_v = 138, 520, 18
    parts = [
        '<svg viewBox="0 0 740 278" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Chart 3: Live Supply-Chain C11 Boundary Sink Distribution</text>',
        '<text x="370" y="38" text-anchor="middle" font-size="9.5" fill="#475569">Top 8 of 103 indexed C11 sink files (97 of 430 total idx:c11_sink edges)</text>',
    ]
    for tick in range(0, 19, 3):
        gx = x0 + (tick / max_v) * bar_w
        parts.append(f'<line x1="{gx:.1f}" y1="50" x2="{gx:.1f}" y2="246" stroke="#e2e8f0" stroke-width="1"/>')
        parts.append(f'<text x="{gx:.1f}" y="262" text-anchor="middle" font-size="9.5" fill="#64748b">{tick}</text>')
    for idx, (fname, count) in enumerate(rows):
        by = 56 + idx * 23.5
        bw = (count / max_v) * bar_w
        color = "#991b1b" if count >= 15 else ("#1d4ed8" if count >= 12 else "#0f766e")
        parts.append(f'<text x="{x0-10}" y="{by+13:.1f}" text-anchor="end" font-size="10" font-family="monospace" fill="#1e293b">{html.escape(fname)}</text>')
        parts.append(f'<rect x="{x0}" y="{by:.1f}" width="{bw:.1f}" height="17" rx="3" fill="{color}"/>')
        parts.append(f'<text x="{x0+bw+7:.1f}" y="{by+12.5:.1f}" font-size="9.8" font-weight="700" fill="{color}">{count} sinks</text>')
    parts.append(f'<line x1="{x0}" y1="50" x2="{x0}" y2="246" stroke="#475569" stroke-width="1.2"/>')
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Chart 3: Concentration of C11 boundary sinks across the top eight runtime files in prpl-lang.", "chart-card")


def svg_hgnn_fuzz_loop() -> str:
    """Diagram 5: Closed-Loop HGNN Diffusion & Guided Fuzzer Architecture."""
    parts = [
        '<svg viewBox="0 0 740 278" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        _arrow_defs(),
        '<rect x="12" y="10" width="716" height="256" rx="8" fill="#f8fafc" stroke="#cbd5e1" stroke-dasharray="4,3"/>',
        '<text x="24" y="28" font-size="9.5" font-weight="700" fill="#1e3a5f">CLOSED-LOOP HGNN DIFFUSION + DIRECTED GREYBOX FUZZING (PROOFS 05 &amp; 06)</text>',
        _box(26, 44, 198, 56, "Static + Dynamic Hypergraph", "idx:branch (obs:unobserved, w=0)", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(262, 44, 216, 56, "HGNN Laplacian Diffusion", "X^(k+1) = (1-a)X^(0) + a P X^(k)", "#f0fdfa", "#0f766e", "#115e59"),
        _box(516, 44, 198, 56, "High-Risk Cold-Edge Ranker", "Centrality + Diffused Risk + SQ8", "#fffbeb", "#b45309", "#92400e"),
        _box(516, 146, 198, 56, "Auto Fuzz Target Generator", "Targets top unobserved edges", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _box(262, 146, 216, 56, "Fuzz Runner & Trace Ingest", "Emits run:fuzz_trace (w: 0 -> obs)", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _box(26, 146, 198, 56, "Fail-Closed Crash Gate", "Crashes / exact faults [2.5, 3.5]", "#fef2f2", "#991b1b", "#991b1b", "#7f1d1d"),
        _arrow(224, 72, 260, 72),
        _arrow(478, 72, 514, 72),
        _arrow(615, 100, 615, 144),
        _arrow(516, 174, 480, 174),
        _arrow(262, 174, 226, 174, color="#991b1b"),
        '<path d="M 370 202 V 238 H 18 V 72 H 24" fill="none" stroke="#0f766e" stroke-width="1.6" stroke-dasharray="5,3" marker-end="url(#arrow-slate)"/>',
        '<rect x="118" y="228" width="234" height="18" rx="3" fill="#f8fafc"/>',
        '<text x="235" y="240" text-anchor="middle" font-size="9" font-weight="600" fill="#0f766e">Update weights &amp; re-run diffusion (M_after &lt; M_before)</text>',
        '<text x="244" y="166" text-anchor="middle" font-size="8.2" font-weight="700" fill="#991b1b">Crash</text>',
        "</svg>",
    ]
    return _wrap_figure("\n".join(parts), "Figure 5: Closed-loop HGNN risk diffusion and directed fuzzer trace ingestion (Proofs 05 and 06).")


def svg_temporal_causal() -> str:
    """Diagram 6: Temporal Hypergraph Drift (H_{t-1} -> H_t) & Causal Edge-Cut Sensitivity."""
    parts = [
        '<svg viewBox="0 0 740 264" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        _arrow_defs(),
        '<rect x="12" y="10" width="352" height="244" rx="8" fill="#f8fafc" stroke="#cbd5e1"/>',
        '<text x="24" y="28" font-size="9.5" font-weight="700" fill="#1e3a5f">TEMPORAL DRIFT: H(t-1) -&gt; H(t) (PROOF 07)</text>',
        _box(26, 42, 144, 48, "Snapshot H(t-1)", "Commit t-1 graph + SQ8", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(206, 42, 144, 48, "Snapshot H(t)", "Commit t graph + SQ8", "#eff6ff", "#1d4ed8", "#1e3a8a"),
        _arrow(170, 66, 204, 66),
        _box(26, 114, 324, 52, "Exact Hypergraph Edit Distance (HED)", "|V(t-1) Δ V(t)| + |E(t-1) Δ E(t)| (Metric Axioms)", "#ffffff", "#0f766e", "#115e59"),
        _box(26, 184, 324, 52, "Per-Function SQ8 Vector Drift", "Delta_v(t) = 1 - cos_SQ8(q(t-1), q(t)) in [0, 2]", "#fffbeb", "#b45309", "#92400e"),
        _arrow(98, 90, 98, 112),
        _arrow(278, 90, 278, 112),
        _arrow(188, 166, 188, 182),
        '<rect x="376" y="10" width="352" height="244" rx="8" fill="#fef2f2" stroke="#fecaca"/>',
        '<text x="388" y="28" font-size="9.5" font-weight="700" fill="#991b1b">CAUSAL EDGE-CUT: do(cut(e)) (PROOF 08)</text>',
        _box(390, 42, 144, 48, "Baseline Reach(H)", "All paths to C11/dep sinks", "#ffffff", "#1e3a5f", "#1e3a5f"),
        _box(570, 42, 144, 48, "Intervened H \\ {e}", "Remove edge e: do(cut(e))", "#ffffff", "#991b1b", "#991b1b"),
        _arrow(534, 66, 568, 66, dashed=True, color="#991b1b"),
        _box(390, 114, 324, 52, "Counterfactual Sensitivity Score S(e)", "(|Reach(H)| - |Reach(H\\{e})|) / |Reach(H)| in [0, 1]", "#ffffff", "#991b1b", "#991b1b"),
        _box(390, 184, 324, 52, "Refactor & Containment Ranking", "S(e) > 0 iff e is a critical cut edge", "#fffbeb", "#b45309", "#92400e"),
        _arrow(462, 90, 462, 112),
        _arrow(642, 90, 642, 112, color="#991b1b"),
        _arrow(552, 166, 552, 182, color="#991b1b"),
        "</svg>",
    ]
    return _wrap_figure("\n".join(parts), "Figure 6: Temporal hypergraph evolution (HED + SQ8 drift) and counterfactual edge-cut sensitivity.")


def svg_perf_o1_memory_chart() -> str:
    """Chart 4: O(1) Predictable Memory & Measured Performance Benchmarks (prpl-lang)."""
    rows = [
        ("Incremental Index + SQ8 (3,191 files, v1.0.0)", 350.0, 400.0, "#1d4ed8", "350 ms  | O(Delta)"),
        ("Flat-Memory map.set (100,000 updates)", 5.425, 10.0, "#0f766e", "5.425 ms | Flat RSS"),
        ("Zero-Copy Packed-List Search (8,000 items)", 1.475, 10.0, "#0284c7", "1.475 ms | O(log n)"),
        ("SQ8 Top-K Scan (16,219 fns, v1.0.0, d=64)", 0.15, 10.0, "#0d9488", "< 0.15 ms | 1.11 MiB"),
    ]
    x0, bar_w = 278, 300
    parts = [
        '<svg viewBox="0 0 740 264" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Chart 4: Measured O(1) Memory &amp; Latency Benchmarks (prpl-lang)</text>',
        '<text x="370" y="38" text-anchor="middle" font-size="9.5" fill="#475569">Normalized latency share per tier plus live X Algorithm throughput and scratch-arena verification</text>',
    ]
    for idx, (label, val, scale, color, tag) in enumerate(rows):
        by = 54 + idx * 34
        bw = max(14.0, (val / scale) * bar_w)
        parts.append(f'<text x="{x0-10}" y="{by+15}" text-anchor="end" font-size="9.6" fill="#1e293b">{html.escape(label)}</text>')
        parts.append(f'<rect x="{x0}" y="{by}" width="{bw:.1f}" height="21" rx="4" fill="{color}"/>')
        parts.append(f'<text x="{x0+bw+8:.1f}" y="{by+14.5}" font-size="9.5" font-weight="700" fill="{color}">{html.escape(tag)}</text>')
    parts.append(f'<line x1="{x0}" y1="50" x2="{x0}" y2="188" stroke="#475569" stroke-width="1.2"/>')
    parts.append(_box(24, 198, 336, 52, "X Algorithm Feed Ranker (Native PRPL)", "3.1x 1T-vs-1T (654/s) | 3,574/s @ 8T | 39.7 MiB", "#f0fdfa", "#0f766e", "#115e59"))
    parts.append(_box(380, 198, 336, 52, "O(1) Loop Scratch-Arena & mem.limit", "290 rewindable loops verified by idx:loop_leak CTE", "#eff6ff", "#1d4ed8", "#1e3a8a"))
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Chart 4: Measured prpl-lang v1.0.0 baseline latency, throughput, and O(1) predictable-memory guarantees.", "chart-card")


def svg_lemire_simd_chart() -> str:
    """Chart 5: Version 1.0.3 Lemire SIMD, Bitset & Schema v2 Speedup Gains."""
    rows = [
        ("gc_stale_edges BLOB Prefix Seek", 100.0, 100.0, "#1d4ed8", "35,821x (0.014 ms)"),
        ("delete_file_vectors BLOB Seek", 88.0, 100.0, "#0284c7", "960x (0.012 ms)"),
        ("Incremental 1-fn SQ8 Clone Query", 74.0, 100.0, "#0f766e", "56.9x (26.07 ms)"),
        ("std_bits popcnt/clz/ctz (SWAR/HW)", 58.0, 100.0, "#0d9488", ">= 10x vs O(64) loop"),
        ("Packed CSR Warm 5-Sweep vs SQLite", 48.0, 100.0, "#2563eb", "5.71x (47.23 ms)"),
        ("Eisel-Lemire 651-Entry CSV Float", 44.0, 100.0, "#7c3aed", ">= 5x bit-exact"),
    ]
    x0, bar_w = 250, 300
    parts = [
        '<svg viewBox="0 0 740 286" width="100%" xmlns="http://www.w3.org/2000/svg" '
        'style="font-family:system-ui,-apple-system,sans-serif">',
        '<text x="370" y="22" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f172a">Chart 5: v1.0.3 Lemire SIMD, Bitset &amp; SQLite Storage Speedups</text>',
        '<text x="370" y="38" text-anchor="middle" font-size="9.5" fill="#475569">Log-scaled gain comparison across checked-in receipts and Lemire data-parallel kernels</text>',
    ]
    for idx, (label, val, scale, color, tag) in enumerate(rows):
        by = 54 + idx * 34
        bw = max(14.0, (val / scale) * bar_w)
        parts.append(f'<text x="{x0-10}" y="{by+15}" text-anchor="end" font-size="9.5" fill="#1e293b">{html.escape(label)}</text>')
        parts.append(f'<rect x="{x0}" y="{by}" width="{bw:.1f}" height="21" rx="4" fill="{color}"/>')
        parts.append(f'<text x="{x0+bw+8:.1f}" y="{by+14.5}" font-size="9.4" font-weight="700" fill="{color}">{html.escape(tag)}</text>')
    parts.append(f'<line x1="{x0}" y1="50" x2="{x0}" y2="258" stroke="#475569" stroke-width="1.2"/>')
    parts.append("</svg>")
    return _wrap_figure("\n".join(parts), "Chart 5: Version 1.0.3 storage, CSR, and Lemire SIMD/bitset acceleration summary.", "chart-card")


def render_mermaid_svg(mermaid_src: str) -> str:
    """Return a deterministic publication-grade inline SVG matching a Mermaid block."""
    if "erDiagram" in mermaid_src:
        return svg_er_schema()
    if "xychart-beta" in mermaid_src:
        return svg_ram_footprint()
    if "flowchart LR" in mermaid_src:
        return svg_pipeline()
    return svg_architecture()


def render_chart_directive(name: str) -> str:
    """Render a named data-driven SVG chart from a <!-- CHART:name --> directive."""
    charts = {
        "sq8_error": svg_sq8_error_chart,
        "triage_separation": svg_triage_separation_chart,
        "c11_sinks": svg_c11_sinks_chart,
        "ram_footprint": svg_ram_footprint,
        "hgnn_fuzz_loop": svg_hgnn_fuzz_loop,
        "temporal_causal": svg_temporal_causal,
        "perf_o1_memory": svg_perf_o1_memory_chart,
        "lemire_simd_speedups": svg_lemire_simd_chart,
    }
    fn = charts.get(name.strip())
    if fn is None:
        raise ValueError(f"unknown chart directive: {name}")
    return fn()
