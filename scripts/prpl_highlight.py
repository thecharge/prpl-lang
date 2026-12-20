"""Static build-time PRPL syntax highlighter (zero JS, strict-CSP safe)."""

import html
import re

KEYWORDS = {
    "use", "fn", "let", "mut", "type", "enum", "return", "if", "else", "for", "in",
    "while", "match", "cap", "yield", "or", "is", "as", "and", "not", "true", "false",
    "null", "exit", "continue", "break", "defer", "prove", "requires", "ensures",
    "test", "assert", "mem",
}

TYPES = {
    "int", "i8", "i16", "i32", "i64", "i128", "i256",
    "u8", "u16", "u32", "u64", "u128", "u256", "usize",
    "float", "f16", "bf16", "f32", "f64", "f128", "Decimal",
    "text", "bytes", "char", "bool", "void", "Data", "stream",
    "Ring", "Board", "Map", "Set", "Request", "Response",
    "Instant", "Duration", "Timestamp", "Date", "Time", "DateTime",
    "Email", "E164", "Iban", "Currency", "Money", "Uuid", "Url", "IpAddr",
}

TOKEN_RE = re.compile(
    r"(?P<comment>//[^\n]*)"
    r"|(?P<string>\"(?:\\.|[^\"\\])*\")"
    r"|(?P<decorator>@[A-Za-z_][A-Za-z0-9_]*)"
    r"|(?P<unit><[A-Za-z][A-Za-z0-9_/*^-]*>)"
    r"|(?P<number>\b\d+(?:\.\d+)?(?:_[0-9]+)*\b)"
    r"|(?P<op>\|>|\.\.\.|->|==|!=|<=|>=)"
    r"|(?P<ident>\b[A-Za-z_][A-Za-z0-9_]*\b)"
)


def classify_ident(word: str) -> str | None:
    if word in KEYWORDS:
        return "tok-kw"
    if word in TYPES or (word[0].isupper() and any(c.islower() for c in word)):
        return "tok-ty"
    return None


def highlight_prpl(source: str) -> str:
    """Return strict-CSP HTML with `<span class="tok-*">` syntax highlighting."""
    out = []
    pos = 0
    for match in TOKEN_RE.finditer(source):
        if match.start() > pos:
            out.append(html.escape(source[pos : match.start()]))
        kind = match.lastgroup
        raw = match.group(0)
        escaped = html.escape(raw)
        if kind == "ident":
            cls = classify_ident(raw)
            out.append(f'<span class="{cls}">{escaped}</span>' if cls else escaped)
        else:
            cls_map = {
                "comment": "tok-com",
                "string": "tok-str",
                "decorator": "tok-dec",
                "unit": "tok-unit",
                "number": "tok-num",
                "op": "tok-op",
            }
            out.append(f'<span class="{cls_map[kind]}">{escaped}</span>')
        pos = match.end()
    if pos < len(source):
        out.append(html.escape(source[pos:]))
    return "".join(out)
