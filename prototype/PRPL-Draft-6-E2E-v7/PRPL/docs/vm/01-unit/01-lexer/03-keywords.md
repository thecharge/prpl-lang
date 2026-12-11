# Keywords are reserved

A keyword cannot be a name. The lexer marks it as a keyword, not a name.

## Recipe

```python
def keywords_are_reserved(doc):
    toks = doc.show("tokens", tokens("let mut cap = 5"))
    assert ("KW", "mut") in toks and ("KW", "cap") in toks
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
tokens: [('KW', 'let'), ('KW', 'mut'), ('KW', 'cap'), ('OP', '='), ('NUM', 5)]
```

---

Verified by the test `keywords_are_reserved` in `test_unit.py` (line 31). Tier: unit. It passed with every other test of the VM. Fingerprint: `cde2fbcc097d`.

Back: [A unit sticks to its number](../../01-unit/01-lexer/02-units.md) · Next: [A line can continue](../../01-unit/01-lexer/04-continuation.md)
