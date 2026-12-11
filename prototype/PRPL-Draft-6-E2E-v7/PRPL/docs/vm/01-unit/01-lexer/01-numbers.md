# Numbers can have underscores

The lexer drops `_` inside numbers. So `1_000` is one thousand.
Hex and binary numbers become whole numbers too.

## Recipe

```python
def numbers_drop_underscores(doc):
    toks = doc.show("tokens", tokens("let n = 1_000 + 0xFF + 0b101 + 2.5"))
    nums = [v for k, v in toks if k == "NUM"]
    assert nums == [1000, 255, 5, 2.5], nums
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
tokens: [('KW', 'let'), ('NAME', 'n'), ('OP', '='), ('NUM', 1000), ('OP', '+'), ('NUM', 255), ('OP', '+'), ('NUM', 5), ('OP', '+'), ('NUM', 2.5)]
```

---

Verified by the test `numbers_drop_underscores` in `test_unit.py` (line 8). Tier: unit. It passed with every other test of the VM. Fingerprint: `86d417003ffc`.

Next: [A unit sticks to its number](../../01-unit/01-lexer/02-units.md)
