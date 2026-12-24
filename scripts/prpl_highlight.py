"""Static build-time PRPL syntax highlighter (zero JS, strict-CSP safe)."""

import html
import re

KEYWORDS = {
    "use", "export", "extern", "fn", "let", "mut", "type", "enum", "return", "if",
    "else", "for", "in", "cap", "yield", "or", "is", "as", "true", "false",
    "null", "exit", "skip", "stop", "defer", "prove", "test", "assert", "mem",
}

TYPES = {
    "int", "i8", "i16", "i32", "i64", "i128", "i256",
    "u8", "u16", "u32", "u64", "u128", "u256", "usize",
    "float", "f16", "bf16", "f32", "f64", "f128", "decimal", "Decimal",
    "text", "bytes", "char", "bool", "void", "Data", "stream", "list", "record",
    "Ring", "Board", "Map", "Set", "Request", "Response", "Error", "ValidationError",
    "Instant", "Duration", "Timestamp", "Date", "Time", "DateTime", "Timezone",
    "Email", "E164", "CountryCode", "LanguageTag", "Currency", "Iban", "Bic",
    "Uuid", "Ulid", "Url", "IpAddr", "Cidr", "MacAddr", "Hostname", "SemVer", "MimeType",
}

TOKEN_RE = re.compile(
    r"(?P<comment>//[^\n]*)"
    r"|(?P<string>`(?:\\.|[^`\\])*`)"
    r"|(?P<decorator>@[A-Za-z_][A-Za-z0-9_]*)"
    r"|(?P<unit><[A-Za-z][A-Za-z0-9_/*^-]*>)"
    r"|(?P<number>\b(?:0x[0-9a-fA-F_]+|0b[01_]+|\d+(?:_\d+)*(?:\.\d+(?:_\d+)*)?(?:[eE][+-]?\d+)?[dD]?)\b)"
    r"|(?P<op>\|>|\.\.\.|\.\.=|\.\.|=>|==|!=|<=|>=|&&|\|\||>>>|>>|<<|[&|~^?]|\bxor(?=\s+[-~(\w]))"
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
