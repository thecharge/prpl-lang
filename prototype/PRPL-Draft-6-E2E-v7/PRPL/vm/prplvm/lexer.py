"""PRPL lexer. Implements S-LEX-1 to S-LEX-8 and the line rules of S-SYN-4 and S-SYN-5."""

import re
from .errors import CompileError

KEYWORDS = set(
    [
        "as",
        "cap",
        "defer",
        "else",
        "enum",
        "exit",
        "export",
        "extern",
        "false",
        "fn",
        "for",
        "if",
        "in",
        "is",
        "let",
        "mut",
        "null",
        "or",
        "prove",
        "return",
        "skip",
        "stop",
        "test",
        "true",
        "type",
        "use",
        "yield",
    ]
)

CONTINUE_OPS = {
    "+",
    "-",
    "*",
    "/",
    "%",
    "^",
    "==",
    "!=",
    "<=",
    ">=",
    "&&",
    "||",
    "|>",
    "=",
    "+=",
    "-=",
    "*=",
    "/=",
    "=>",
    ",",
    "{",
    "(",
    "[",
}
OPS = [
    "...",
    "..",
    "=>",
    "==",
    "!=",
    "<=",
    ">=",
    "&&",
    "||",
    "|>",
    "+=",
    "-=",
    "*=",
    "/=",
    "+",
    "-",
    "*",
    "/",
    "%",
    "^",
    "<",
    ">",
    "=",
    "!",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ",",
    ":",
    ".",
    "?",
    "@",
    "&",
    "|",
]

NAME_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
NUM_RE = re.compile(r"0x[0-9a-fA-F][0-9a-fA-F_]*|0b[01][01_]*|[0-9](?:[0-9_]*[0-9])?(?:\.[0-9](?:[0-9_]*[0-9])?)?(?:[eE][+-]?[0-9]+)?")
UNIT_RE = re.compile(r"<((?:[A-Za-z]+|1)(?:\^-?[0-9]+)?(?:[*/](?:[A-Za-z]+|1)(?:\^-?[0-9]+)?)*)>")


class Tok:
    __slots__ = ("kind", "val", "line", "unit", "parts")

    def __init__(self, kind, val, line, unit=None, parts=None):
        self.kind, self.val, self.line, self.unit, self.parts = kind, val, line, unit, parts

    def __repr__(self):
        return f"Tok({self.kind},{self.val!r},{self.line})"


def parse_unit(text):
    """'m/s^2' -> {'m': 1, 's': -2}"""
    dims, sign = {}, 1
    for part in re.findall(r"[*/]?[^*/]+", text):
        if part[0] in "*/":
            sign = 1 if part[0] == "*" else -1
            part = part[1:]
        base, _, power = part.partition("^")
        p = int(power) if power else 1
        if base != "1":
            dims[base] = dims.get(base, 0) + sign * p
    return {k: v for k, v in dims.items() if v}


def lex_string(src, i, line):
    """Read a string starting at src[i]. Return (parts, new_i, new_line)."""
    triple = src.startswith('"""', i)
    i += 3 if triple else 1
    parts, buf = [], []
    while True:
        if i >= len(src):
            raise CompileError(
                "E001", line, "text has no closing quote", "Every text needs a closing quote.", 'Add " at the end of the text.'
            )
        c = src[i]
        if triple and src.startswith('"""', i):
            i += 3
            break
        if not triple and c == '"':
            i += 1
            break
        if not triple and c == "\n":
            raise CompileError(
                "E001",
                line,
                "text has no closing quote",
                "Text in single quotes must end on the same line.",
                'Add " at the end of the line, or use """ for many lines.',
            )
        if c == "\\":
            e = src[i + 1]
            if e == "u" and src[i + 2] == "{":
                j = src.index("}", i)
                buf.append(chr(int(src[i + 3 : j], 16)))
                i = j + 1
                continue
            buf.append({"n": "\n", "t": "\t", "r": "\r", "0": "\0"}.get(e, e))
            i += 2
            continue
        if c == "{":
            depth, j = 1, i + 1
            while depth:
                if src[j] == "{":
                    depth += 1
                elif src[j] == "}":
                    depth -= 1
                elif src[j] == '"':
                    j = src.index('"', j + 1)
                j += 1
            if buf:
                parts.append("".join(buf))
                buf = []
            parts.append(("expr", src[i + 1 : j - 1], line))
            i = j
            continue
        if c == "\n":
            line += 1
        buf.append(c)
        i += 1
    if buf or not parts:
        parts.append("".join(buf))
    return parts, i, line


def lex(src, first_line=1):
    toks, i, line = [], 0, first_line
    depth = []  # stack of open brackets
    while i < len(src):
        c = src[i]
        if c == "\n":
            if not depth or depth[-1] == "{":
                toks.append(Tok("NL", "\n", line))
            line += 1
            i += 1
            continue
        if c in " \t\r":
            i += 1
            continue
        if src.startswith("//", i):
            while i < len(src) and src[i] != "\n":
                i += 1
            continue
        if c == ";":
            raise CompileError("E001", line, "PRPL has no semicolons", "One statement goes on one line.", "Remove the semicolon.")
        if c == '"':
            parts, i, line2 = lex_string(src, i, line)
            toks.append(Tok("STR", None, line, parts=parts))
            line = line2
            continue
        m = NUM_RE.match(src, i)
        if m and c.isdigit():
            text = m.group(0).replace("_", "")
            if text.startswith("0x"):
                val = int(text, 16)
            elif text.startswith("0b"):
                val = int(text, 2)
            elif any(ch in text for ch in ".eE"):
                val = float(text)
            else:
                val = int(text)
            i = m.end()
            unit = None
            um = UNIT_RE.match(src, i)
            if um:
                unit = parse_unit(um.group(1))
                i = um.end()
                val = float(val)
            toks.append(Tok("NUM", val, line, unit=unit))
            continue
        m = NAME_RE.match(src, i)
        if m:
            w = m.group(0)
            toks.append(Tok("KW" if w in KEYWORDS else "NAME", w, line))
            i = m.end()
            continue
        for op in OPS:
            if src.startswith(op, i):
                if op in "([{":
                    depth.append(op)
                elif op in ")]}":
                    if depth:
                        depth.pop()
                toks.append(Tok("OP", op, line))
                i += len(op)
                break
        else:
            raise CompileError("E001", line, f"unknown character {c!r}", "PRPL does not use this character.", "Remove it.")
    toks.append(Tok("NL", "\n", line))
    toks.append(Tok("EOF", None, line))
    return join_lines(toks)


def join_lines(toks):
    """S-SYN-5: a line ending in a binary operator, or a next line starting with |>, continues."""
    out = []
    n = len(toks)
    for k, t in enumerate(toks):
        if t.kind == "NL":
            prev = out[-1] if out else None
            if prev is None or prev.kind == "NL":
                continue
            if prev.kind == "OP" and prev.val in CONTINUE_OPS:
                continue
            j = k + 1
            while j < n and toks[j].kind == "NL":
                j += 1
            if j < n and toks[j].kind == "OP" and toks[j].val == "|>":
                continue
        out.append(t)
    return out
