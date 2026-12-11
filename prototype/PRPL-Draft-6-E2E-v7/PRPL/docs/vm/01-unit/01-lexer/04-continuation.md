# A line can continue

A line that ends with `+` goes on to the next line.
A next line that starts with `|>` also continues the line.

## Recipe

```python
def lines_join_after_operators(doc):
    toks = tokens("let x = 1 +\n    2\nlet y = xs\n    |> sum()")
    doc.show("tokens", toks)
    assert toks.count(("KW", "let")) == 2
```

## Helpers

The recipe uses these factories from `factories.py`.

```python
def tokens(src):
    """Lex PRPL text. Returns (kind, value) pairs without line breaks."""
    return [(t.kind, t.val) for t in join_lines(lex(src)) if t.kind not in ("NL", "EOF")]
```

## Output

```console
tokens: [('KW', 'let'), ('NAME', 'x'), ('OP', '='), ('NUM', 1), ('OP', '+'), ('NUM', 2), ('KW', 'let'), ('NAME', 'y'), ('OP', '='), ('NAME', 'xs'), ('OP', '|>'), ('NAME', 'sum'), ('OP', '('), ('OP', ')')]
```

---

Verified by the test `lines_join_after_operators` in `test_unit.py` (line 39). Tier: unit. It passed with every other test of the VM. Fingerprint: `813167d4abb5`.

Back: [Keywords are reserved](../../01-unit/01-lexer/03-keywords.md) · Next: [Math comes before comparison](../../01-unit/02-parser/01-precedence.md)
