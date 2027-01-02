#!/usr/bin/env python3
"""Build, validate, and upload the HyperVec research paper and proofs to Zenodo.

Stdlib-only Python 3 toolkit. Never auto-publishes unless --publish is explicit.
"""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
import textwrap
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import paper_diagrams as diagrams  # noqa: E402

DIST_DIR = ROOT / "dist"
ZIP_PATH = DIST_DIR / "hypervec-zenodo.zip"
RECEIPT_PATH = DIST_DIR / "zenodo_receipt.json"
REQUIRED_PROOFS = (
    "01_sq8_quantization_error_bound.smt2",
    "02_hypergraph_closure_monotonicity.smt2",
    "03_security_triage_fail_closed.smt2",
    "04_similarity_non_soundness_counterexample.smt2",
    "05_hgnn_diffusion_contraction.smt2",
    "06_fuzz_loop_coverage_monotonicity.smt2",
    "07_temporal_hed_vector_drift_metric.smt2",
    "08_causal_cut_sensitivity_bounds.smt2",
    "09_packed_csr_bijection_soundness.smt2",
    "10_evidence_lattice_fail_closed.smt2",
    "11_vector_interning_exact_equivalence.smt2",
    "12_proof_carrying_opt_soundness.smt2",
    "13_unified_multi_domain_analysis_soundness.smt2",
    "14_sqlite_keyset_and_blob_range_soundness.smt2",
    "15_graph_migration_and_snapshot_soundness.smt2",
    "16_async_reactor_safety.smt2",
    "17_http_url_header_injection.smt2",
    "18_cert_chain_and_expiry_soundness.smt2",
    "19_unified_multi_domain_analysis_soundness.smt2",
    "20_sqlite_keyset_and_blob_range_soundness.smt2",
    "21_graph_migration_and_snapshot_soundness.smt2",
    "22_bidir_search_and_tiered_o1.smt2",
    "23_centered_cosine_gbdt_relu_norm.smt2",
    "24_cluster_layout_and_debt_modularity.smt2",
    "25_fastrange_roaring_eisel_lemire_sq8.smt2",
)
ZENODO_URLS = {
    "sandbox": "https://sandbox.zenodo.org/api/deposit/depositions",
    "prod": "https://zenodo.org/api/deposit/depositions",
}
MATH_SYMBOLS = (
    (r"\mathbb{R}", "ℝ"),
    (r"\mathbb{Z}", "ℤ"),
    (r"\mathbb{N}", "ℕ"),
    (r"\mathbb{B}", "𝔹"),
    (r"\widehat{\cos}", "cos&#x0302;"),
    (r"\operatorname{clamp}", '<span class="op">clamp</span>'),
    (r"\operatorname{round}", '<span class="op">round</span>'),
    (r"\operatorname{sgn}", '<span class="op">sgn</span>'),
    (r"\operatorname{do}", '<span class="op">do</span>'),
    (r"\operatorname{cut}", '<span class="op">cut</span>'),
    (r"\operatorname{Reach}", '<span class="op">Reach</span>'),
    (r"\operatorname{HED}", '<span class="op">HED</span>'),
    (r"\operatorname{eval}", '<span class="op">eval</span>'),
    (r"\mathrel{+}=", "+="),
    (r"\qquad", "&emsp;&emsp;"),
    (r"\quad", "&emsp;"),
    (r"\left", ""),
    (r"\right", ""),
    (r"\;", " "),
    (r"\,", "&thinsp;"),
    (r"\!", ""),
    (r"\alpha", "α"),
    (r"\beta", "β"),
    (r"\gamma", "γ"),
    (r"\delta", "δ"),
    (r"\Delta", "Δ"),
    (r"\epsilon", "ε"),
    (r"\iota", "ι"),
    (r"\kappa", "κ"),
    (r"\lambda", "λ"),
    (r"\mu", "μ"),
    (r"\sigma", "σ"),
    (r"\tau", "τ"),
    (r"\phi", "ϕ"),
    (r"\psi", "ψ"),
    (r"\ell", "ℓ"),
    (r"\lfloor", "⌊"),
    (r"\rfloor", "⌋"),
    (r"\sqcap", "⊓"),
    (r"\forall", "∀"),
    (r"\exists", "∃"),
    (r"\land", "∧"),
    (r"\lor", "∨"),
    (r"\top", "⊤"),
    (r"\setminus", "∖"),
    (r"\triangle", "△"),
    (r"\subseteq", "⊆"),
    (r"\iff", "⇔"),
    (r"\implies", "⇒"),
    (r"\ne", "≠"),
    (r"\le", "≤"),
    (r"\ge", "≥"),
    (r"\in", "∈"),
    (r"\cdot", "·"),
    (r"\cap", "∩"),
    (r"\cup", "∪"),
    (r"\ast", "*"),
    (r"\times", "×"),
    (r"\to", "→"),
    (r"\dots", "…"),
    (r"\approx", "≈"),
    (r"\cos", '<span class="op">cos</span>'),
    (r"\log", '<span class="op">log</span>'),
    (r"\max", '<span class="op">max</span>'),
    (r"\min", '<span class="op">min</span>'),
    (r"\deg", '<span class="op">deg</span>'),
    (r"\bmod", ' <span class="op">mod</span> '),
    (r"\sum", '<span class="sum-op">∑</span>'),
    (r"\|", "‖"),
    (r"\{", "{"),
    (r"\}", "}"),
    (r"\_", "&#95;"),
    ("{,}", ","),
)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def _extract_brace_arg(text: str, pos: int) -> tuple[str, int]:
    if pos >= len(text) or text[pos] != "{":
        return "", pos
    depth = 0
    for idx in range(pos, len(text)):
        if text[idx] == "{":
            depth += 1
        elif text[idx] == "}":
            depth -= 1
            if depth == 0:
                return text[pos + 1 : idx], idx + 1
    return text[pos + 1 :], len(text)


def _replace_fracs(expr: str) -> str:
    while r"\frac{" in expr:
        start = expr.index(r"\frac{")
        num, mid = _extract_brace_arg(expr, start + 5)
        den, end = _extract_brace_arg(expr, mid)
        rep = (
            '<span class="frac">'
            f'<span class="num">{_math_to_html(num)}</span>'
            f'<span class="den">{_math_to_html(den)}</span>'
            "</span>"
        )
        expr = expr[:start] + rep + expr[end:]
    return expr


def _replace_sqrts(expr: str) -> str:
    while r"\sqrt{" in expr:
        start = expr.index(r"\sqrt{")
        inner, end = _extract_brace_arg(expr, start + 5)
        rep = f'√<span class="rad">{_math_to_html(inner)}</span>'
        expr = expr[:start] + rep + expr[end:]
    return expr


def _math_to_html(expr: str) -> str:
    s = html.escape(expr.strip(), quote=False)
    s = _replace_fracs(s)
    s = _replace_sqrts(s)
    s = re.sub(
        r"\\sum_\{([^}]+)\}\^\{([^}]+)\}",
        r'<span class="sum-op">∑<sub>\1</sub><sup>\2</sup></span>',
        s,
    )
    s = re.sub(r"\\operatorname\{([^}]+)\}", r'<span class="op">\1</span>', s)
    s = re.sub(r"\\text\{([^}]+)\}", r'<span class="mtxt">\1</span>', s)
    s = re.sub(r"\\mathbf\{([^}]+)\}", r'<span class="mbf">\1</span>', s)
    s = re.sub(r"\\mathcal\{([^}]+)\}", r'<span class="mcal">\1</span>', s)
    s = re.sub(r"\\hat\{([A-Za-z])\}", r"\1&#x0302;", s)
    s = re.sub(r"\\tilde\{([A-Za-z])\}", r"\1&#x0303;", s)
    for token, repl in MATH_SYMBOLS:
        s = s.replace(token, repl)
    s = re.sub(r"_\{([^}]+)\}", r"<sub>\1</sub>", s)
    s = re.sub(r"\^\{([^}]+)\}", r"<sup>\1</sup>", s)
    s = re.sub(r"_([A-Za-z0-9])", r"<sub>\1</sub>", s)
    s = re.sub(r"\^([A-Za-z0-9+⊤*])", r"<sup>\1</sup>", s)
    return s


def render_math(expr: str, display: bool = False) -> str:
    body = _math_to_html(expr)
    if display:
        return f'<div class="math-display"><span class="math">{body}</span></div>'
    return f'<span class="math">{body}</span>'


def render_inline(text: str) -> str:
    placeholders: list[str] = []

    def _stash(value: str) -> str:
        key = f"\x00PH{len(placeholders)}\x00"
        placeholders.append(value)
        return key

    s = re.sub(r"`([^`]+)`", lambda m: _stash(f"<code>{html.escape(m.group(1), quote=False)}</code>"), text)
    s = re.sub(r"\$([^$\n]+)\$", lambda m: _stash(render_math(m.group(1), display=False)), s)
    s = html.escape(s, quote=False)
    s = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", s)
    s = re.sub(r"\*([^*]+)\*", r"<em>\1</em>", s)
    s = re.sub(r"\[([^\]]+)\]\((https?://[^)]+)\)", r'<a href="\2">\1</a>', s)
    s = re.sub(
        r'(?<![">])(https?://[^\s<]+)',
        lambda m: f'<a href="{m.group(1)}">{m.group(1)}</a>',
        s,
    )
    for idx, val in enumerate(placeholders):
        s = s.replace(f"\x00PH{idx}\x00", val)
    return s


def consume_fence(lines: list[str], start: int) -> tuple[str, int]:
    lang = lines[start].strip()[3:].strip()
    buf: list[str] = []
    i = start + 1
    while i < len(lines) and not lines[i].strip().startswith("```"):
        buf.append(lines[i])
        i += 1
    raw = textwrap.dedent("\n".join(buf))
    if lang == "mermaid":
        return diagrams.render_mermaid_svg(raw), i + 1
    cls = f' class="lang-{html.escape(lang)}"' if lang else ""
    return f"<pre><code{cls}>{html.escape(raw, quote=False)}</code></pre>", i + 1


def consume_list(lines: list[str], start: int, pattern: str, tag: str) -> tuple[str, int]:
    items: list[str] = []
    start_attr = ""
    if tag == "ol":
        m = re.match(r"^\s*(\d+)\.\s+", lines[start])
        if m and m.group(1) != "1":
            start_attr = f' start="{m.group(1)}"'
    i = start
    while i < len(lines) and re.match(pattern, lines[i]):
        content = re.sub(pattern, "", lines[i])
        i += 1
        while i < len(lines) and lines[i].startswith("   ") and not re.match(r"^\s*([-*]|\d+\.)\s+", lines[i]):
            sub = lines[i].strip()
            if sub.startswith("```"):
                fence_html, i = consume_fence(lines, i)
                content += "\x01RAW" + fence_html + "RAW\x01"
            elif sub.startswith("$$") and sub.endswith("$$"):
                content += "\x01RAW" + render_math(sub[2:-2], display=True) + "RAW\x01"
                i += 1
            else:
                content += " " + sub
                i += 1
        rendered = _render_mixed_item(content)
        items.append(f"<li>{rendered}</li>")
    return f"<{tag}{start_attr}>" + "".join(items) + f"</{tag}>", i


def _render_mixed_item(content: str) -> str:
    parts = re.split(r"\x01RAW(.*?)RAW\x01", content, flags=re.DOTALL)
    out: list[str] = []
    for idx, part in enumerate(parts):
        out.append(part if idx % 2 == 1 else render_inline(part))
    return "".join(out)


def is_table_start(lines: list[str], i: int) -> bool:
    if not lines[i].startswith("|") or i + 1 >= len(lines):
        return False
    nxt = lines[i + 1]
    return "| :" in nxt or "|---" in nxt.replace(" ", "")


def _split_table_row(line: str) -> list[str]:
    inner = line.strip().strip("|")
    cells: list[str] = []
    buf: list[str] = []
    in_code = False
    in_math = False
    for ch in inner:
        if ch == "`":
            in_code = not in_code
        elif ch == "$" and not in_code:
            in_math = not in_math
        if ch == "|" and not in_code and not in_math:
            cells.append("".join(buf).strip())
            buf = []
        else:
            buf.append(ch)
    cells.append("".join(buf).strip())
    return cells


def render_table(lines: list[str], start: int) -> str:
    rows: list[str] = []
    idx = start
    while idx < len(lines) and lines[idx].startswith("|"):
        cells = _split_table_row(lines[idx])
        if idx == start:
            rows.append("<thead><tr>" + "".join(f"<th>{render_inline(c)}</th>" for c in cells) + "</tr></thead><tbody>")
        elif idx > start + 1:
            rows.append("<tr>" + "".join(f"<td>{render_inline(c)}</td>" for c in cells) + "</tr>")
        idx += 1
    return "<table>" + "".join(rows) + "</tbody></table>"


def consume_callout(lines: list[str], start: int) -> tuple[str, int]:
    body: list[str] = []
    i = start
    while i < len(lines) and lines[i].startswith("> "):
        text = lines[i][2:].strip()
        if not text.startswith("[!"):
            body.append(render_inline(text))
        i += 1
    return '<div class="callout">' + "<p>" + "</p><p>".join(body) + "</p></div>", i


def parse_front_matter(lines: list[str]) -> tuple[str, int]:
    title = ""
    meta: dict[str, str] = {}
    abstract_lines: list[str] = []
    callout_html = ""
    i = 0
    while i < len(lines) and not lines[i].startswith("## "):
        line = lines[i].strip()
        if line.startswith("# ") and not title:
            title = line[2:].strip()
        elif m := re.match(r"^\*\*([^:]+):\*\*\s*(.+)$", line):
            meta[m.group(1).strip()] = m.group(2).strip()
        elif line.startswith("> "):
            callout_html, i = consume_callout(lines, i)
            continue
        elif line and line not in ("### Abstract", "---"):
            abstract_lines.append(line)
        i += 1
    return _format_title_page(title, meta, abstract_lines, callout_html), i


def _format_title_page(
    title: str,
    meta: dict[str, str],
    abstract_lines: list[str],
    callout_html: str,
) -> str:
    kw_list = [k.strip() for k in meta.get("Keywords", "").split(",") if k.strip()]
    kw_html = "".join(f'<span class="kw">{html.escape(k)}</span>' for k in kw_list)
    repo = meta.get("GitHub Repository", "https://github.com/thecharge/prpl-lang")
    proofs = meta.get("Paper & Proofs", "https://github.com/thecharge/prpl-lang/tree/main/docs/research/hypergraph-vectors")
    abs_p = "".join(f"<p>{render_inline(p)}</p>" for p in abstract_lines)
    return f"""<header class="title-page">
  <div class="kicker">RESEARCH TECHNICAL REPORT &amp; FORMAL VERIFICATION STUDY</div>
  <h1 class="paper-title">{html.escape(title)}</h1>
  <div class="author-row">
    <span class="author-name">{html.escape(meta.get("Author", "Radoslav Sandov"))}</span>
    <span class="meta-sep">&middot;</span>
    <span class="pub-date">{html.escape(meta.get("Date", "December 28, 2026"))}</span>
  </div>
  <div class="link-bar">
    <div><strong>GitHub Repository:</strong> <a href="{html.escape(repo)}">{html.escape(repo)}</a></div>
    <div><strong>Paper &amp; Proofs:</strong> <a href="{html.escape(proofs)}">{html.escape(proofs)}</a></div>
  </div>
  <section class="abstract-box">
    <div class="abstract-label">Abstract</div>
    {abs_p}
  </section>
  <div class="keywords-block">
    <span class="kw-title">Keywords:</span> {kw_html}
  </div>
  {callout_html}
</header>"""


def render_single_line(line: str) -> list[str]:
    stripped = line.strip()
    if not stripped or stripped == "---":
        return []
    if m := re.match(r"^<!--\s*CHART:([a-z0-9_]+)\s*-->$", stripped):
        return [diagrams.render_chart_directive(m.group(1))]
    if stripped.startswith("$$") and stripped.endswith("$$") and len(stripped) > 4:
        return [render_math(stripped[2:-2], display=True)]
    if line.startswith("#"):
        lvl = min(6, len(line) - len(line.lstrip("#")))
        return [f"<h{lvl}>{render_inline(line[lvl:].strip())}</h{lvl}>"]
    return [f"<p>{render_inline(line)}</p>"]


def md_to_html_body(md_text: str) -> str:
    lines = md_text.splitlines()
    front_html, i = parse_front_matter(lines)
    out = [front_html]
    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            block, i = consume_fence(lines, i)
            out.append(block)
        elif line.startswith("> "):
            block, i = consume_callout(lines, i)
            out.append(block)
        elif is_table_start(lines, i):
            out.append(render_table(lines, i))
            while i < len(lines) and lines[i].startswith("|"):
                i += 1
        elif re.match(r"^\s*[-*]\s+", line):
            block, i = consume_list(lines, i, r"^\s*[-*]\s+", "ul")
            out.append(block)
        elif re.match(r"^\s*\d+\.\s+", line):
            block, i = consume_list(lines, i, r"^\s*\d+\.\s+", "ol")
            out.append(block)
        else:
            out.extend(render_single_line(line))
            i += 1
    return "\n".join(out)


PAPER_CSS = """
@page {
  size: A4;
  margin: 20mm 18mm 20mm 18mm;
  @top-right {
    content: "HyperVec — Technical Report (2026)";
    font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
    font-size: 8pt;
    color: #64748b;
  }
  @bottom-center {
    content: "Page " counter(page) " of " counter(pages);
    font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
    font-size: 8.5pt;
    color: #475569;
  }
}
@page :first {
  @top-right { content: none; }
}
* { box-sizing: border-box; }
body {
  font-family: Georgia, 'Liberation Serif', 'Times New Roman', serif;
  font-size: 10.5pt;
  line-height: 1.52;
  color: #1e293b;
  max-width: 820px;
  margin: 1.5rem auto;
  padding: 0 1rem;
}
.title-page { padding-top: 6mm; }
.kicker {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 8.5pt;
  font-weight: 700;
  letter-spacing: 0.08em;
  color: #0f766e;
  margin-bottom: 8px;
}
.paper-title {
  font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
  font-size: 20pt;
  line-height: 1.22;
  color: #0f172a;
  margin: 0 0 12px 0;
  border: none;
}
.author-row {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 10.5pt;
  color: #334155;
  margin-bottom: 10px;
}
.author-name { font-weight: 700; color: #0f172a; }
.meta-sep { margin: 0 8px; color: #94a3b8; }
.link-bar {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 8.8pt;
  background: #f8fafc;
  border: 1px solid #e2e8f0;
  border-radius: 6px;
  padding: 8px 12px;
  margin-bottom: 16px;
  line-height: 1.6;
}
.abstract-box {
  background: #f8fafc;
  border-left: 4px solid #1e3a5f;
  padding: 12px 16px;
  margin: 14px 0;
  border-radius: 0 6px 6px 0;
}
.abstract-label {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 9pt;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: #1e3a5f;
  margin-bottom: 6px;
}
.abstract-box p { margin: 0; font-size: 10pt; text-align: justify; }
.keywords-block {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 8.5pt;
  margin: 12px 0 16px 0;
  line-height: 1.9;
}
.kw-title { font-weight: 700; color: #334155; margin-right: 4px; }
.kw {
  display: inline-block;
  background: #eff6ff;
  color: #1e3a8a;
  border: 1px solid #bfdbfe;
  border-radius: 999px;
  padding: 1px 8px;
  margin: 0 4px 4px 0;
}
.callout {
  background: #fef2f2;
  border-left: 4px solid #991b1b;
  border-radius: 0 6px 6px 0;
  padding: 10px 14px;
  margin: 14px 0;
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 9.8pt;
  color: #7f1d1d;
  break-inside: avoid;
}
.callout p { margin: 0; }
h2 {
  font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
  font-size: 14.5pt;
  color: #0f172a;
  border-bottom: 2px solid #1e3a5f;
  padding-bottom: 4px;
  margin: 0 0 12px 0;
  break-before: page;
  page-break-before: always;
  break-after: avoid;
}
h3 {
  font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
  font-size: 11.5pt;
  color: #1e3a5f;
  margin: 16px 0 6px 0;
  break-after: avoid;
}
p { margin: 0 0 8px 0; }
ul, ol { margin: 4px 0 10px 0; padding-left: 20px; }
li { margin-bottom: 4px; }
a { color: #1d4ed8; text-decoration: none; }
code {
  font-family: 'JetBrains Mono', 'DejaVu Sans Mono', monospace;
  background: #f1f5f9;
  color: #0f172a;
  padding: 1px 4px;
  border-radius: 3px;
  font-size: 8.6pt;
}
pre {
  background: #f8fafc;
  border: 1px solid #cbd5e1;
  border-radius: 6px;
  padding: 10px 12px;
  overflow-x: auto;
  font-size: 8.4pt;
  line-height: 1.45;
  margin: 8px 0 12px 0;
  break-inside: avoid;
}
pre code { background: none; padding: 0; }
table {
  border-collapse: collapse;
  width: 100%;
  margin: 10px 0 14px 0;
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 8.6pt;
  line-height: 1.4;
}
thead { display: table-header-group; }
tr { break-inside: avoid; }
th, td {
  border: 1px solid #cbd5e1;
  padding: 6px 8px;
  text-align: left;
  vertical-align: top;
}
th { background: #1e3a5f; color: #ffffff; font-weight: 600; }
th code { background: rgba(255, 255, 255, 0.18); color: #ffffff; }
tbody tr:nth-child(even) { background: #f8fafc; }
figure.diagram-card, figure.chart-card {
  margin: 10px 0 14px 0;
  padding: 10px 12px 8px 12px;
  background: #ffffff;
  border: 1px solid #cbd5e1;
  border-radius: 8px;
  break-inside: avoid;
}
figcaption {
  font-family: system-ui, -apple-system, sans-serif;
  font-size: 8.6pt;
  color: #475569;
  text-align: center;
  margin-top: 6px;
}
.math-display {
  text-align: center;
  margin: 10px 0;
  padding: 8px 12px;
  background: #f8fafc;
  border-radius: 6px;
  border: 1px solid #e2e8f0;
  break-inside: avoid;
}
.math {
  font-family: Georgia, 'Liberation Serif', serif;
  font-style: italic;
  font-size: 10.5pt;
}
.math .op, .math .mtxt { font-style: normal; }
.math .mbf { font-style: normal; font-weight: 700; }
.math .mcal { font-style: italic; font-weight: 600; }
.math .frac {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  vertical-align: middle;
  margin: 0 3px;
  font-size: 0.92em;
  line-height: 1.15;
}
.math .frac .num { border-bottom: 1px solid #1e293b; padding: 0 4px 1px 4px; }
.math .frac .den { padding: 1px 4px 0 4px; }
.math .rad { border-top: 1px solid #1e293b; padding: 0 2px; }
.math .sum-op { font-style: normal; font-size: 1.08em; margin-right: 2px; }
@media print {
  body { max-width: none; margin: 0; padding: 0; }
}
"""


def build_html(md_path: Path, html_path: Path, title: str) -> None:
    body = md_to_html_body(md_path.read_text(encoding="utf-8"))
    doc = (
        "<!DOCTYPE html>\n"
        f'<html lang="en"><head><meta charset="utf-8"/><title>{html.escape(title)}</title>\n'
        f"<style>{PAPER_CSS}</style></head><body>{body}</body></html>\n"
    )
    html_path.write_text(doc, encoding="utf-8")


def try_build_pdf(html_path: Path, pdf_path: Path) -> bool:
    for browser in ("google-chrome", "chromium", "chromium-browser"):
        exe = shutil.which(browser)
        if not exe:
            continue
        cmd = [
            exe,
            "--headless",
            "--disable-gpu",
            "--no-sandbox",
            "--no-pdf-header-footer",
            f"--print-to-pdf={pdf_path}",
            html_path.as_uri(),
        ]
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=60, check=False)
        if res.returncode == 0 and pdf_path.is_file() and pdf_path.stat().st_size > 1000:
            return True
    return False


def validate_artifacts() -> dict:
    meta_path = ROOT / "zenodo.json"
    cff_path = ROOT / "CITATION.cff"
    paper_path = ROOT / "PAPER.md"
    log_path = ROOT / "proofs" / "VERIFICATION_LOG.txt"
    for p in (meta_path, cff_path, paper_path, log_path):
        if not p.is_file():
            raise SystemExit(f"missing required artifact: {p}")
    for name in REQUIRED_PROOFS:
        if not (ROOT / "proofs" / name).is_file():
            raise SystemExit(f"missing required proof: proofs/{name}")
    meta = json.loads(meta_path.read_text(encoding="utf-8"))
    md = meta.get("metadata", {})
    for req in ("title", "upload_type", "creators", "description", "license"):
        if not md.get(req):
            raise SystemExit(f"zenodo.json missing metadata.{req}")
    cff_text = cff_path.read_text(encoding="utf-8")
    if "cff-version: 1.2.0" not in cff_text or md["title"] not in cff_text:
        raise SystemExit("CITATION.cff must declare cff-version: 1.2.0 and match zenodo.json title")
    log_text = log_path.read_text(encoding="utf-8")
    if log_text.count("\nunsat") < 24 or "\nsat" not in log_text:
        raise SystemExit("VERIFICATION_LOG.txt missing expected 24 unsat + 1 sat Z3 results")
    return meta


def build_bundle(meta: dict) -> tuple[Path, Path, Path | None]:
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    html_path = DIST_DIR / "PAPER.html"
    pdf_path = DIST_DIR / "PAPER.pdf"
    sums_path = DIST_DIR / "SHA256SUMS.txt"
    build_html(ROOT / "PAPER.md", html_path, meta["metadata"]["title"])
    has_pdf = try_build_pdf(html_path, pdf_path)

    files: list[tuple[Path, str]] = [
        (ROOT / "PAPER.md", "PAPER.md"),
        (html_path, "PAPER.html"),
        (ROOT / "CITATION.cff", "CITATION.cff"),
        (ROOT / "zenodo.json", "zenodo.json"),
        (ROOT / "proofs" / "VERIFICATION_LOG.txt", "proofs/VERIFICATION_LOG.txt"),
    ]
    if has_pdf:
        files.append((pdf_path, "PAPER.pdf"))
    for name in REQUIRED_PROOFS:
        files.append((ROOT / "proofs" / name, f"proofs/{name}"))

    checksum_lines = [f"{sha256_file(src)}  {arc}" for src, arc in files]
    sums_path.write_text("\n".join(checksum_lines) + "\n", encoding="utf-8")
    files.append((sums_path, "SHA256SUMS.txt"))

    with zipfile.ZipFile(ZIP_PATH, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for src, arc in files:
            zf.write(src, arcname=arc)
    return ZIP_PATH, html_path, pdf_path if has_pdf else None


def _safe_url(url: str | None) -> str:
    if not url:
        return "<unknown>"
    parts = urllib.parse.urlsplit(url)
    return urllib.parse.urlunsplit((parts.scheme, parts.netloc, parts.path, "", ""))


def _format_http_error(exc: urllib.error.HTTPError) -> str:
    raw = ""
    try:
        raw = exc.read().decode("utf-8", errors="replace").strip()
    except OSError:
        raw = ""
    detail = raw[:1000]
    if raw:
        try:
            detail = json.dumps(json.loads(raw), indent=2)
        except json.JSONDecodeError:
            pass
    return f"Zenodo API error HTTP {exc.code} {exc.reason} on {_safe_url(exc.url)}:\n{detail}"


def _open_json(req: urllib.request.Request, timeout: int) -> dict:
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read()
    except urllib.error.HTTPError as exc:
        raise SystemExit(_format_http_error(exc)) from None
    except urllib.error.URLError as exc:
        raise SystemExit(f"Zenodo API network error on {_safe_url(req.full_url)}: {exc.reason}") from None
    if not raw or not raw.strip():
        return {}
    return json.loads(raw.decode("utf-8"))


def api_json(url: str, token: str, method: str = "GET", payload: dict | None = None, timeout: int = 60) -> dict:
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("Authorization", f"Bearer {token}")
    req.add_header("Accept", "application/json")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    return _open_json(req, timeout=timeout)


def _upload_bucket_file(bucket_url: str, token: str, path: Path) -> dict:
    encoded = urllib.parse.quote(path.name, safe="")
    url = f"{bucket_url.rstrip('/')}/{encoded}"
    data = path.read_bytes()
    req = urllib.request.Request(url, data=data, method="PUT")
    req.add_header("Authorization", f"Bearer {token}")
    req.add_header("Content-Type", "application/octet-stream")
    req.add_header("Accept", "application/json")
    resp = _open_json(req, timeout=120)
    return {
        "filename": path.name,
        "size": len(data),
        "sha256": sha256_file(path),
        "checksum": resp.get("checksum"),
    }


def _clear_draft_files(draft: dict, base_url: str, token: str) -> None:
    draft_id = draft.get("id")
    for fobj in draft.get("files") or []:
        file_url = (fobj.get("links") or {}).get("self")
        if not file_url and fobj.get("id") and draft_id:
            file_url = f"{base_url.rstrip('/')}/{draft_id}/files/{fobj['id']}"
        if file_url:
            api_json(file_url, token, method="DELETE")


def _prepare_draft(base_url: str, token: str, record_id: str | None) -> dict:
    if record_id is None:
        return api_json(base_url, token, method="POST", payload={})
    nv_url = f"{base_url.rstrip('/')}/{record_id}/actions/newversion"
    parent = api_json(nv_url, token, method="POST")
    draft_url = (parent.get("links") or {}).get("latest_draft")
    if not draft_url:
        raise SystemExit("Zenodo newversion response missing links.latest_draft")
    draft = api_json(draft_url, token, method="GET")
    _clear_draft_files(draft, base_url, token)
    return draft


def _extract_prereserved_doi(dep: dict) -> str | None:
    prereserve = (dep.get("metadata") or {}).get("prereserve_doi")
    if isinstance(prereserve, dict):
        return prereserve.get("doi")
    if isinstance(prereserve, str):
        return prereserve
    return None


def _build_receipt(env: str, draft: dict, final_dep: dict, uploaded: list[dict]) -> dict:
    links = final_dep.get("links") or {}
    prereserved = _extract_prereserved_doi(final_dep) or _extract_prereserved_doi(draft)
    return {
        "environment": env,
        "deposition_id": final_dep.get("id"),
        "conceptrecid": final_dep.get("conceptrecid"),
        "prereserved_doi": prereserved,
        "doi": final_dep.get("doi"),
        "conceptdoi": final_dep.get("conceptdoi"),
        "html_url": links.get("record_html") or links.get("html") or links.get("latest_html"),
        "doi_url": final_dep.get("doi_url") or links.get("doi"),
        "state": final_dep.get("state"),
        "submitted": final_dep.get("submitted"),
        "files": uploaded,
    }


def collect_upload_files() -> list[Path]:
    candidates = [
        DIST_DIR / "PAPER.pdf",
        ROOT / "PAPER.md",
        DIST_DIR / "PAPER.html",
        ZIP_PATH,
        DIST_DIR / "SHA256SUMS.txt",
    ]
    return [path for path in candidates if path.is_file()]


def upload_draft(
    env: str,
    meta: dict,
    files: list[Path],
    publish: bool,
    record_id: str | None = None,
    api_url: str | None = None,
) -> dict:
    token = os.environ.get("ZENODO_TOKEN", "").strip()
    if not token:
        raise SystemExit("ZENODO_TOKEN environment variable is required for upload")
    base_url = (api_url or ZENODO_URLS[env]).rstrip("/")
    draft = _prepare_draft(base_url, token, record_id)
    bucket_url = (draft.get("links") or {}).get("bucket")
    if not bucket_url:
        raise SystemExit("Zenodo deposition response missing links.bucket")
    uploaded = [_upload_bucket_file(bucket_url, token, path) for path in files]
    self_url = (draft.get("links") or {}).get("self") or f"{base_url}/{draft['id']}"
    updated = api_json(self_url, token, method="PUT", payload=meta)
    final_dep = updated
    if publish:
        pub_url = (updated.get("links") or {}).get("publish") or (draft.get("links") or {}).get("publish")
        if not pub_url:
            raise SystemExit("Zenodo deposition response missing links.publish")
        final_dep = api_json(pub_url, token, method="POST")
    receipt = _build_receipt(env, draft, final_dep, uploaded)
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))
    return receipt


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and upload the HyperVec research bundle to Zenodo.")
    parser.add_argument("--build", action="store_true", help="Build PAPER.html, optional PAPER.pdf, and zip.")
    parser.add_argument("--dry-run", action="store_true", help="Validate artifacts and print Zenodo payload.")
    parser.add_argument("--sandbox", action="store_true", help="Upload draft to sandbox.zenodo.org.")
    parser.add_argument("--upload", action="store_true", help="Upload draft to zenodo.org.")
    parser.add_argument("--publish", action="store_true", help="Explicitly publish after draft upload.")
    parser.add_argument("--record-id", help="Existing published Zenodo deposition ID for a new version.")
    parser.add_argument("--api-url", help="Optional Zenodo depositions API base URL override.")
    args = parser.parse_args()

    meta = validate_artifacts()
    pdf_path: Path | None = None
    if args.build or args.sandbox or args.upload:
        zip_path, html_path, pdf_path = build_bundle(meta)
        print(f"Built bundle: {zip_path} ({zip_path.stat().st_size} bytes)")
        print(f"Built HTML:   {html_path} ({html_path.stat().st_size} bytes)")
        print(f"Built PDF:    {pdf_path if pdf_path else 'skipped (no headless browser)'}")

    if args.dry_run:
        print(f"Validation:   OK (zenodo.json, CITATION.cff, {len(REQUIRED_PROOFS)} SMT proofs, VERIFICATION_LOG.txt)")
        print("Zenodo API payload:")
        print(json.dumps(meta, indent=2))
        return 0

    if args.sandbox or args.upload:
        env = "sandbox" if args.sandbox else "prod"
        upload_draft(
            env,
            meta,
            collect_upload_files(),
            publish=args.publish,
            record_id=args.record_id,
            api_url=args.api_url,
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
