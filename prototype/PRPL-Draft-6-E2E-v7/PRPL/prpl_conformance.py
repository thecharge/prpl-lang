#!/usr/bin/env python3
"""PRPL conformance checker.

Checks three things:
  1. Every ```prpl block in the docs parses with prpl.gbnf (plus reserved keywords).
  2. Every known-bad snippet fails to parse.
  3. Prose sentences have at most 20 words (Simplified Technical English).

Usage: python3 prpl_conformance.py prpl.gbnf spec.md llms.txt [more.md ...]
"""

import re
import sys
import threading


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


KEYWORDS = set(
    [
        "use",
        "export",
        "type",
        "enum",
        "fn",
        "extern",
        "let",
        "mut",
        "if",
        "else",
        "is",
        "for",
        "in",
        "cap",
        "return",
        "yield",
        "defer",
        "skip",
        "stop",
        "exit",
        "or",
        "as",
        "test",
        "prove",
        "true",
        "false",
        "null",
    ]
)

MAX_WORDS = 20


# ---------------------------------------------------------------- GBNF reader


def strip_comments(src):
    out = []
    for line in src.splitlines():
        res, in_str, in_cls, i = [], False, False, 0
        while i < len(line):
            c = line[i]
            if c == "\\" and (in_str or in_cls):
                res.append(line[i : i + 2])
                i += 2
                continue
            if c == '"' and not in_cls:
                in_str = not in_str
            elif c == "[" and not in_str:
                in_cls = True
            elif c == "]" and in_cls:
                in_cls = False
            elif c == "#" and not in_str and not in_cls:
                break
            res.append(c)
            i += 1
        out.append("".join(res))
    return "\n".join(out)


def unescape(ch_iter_src, i):
    """Read one possibly escaped char at src[i]. Return (char, next_i)."""
    s = ch_iter_src
    if s[i] != "\\":
        return s[i], i + 1
    e = s[i + 1]
    table = {"n": "\n", "r": "\r", "t": "\t", "\\": "\\", '"': '"', "]": "]", "[": "[", "-": "-", "^": "^"}
    if e in table:
        return table[e], i + 2
    if e == "x":
        return chr(int(s[i + 2 : i + 4], 16)), i + 4
    return e, i + 2


class GrammarParser:
    def __init__(self, body):
        self.s, self.i = body, 0

    def ws(self):
        while self.i < len(self.s) and self.s[self.i] in " \t\r\n":
            self.i += 1

    def alt(self):
        seqs = [self.seq()]
        self.ws()
        while self.i < len(self.s) and self.s[self.i] == "|":
            self.i += 1
            seqs.append(self.seq())
            self.ws()
        return seqs[0] if len(seqs) == 1 else ("alt", seqs)

    def seq(self):
        items = []
        while True:
            self.ws()
            if self.i >= len(self.s) or self.s[self.i] in "|)":
                break
            items.append(self.item())
        return items[0] if len(items) == 1 else ("seq", items)

    def item(self):
        a = self.atom()
        while self.i < len(self.s) and self.s[self.i] in "*+?":
            op = self.s[self.i]
            self.i += 1
            a = ("rep", a, {"*": 0, "+": 1, "?": 0}[op], {"*": None, "+": None, "?": 1}[op])
        return a

    def atom(self):
        s = self.s
        c = s[self.i]
        if c == '"':
            self.i += 1
            chars = []
            while s[self.i] != '"':
                ch, self.i = unescape(s, self.i)
                chars.append(ch)
            self.i += 1
            return ("lit", "".join(chars))
        if c == "[":
            self.i += 1
            neg = s[self.i] == "^"
            if neg:
                self.i += 1
            ranges = []
            while s[self.i] != "]":
                lo, self.i = unescape(s, self.i)
                hi = lo
                if s[self.i] == "-" and s[self.i + 1] != "]":
                    hi, self.i = unescape(s, self.i + 1)
                ranges.append((lo, hi))
            self.i += 1
            return ("cls", neg, ranges)
        if c == "(":
            self.i += 1
            a = self.alt()
            self.ws()
            assert s[self.i] == ")", f"expected ) at {self.i}"
            self.i += 1
            return a
        m = re.compile(r"[a-zA-Z0-9-]+").match(s, self.i)
        assert m, f"bad grammar near: {s[self.i : self.i + 30]!r}"
        self.i = m.end()
        return ("ref", m.group(0))


def load_grammar(path):
    src = strip_comments(read_text(path))
    parts = re.split(r"(?m)^([a-z0-9-]+)\s*::=", src)
    rules = {}
    for k in range(1, len(parts), 2):
        name, body = parts[k], parts[k + 1]
        rules[name] = GrammarParser(body.strip()).alt()
    for name, node in rules.items():
        for ref in refs(node):
            if ref not in rules:
                raise SystemExit(f"grammar: rule {name} uses undefined rule {ref}")
    return rules


def refs(node):
    kind = node[0]
    if kind == "ref":
        yield node[1]
    elif kind in ("alt", "seq"):
        for n in node[1]:
            yield from refs(n)
    elif kind == "rep":
        yield from refs(node[1])


# ---------------------------------------------------------------- recognizer

WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


class Recognizer:
    def __init__(self, rules, text):
        self.rules, self.t = rules, text
        self.memo, self.busy, self.far = {}, set(), 0

    def rule(self, name, pos):
        key = (name, pos)
        if key in self.memo:
            return self.memo[key]
        if name in ("ident", "name"):
            m = WORD.match(self.t, pos)
            res = frozenset()
            if m and not (name == "ident" and m.group(0) in KEYWORDS):
                res = frozenset([m.end()])
                self.far = max(self.far, m.end())
            self.memo[key] = res
            return res
        if key in self.busy:
            return frozenset()
        self.busy.add(key)
        res = frozenset(self.m(self.rules[name], pos))
        self.busy.discard(key)
        self.memo[key] = res
        return res

    def m(self, node, pos):
        kind = node[0]
        t = self.t
        if kind == "lit":
            s = node[1]
            if t.startswith(s, pos):
                self.far = max(self.far, pos + len(s))
                return {pos + len(s)}
            return set()
        if kind == "cls":
            if pos >= len(t):
                return set()
            c = t[pos]
            hit = any(lo <= c <= hi for lo, hi in node[2])
            if hit != node[1]:
                self.far = max(self.far, pos + 1)
                return {pos + 1}
            return set()
        if kind == "ref":
            return self.rule(node[1], pos)
        if kind == "alt":
            out = set()
            for n in node[1]:
                out |= self.m(n, pos)
            return out
        if kind == "seq":
            cur = {pos}
            for n in node[1]:
                nxt = set()
                for p in cur:
                    nxt |= self.m(n, p)
                cur = nxt
                if not cur:
                    break
            return cur
        if kind == "rep":
            _, sub, lo, hi = node
            out = {pos} if lo == 0 else set()
            frontier, seen, count = {pos}, {pos}, 0
            while frontier and (hi is None or count < hi):
                nxt = set()
                for p in frontier:
                    nxt |= self.m(sub, p)
                count += 1
                if count >= lo:
                    out |= nxt
                frontier = nxt - seen
                seen |= nxt
            return out
        raise ValueError(kind)


def parses(rules, text):
    r = Recognizer(rules, text)
    ok = len(text) in r.rule("root", 0)
    return ok, r.far


def where(text, pos):
    line = text.count("\n", 0, pos) + 1
    col = pos - (text.rfind("\n", 0, pos) + 1) + 1
    src = text.splitlines()[line - 1] if line - 1 < len(text.splitlines()) else ""
    return line, col, src


# ---------------------------------------------------------------- docs

FENCE = re.compile(r"^```(\w*)\s*\n(.*?)^```\s*$", re.S | re.M)


def code_blocks(md, lang):
    for m in FENCE.finditer(md):
        if m.group(1) == lang:
            start_line = md.count("\n", 0, m.start()) + 2
            yield start_line, m.group(2)


def prose_units(md):
    """Yield (line_no, sentence) for prose outside code fences."""
    text_blocks = []

    def keep_text_block(m):
        if m.group(1) == "text":
            text_blocks.append((md.count("\n", 0, m.start()) + 2, m.group(2)))
        return "\n" * m.group(0).count("\n")

    body = FENCE.sub(keep_text_block, md)
    units = []
    for n, line in enumerate(body.splitlines(), 1):
        units.append((n, line))
    for start, block in text_blocks:
        for k, line in enumerate(block.splitlines()):
            units.append((start + k, line))
    for n, line in units:
        s = line.strip()
        if not s or s.startswith("<!--") or re.fullmatch(r"\|?[\s:|-]+\|?", s):
            continue
        s = re.sub(r"\*\*[SPR]-[A-Z0-9-]+\*\*\s*", "", s)  # rule labels are not words
        s = re.sub(r"\((R-[A-Z0-9-]+(, )?)+\)\s*", "", s)
        s = re.sub(r"`[^`]*`", "X", s)
        s = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", s)
        s = re.sub(r"^#+\s*|^>\s*|^[-*]\s+|^\d+\.\s+", "", s)
        cells = [c for c in s.split("|")] if s.count("|") >= 2 else [s]
        for cell in cells:
            for sent in re.split(r"(?<=[.!?])\s+", cell.strip()):
                words = [w for w in sent.split() if re.search(r"[A-Za-z0-9]", w)]
                if words and set(words) == {"X"}:
                    continue  # a list of code names, not a sentence
                if words:
                    yield n, len(words), sent


# ---------------------------------------------------------------- negatives

MUST_FAIL = {
    "keyword as a name": "let mut = 5",
    "no spaces around =": "x=1",
    "no spaces around <": "let ok = a<b",
    "space before a unit": "let d = 1.0 <m>",
    "else on a new line": "if x {\n    a()\n}\nelse {\n    b()\n}",
    "semicolons": 'print("hi");',
    "async keyword": "async fn f() {\n    return\n}",
    "await keyword": "let x = await f()",
    "while loop": "while x < 5 {\n    x += 1\n}",
    "var keyword": "var x = 1",
    "match keyword": "match x {\n    0 => 1\n}",
    "trait keyword": "trait Shape {\n}",
    "C-style for loop": "for (let i = 0; i < 3; i++) {\n}",
    "class keyword": "class A {\n}",
    "impl block": "impl Shape for Circle {\n}",
    "ternary": "let y = x ? 1 : 2",
    "triple equals": "let same = a === b",
    "comparison chain": "let ok = a < b < c",
    "yield as a name": "let yield = 1",
    "or at the start of a line": 'let x = f()\n    or stop "no"',
}


# ---------------------------------------------------------------- main


def main(argv):
    if len(argv) < 3:
        print(__doc__)
        return 2
    rules = load_grammar(argv[1])
    failures = 0
    total_blocks = 0
    for path in argv[2:]:
        md = read_text(path)
        for start, block in code_blocks(md, "prpl"):
            total_blocks += 1
            ok, far = parses(rules, block)
            if not ok:
                failures += 1
                line, col, src = where(block, far)
                print(f"PARSE FAIL {path}:{start + line - 1}:{col}\n    {src}\n    {' ' * (col - 1)}^")
        for n, count, sent in prose_units(md):
            if count > MAX_WORDS:
                failures += 1
                print(f"LONG SENTENCE {path}:{n} ({count} words): {sent}")
    # grammar comments are prose too
    for n, line in enumerate(read_text(argv[1]).splitlines(), 1):
        if line.startswith("#"):
            for sent in re.split(r"(?<=[.!?])\s+", line.lstrip("# ").strip()):
                if len(sent.split()) > MAX_WORDS:
                    failures += 1
                    print(f"LONG SENTENCE {argv[1]}:{n}: {sent}")
    for label, snippet in MUST_FAIL.items():
        ok, _ = parses(rules, snippet)
        if ok:
            failures += 1
            print(f"SHOULD FAIL but parsed: {label}: {snippet!r}")
    print(f"\n{total_blocks} code blocks, {len(MUST_FAIL)} negative tests, {failures} problems")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.setrecursionlimit(1_000_000)
    threading.stack_size(512 * 1024 * 1024)
    result = []
    th = threading.Thread(target=lambda: result.append(main(sys.argv)))
    th.start()
    th.join()
    sys.exit(result[0] if result else 1)
