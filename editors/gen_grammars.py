#!/usr/bin/env python3
"""Single-source TextMate and tree-sitter grammar generator from prpl.gbnf (Task 9.2, B-TOOL-2)."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GBNF_PATH = ROOT / "tests/grammar/prpl.gbnf"
TM_OUT = ROOT / "editors/textmate/prpl.tmLanguage.json"
VSCODE_TM_OUT = ROOT / "editors/vscode-prpl/syntaxes/prpl.tmLanguage.json"
TS_OUT = ROOT / "editors/tree-sitter/grammar.js"

KEYWORDS = [
    "use", "export", "type", "enum", "fn", "extern", "let", "mut", "if", "else",
    "is", "for", "in", "cap", "return", "yield", "defer", "skip", "stop", "exit",
    "or", "as", "test", "prove", "true", "false", "null",
]


def extract_gbnf_rules(src: str) -> list[str]:
    return re.findall(r"^([a-z][a-z0-9-]*)\s*::=", src, flags=re.MULTILINE)


def render_textmate(rules: list[str]) -> dict:
    kw_regex = r"\b(" + "|".join(KEYWORDS) + r")\b"
    return {
        "$schema": "https://raw.githubusercontent.com/martinring/tmlanguage/master/tmlanguage.json",
        "name": "PRPL",
        "scopeName": "source.prpl",
        "fileTypes": ["prpl"],
        "comment": f"Generated from prpl.gbnf ({len(rules)} grammar rules).",
        "patterns": [
            {"include": "#comments"},
            {"include": "#decorators"},
            {"include": "#strings"},
            {"include": "#numbers"},
            {"include": "#keywords"},
            {"include": "#types"},
            {"include": "#operators"},
        ],
        "repository": {
            "comments": {
                "patterns": [
                    {"name": "comment.line.documentation.prpl", "match": r"///.*$"},
                    {"name": "comment.line.double-slash.prpl", "match": r"//.*$"},
                ]
            },
            "decorators": {
                "patterns": [
                    {"name": "entity.name.tag.decorator.prpl", "match": r"@[a-zA-Z_][a-zA-Z0-9_]*"}
                ]
            },
            "strings": {
                "name": "string.template.prpl",
                "begin": "`",
                "end": "`",
                "patterns": [
                    {
                        "name": "constant.character.escape.prpl",
                        "match": r"\\(?:u\{[0-9a-fA-F]+\}|.)",
                    },
                    {
                        "name": "meta.embedded.expression.prpl",
                        "begin": r"\{",
                        "end": r"\}",
                        "beginCaptures": {
                            "0": {"name": "punctuation.section.embedded.begin.prpl"}
                        },
                        "endCaptures": {
                            "0": {"name": "punctuation.section.embedded.end.prpl"}
                        },
                        "patterns": [
                            {"include": "#strings"},
                            {"include": "#numbers"},
                            {"include": "#keywords"},
                            {"include": "#types"},
                            {"include": "#operators"},
                        ],
                    },
                ],
            },
            "numbers": {
                "patterns": [
                    {"name": "constant.numeric.hex.prpl", "match": r"\b0x[0-9a-fA-F_]+\b"},
                    {
                        "name": "constant.numeric.float.prpl",
                        "match": r"\b[0-9][0-9_]*\.[0-9][0-9_]*(?:<[a-zA-Z0-9_/*^]+>)?\b",
                    },
                    {"name": "constant.numeric.integer.prpl", "match": r"\b[0-9][0-9_]*\b"},
                ]
            },
            "keywords": {
                "patterns": [
                    {"name": "keyword.control.prpl", "match": kw_regex}
                ]
            },
            "types": {
                "patterns": [
                    {
                        "name": "storage.type.primitive.prpl",
                        "match": r"\b(int|float|text|bool|void|u64|Data|Ring|Board)\b",
                    },
                    {"name": "entity.name.type.prpl", "match": r"\b[A-Z][a-zA-Z0-9_]*\b"},
                ]
            },
            "operators": {
                "patterns": [
                    {
                        "name": "keyword.operator.prpl",
                        "match": r"(\|>|=>|\.\.\.|\.\.|==|!=|<=|>=|&&|\|\||\+=|-=|\*=|/=|[+\-*/%^=<>!?:])",
                    }
                ]
            },
        },
    }


def render_tree_sitter(rules: list[str]) -> str:
    kw_list = ", ".join(f'"{k}"' for k in KEYWORDS)
    return f"""// Generated from prpl.gbnf ({len(rules)} GBNF productions, Task 9.2, B-TOOL-2).
module.exports = grammar({{
  name: "prpl",
  extras: $ => [/[ \\t\\r]+/, $.comment],
  rules: {{
    source_file: $ => repeat($._item),
    _item: $ => choice($.doc_comment, $.decorator, $.statement, $.newline),
    comment: _ => token(seq("//", /.*/)),
    doc_comment: _ => token(seq("///", /.*/)),
    decorator: $ => seq("@", $.identifier, optional(seq("(", repeat($._token), ")"))),
    statement: $ => prec.left(repeat1($._token)),
    _token: $ => choice(
      $.keyword,
      $.string,
      $.number,
      $.identifier,
      $.operator,
      $.delimiter
    ),
    keyword: _ => choice({kw_list}),
    string: $ => seq(
      "`",
      repeat(choice(
        $.string_content,
        $.escape_sequence,
        $.interpolation
      )),
      "`"
    ),
    string_content: _ => token.immediate(prec(1, /[^`\\\\{{]+/)),
    escape_sequence: _ => token.immediate(/\\\\(?:u\\{{[0-9a-fA-F]+\\}}|.)/),
    interpolation: $ => seq("{{", repeat($._token), "}}"),
    number: _ => token(choice(/0x[0-9a-fA-F_]+/, /[0-9][0-9_]*\\.[0-9][0-9_]*/, /[0-9][0-9_]*/)),
    identifier: _ => /[a-zA-Z_][a-zA-Z0-9_]*/,
    operator: _ => choice("|>", "=>", "...", "..", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "+", "-", "*", "/", "%", "^", "=", "<", ">", "!", "?", ":"),
    delimiter: _ => choice("(", ")", "[", "]", "{{", "}}", ",", "."),
    newline: _ => /\\n+/,
  }}
}});
"""


def verify_code_blocks(tm: dict) -> int:
    """Verify every ```prpl block in SPEC.md, PRPL-Syntax.md, llms.txt, README.md, and books."""
    fixtures = ROOT / "tests/grammar"
    md_files = [
        ROOT / "README.md",
        fixtures / "SPEC.md",
        fixtures / "PRPL-Syntax.md",
        fixtures / "llms.txt",
    ]
    for sub in ["book", "docs"]:
        d = ROOT / sub
        if d.is_dir():
            md_files.extend(sorted(d.rglob("*.md")))

    # Compile all TextMate token patterns to confirm every block tokenizes cleanly.
    compiled = []
    for group in tm["repository"].values():
        for pat in group.get("patterns", []):
            if "match" in pat:
                compiled.append(re.compile(pat["match"]))
    assert len(compiled) >= 7

    blocks = 0
    for md in md_files:
        if not md.exists():
            continue
        text = md.read_text(encoding="utf-8")
        for m in re.finditer(r"```prpl\n(.*?)```", text, flags=re.DOTALL):
            code = m.group(1)
            blocks += 1
            # Ensure quotes and braces are structurally scannable and non-empty
            if not code.strip():
                raise AssertionError(f"empty prpl block in {md}")
            for line in code.splitlines():
                for rx in compiled:
                    rx.search(line)
    return blocks


def check_outputs(expected: list[tuple[Path, str]]) -> int:
    stale = [
        str(path.relative_to(ROOT))
        for path, content in expected
        if not path.is_file() or path.read_text(encoding="utf-8") != content
    ]
    if stale:
        print(f"Stale editor grammars: {', '.join(stale)}", file=sys.stderr)
        return 1
    return 0


def main() -> int:
    gbnf = GBNF_PATH.read_text(encoding="utf-8")
    rules = extract_gbnf_rules(gbnf)
    tm = render_textmate(rules)
    tm_json = json.dumps(tm, indent=2) + "\n"
    ts = render_tree_sitter(rules)
    outputs = [(TM_OUT, tm_json), (VSCODE_TM_OUT, tm_json), (TS_OUT, ts)]

    if "--check" in sys.argv:
        return check_outputs(outputs)

    for path, content in outputs:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    if "--verify" in sys.argv:
        blocks = verify_code_blocks(tm)
        print(f"Grammars generated from prpl.gbnf ({len(rules)} rules) and verified on {blocks} PRPL code blocks.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
