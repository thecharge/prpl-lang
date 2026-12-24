"""Render the documentation Markdown dialect and highlight runnable examples."""

from __future__ import annotations

import base64
import html
import re
from pathlib import Path

PRPL_KEYWORDS = {
    "as", "cap", "defer", "else", "enum", "exit", "export", "extern", "false",
    "fn", "for", "if", "in", "is", "let", "mut", "null", "or", "prove",
    "return", "skip", "stop", "test", "true", "type", "use", "yield", "auto", "check",
}
PRPL_TYPES = {
    "int", "float", "text", "bool", "bytes", "void",
    "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize",
    "f16", "bf16", "f32", "f64", "Data", "Board", "Ring", "Map", "Set", "Buf", "Pool",
}
PRPL_BUILTINS = {
    "print", "len", "byte_len", "sum", "mean", "abs", "sqrt", "round", "floor",
    "div", "upper", "lower", "map", "filter", "take", "collect", "first", "sort",
    "range", "is_ok", "is_err", "assert", "assume", "any", "env", "now", "now_ms",
    "sleep", "read", "read_line", "write", "write_csv", "open", "create", "close",
    "write_to", "matmul", "alloc_bytes", "sizeof", "offsetof", "min", "max",
}

PRPL_TOKEN_RE = re.compile(
    r'(?P<doc>///[^\n]*)'
    r'|(?P<comment>//[^\n]*)'
    r'|(?P<str>`(?:\\[\s\S]|[^`\\])*`)'
    r'|(?P<dec>@[A-Za-z_][A-Za-z0-9_]*)'
    r'|(?P<num>\b(?:0x[0-9a-fA-F_]+|0b[01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b)'
    r'|(?P<op>\|>|=>|\.\.\.|\.\.=|\.\.|[=!<>]=|&&|\|\||>>>|>>|<<|[+\-*/%^=<>!?~&|]|\bxor(?=\s+[-~(\w]))'
    r'|(?P<ident>\b[A-Za-z_][A-Za-z0-9_]*\b)'
)

def slugify(text: str) -> str:
    clean = re.sub(r"`([^`]*)`", r"\1", text)
    slug = re.sub(r"[^a-z0-9]+", "-", clean.lower()).strip("-")
    return slug or "section"


def strip_backticks(text: str) -> str:
    return re.sub(r"`([^`]*)`", r"\1", text)


def encode_code_hash(code: str) -> str:
    b64 = base64.urlsafe_b64encode(code.encode("utf-8")).decode("ascii").rstrip("=")
    return f"#code={b64}"


def sanitize_href(href: str, md_rel_dir: str = "") -> str:
    cleaned = href.strip()
    lower = cleaned.lower()
    if lower.startswith(("javascript:", "data:", "vbscript:")):
        return "#blocked-unsafe-link"
    if cleaned.startswith(("http://", "https://", "#", "mailto:")):
        return cleaned
    # Rewrite repo-relative docs/ links cleanly for site/ root
    if md_rel_dir == "":
        cleaned = re.sub(r"^docs/", "", cleaned)
    elif md_rel_dir == "examples" and cleaned.startswith("../site/"):
        cleaned = "../" + cleaned.removeprefix("../site/")
    elif md_rel_dir == "guides":
        cleaned = cleaned.replace("../../site/", "../")
        cleaned = cleaned.replace("../../examples/", "../examples/")
    if cleaned.startswith("skills/") and cleaned.endswith("/SKILL.md"):
        return cleaned
    if cleaned.endswith(".md"):
        cleaned = cleaned[:-3] + ".html"
    elif ".md#" in cleaned:
        cleaned = cleaned.replace(".md#", ".html#", 1)
    return cleaned


def highlight_prpl_string(raw: str) -> str:
    out: list[str] = []
    i = 0
    n = len(raw)
    while i < n:
        if raw[i] == "\\" and i + 1 < n:
            out.append(f'<span class="tok-esc">{html.escape(raw[i:i+2])}</span>')
            i += 2
            continue
        if raw[i] == "{":
            depth = 1
            j = i + 1
            while j < n and depth > 0:
                if raw[j] == "{":
                    depth += 1
                elif raw[j] == "}":
                    depth -= 1
                j += 1
            out.append(f'<span class="tok-interp">{html.escape(raw[i:j])}</span>')
            i = j
            continue
        out.append(html.escape(raw[i]))
        i += 1
    return f'<span class="tok-str">{"".join(out)}</span>'


TOKEN_STYLES = {
    "doc": "doc", "comment": "com", "dec": "dec", "num": "num", "op": "op",
}


def identifier_style(name: str, suffix: str) -> str | None:
    if name in PRPL_KEYWORDS:
        return "kw"
    if name in PRPL_TYPES:
        return "ty"
    if name in PRPL_BUILTINS and suffix.lstrip(" \t").startswith("("):
        return "bi"
    return "tyid" if name[0].isupper() else None


def highlight_prpl(code: str) -> str:
    def render(match: re.Match[str]) -> str:
        kind, token = match.lastgroup, match.group()
        if kind == "str":
            return highlight_prpl_string(token)
        style = identifier_style(token, code[match.end():]) if kind == "ident" else TOKEN_STYLES.get(kind)
        escaped = html.escape(token)
        return f'<span class="tok-{style}">{escaped}</span>' if style else escaped

    parts: list[str] = []
    end = 0
    for match in PRPL_TOKEN_RE.finditer(code):
        parts.extend((html.escape(code[end:match.start()]), render(match)))
        end = match.end()
    parts.append(html.escape(code[end:]))
    return "".join(parts)


def highlight_bash(code: str) -> str:
    out_lines: list[str] = []
    for line in code.splitlines():
        if line.lstrip().startswith("#"):
            out_lines.append(f'<span class="tok-com">{html.escape(line)}</span>')
            continue
        esc = html.escape(line)
        esc = re.sub(
            r"^(\s*)(\./\S+|cargo|prpl|python3|npm|git|vale|docker)\b",
            r'\1<span class="tok-kw">\2</span>',
            esc,
        )
        esc = re.sub(r"(\s)(--?[A-Za-z0-9_-]+)", r'\1<span class="tok-op">\2</span>', esc)
        out_lines.append(esc)
    return "\n".join(out_lines)


# A run closes only a span opened with exactly the same number of backticks.
CODE_SPAN = r"(?<!`)(`+)(?!`)([^\n]+?)(?<!`)\1(?!`)"
TABLE_TOKEN = re.compile(CODE_SPAN + r"|\\[\\|`]|\|")


def inline_md(text: str, md_rel_dir: str = "") -> str:
    codes: list[str] = []

    def stash_code(m: re.Match[str]) -> str:
        inner = m.group(2)
        codes.append(f"<code>{html.escape(inner)}</code>")
        return f"\x00CODE{len(codes) - 1}\x00"

    protected = re.sub(CODE_SPAN, stash_code, text)
    escaped = html.escape(protected)

    def repl_link(m: re.Match[str]) -> str:
        label = m.group(1)
        href = sanitize_href(html.unescape(m.group(2)), md_rel_dir)
        return f'<a href="{html.escape(href, quote=True)}">{label}</a>'

    escaped = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", repl_link, escaped)
    escaped = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", escaped)
    escaped = re.sub(r"\*([^*]+)\*", r"<em>\1</em>", escaped)
    for idx, snippet in enumerate(codes):
        escaped = escaped.replace(f"\x00CODE{idx}\x00", snippet)
    return escaped


def split_table_row(line: str) -> list[str]:
    row = line.strip().removeprefix("|")
    cells, start = [], 0
    for token in TABLE_TOKEN.finditer(row):
        if token[0] == "|":
            cells.append(row[start:token.start()].strip())
            start = token.end()
    if start < len(row):
        cells.append(row[start:].strip())
    return [cell.replace(r"\|", "|") for cell in cells]


def starts_table(lines: list[str], i: int) -> bool:
    return (lines[i].lstrip().startswith("|") and i + 1 < len(lines)
            and re.fullmatch(r"\|[\s:|\-]+", lines[i + 1].strip()) is not None)


def help_tables(markdown: str, source: str) -> str:
    """Render tables before Marked can interpret literal bars as extra columns."""
    lines = markdown.splitlines(keepends=True)
    output = []
    i, fenced = 0, False
    while i < len(lines):
        if lines[i].startswith("```"):
            fenced = not fenced
        if not fenced and starts_table(lines, i):
            table, i = render_table(lines, i, "", source)
            output.append(table + "\n\n")
        else:
            output.append(lines[i])
            i += 1
    return "".join(output)


def render_code_block(language: str, code: str, ide_href: str, *, syntax=False) -> str:
    if language == "mermaid":
        return f'<div class="mermaid-wrap"><div class="mermaid">{html.escape(code)}</div></div>'
    try_link = ""
    if language in ("prpl", "prpl local"):
        rendered = highlight_prpl(code)
        if language == "prpl":
            try_link = f'<a href="{ide_href}{encode_code_hash(code)}">Try in Browser IDE →</a>'
            if syntax:
                action, level = ("Test", 2) if re.search(r"^test\s+`", code, re.M) else ("Run", 1)
                url = f"{ide_href}{encode_code_hash(code)}&amp;level={level}"
                try_link = f'<a href="{url}">{action} in Browser IDE · Level {level} →</a>'
        else:
            language = "prpl"
            try_link = "<span>Local program</span>"
    elif language in ("bash", "sh", "shell"):
        rendered = highlight_bash(code)
    else:
        rendered = html.escape(code)
    label = html.escape(language or "text")
    return (
        f'<div class="code-block"><div class="code-bar"><span>{label}</span>{try_link}</div>'
        f'<pre><code class="lang-{label}">{rendered}</code></pre></div>'
    )


def render_table(lines: list[str], i: int, md_rel_dir: str, source: str = "<markdown>", syntax=None) -> tuple[str, int]:
    headers = split_table_row(lines[i])
    i += 1
    divider = i
    rows: list[list[str]] = []
    while i < len(lines) and lines[i].strip().startswith("|"):
        cells = split_table_row(lines[i])
        if len(cells) != len(headers):
            raise ValueError(f"{source}:{i + 1}: expected {len(headers)} cells, got {len(cells)}")
        if i == divider:
            if not all(re.fullmatch(r":?-+:?", cell) for cell in cells):
                raise ValueError(f"{source}:{i + 1}: invalid table divider")
        else:
            rows.append(cells)
        i += 1
    th_html = "".join(f"<th>{inline_md(h, md_rel_dir)}</th>" for h in headers)
    tr_html = ""
    for row in rows:
        cells = [inline_md(c, md_rel_dir) for c in row]
        if syntax:
            cells[0] = syntax.row(headers, row) + cells[0]
        tr_html += "<tr>" + "".join(f"<td>{c}</td>" for c in cells) + "</tr>"
    table = f'<div class="table-scroll" tabindex="0" role="region" aria-label="Scrollable table"><table><thead><tr>{th_html}</tr></thead><tbody>{tr_html}</tbody></table></div>'
    return table, i


def md_to_html(
    md_text: str,
    ide_href: str,
    md_rel_dir: str = "",
    include_h1_in_toc: bool = False,
    source: str = "<markdown>",
    syntax=None,
) -> tuple[str, list[tuple[int, str, str]]]:
    lines = md_text.splitlines()
    out: list[str] = []
    toc: list[tuple[int, str, str]] = []
    seen_ids: dict[str, int] = {}
    list_tag: str | None = None
    i = 0

    def close_list() -> None:
        nonlocal list_tag
        if list_tag:
            out.append(f"</{list_tag}>")
            list_tag = None

    def append_heading(text: str) -> None:
        level = min(6, len(text) - len(text.lstrip("#")))
        title = text[level:].strip()
        base = slugify(title)
        count = seen_ids.get(base, 0)
        seen_ids[base] = count + 1
        anchor = f"{base}-{count}" if count else base
        label = strip_backticks(title)
        book_section = include_h1_in_toc and label != "PRPL Language Book"
        if level in (2, 3) or (book_section and level == 1):
            toc.append((level, label, anchor))
        if book_section:
            level = min(level + 1, 6)
        out.append(f'<h{level} id="{anchor}">{inline_md(title, md_rel_dir)}</h{level}>')

    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            close_list()
            start = i + 1
            i = start
            while i < len(lines) and not lines[i].startswith("```"):
                i += 1
            if i < len(lines):
                out.append(render_code_block(line[3:].strip().lower(), "\n".join(lines[start:i]), ide_href,
                                             syntax=syntax is not None))
            i += 1
            continue

        stripped = line.strip()
        if not stripped:
            close_list()
            i += 1
            continue

        if starts_table(lines, i):
            close_list()
            table, i = render_table(lines, i, md_rel_dir, source, syntax)
            out.append(table)
            continue

        if stripped.startswith("#"):
            close_list()
            append_heading(stripped)
        elif stripped.startswith("> "):
            close_list()
            out.append(f"<blockquote>{inline_md(stripped[2:], md_rel_dir)}</blockquote>")
        elif item := re.match(r"^(- |\d+\.\s+)(.*)$", stripped):
            tag = "ul" if item[1] == "- " else "ol"
            if list_tag != tag:
                close_list()
                out.append(f"<{tag}>")
                list_tag = tag
            out.append(f"<li>{inline_md(item[2], md_rel_dir)}</li>")
        else:
            close_list()
            out.append(f"<p>{inline_md(stripped, md_rel_dir)}</p>")
        i += 1

    close_list()
    return "\n".join(out), toc


def extract_md_title(md_path: Path) -> str:
    for line in md_path.read_text(encoding="utf-8").splitlines():
        s = line.strip()
        if s.startswith("# "):
            return strip_backticks(s[2:].strip())
    return md_path.stem.replace("-", " ").title()
