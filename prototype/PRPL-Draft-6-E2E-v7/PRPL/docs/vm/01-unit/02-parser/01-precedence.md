# Math comes before comparison

`a + b * 2 > c` groups as `(a + (b * 2)) > c`.

## Recipe

```python
def math_binds_tighter_than_compare(doc):
    e = first_expr("a + b * 2 > c")
    doc.show("top", e.op)
    doc.show("left", e.left.op)
    doc.show("left.right", e.left.right.op)
    assert (e.op, e.left.op, e.left.right.op) == (">", "+", "*")
```

## Helpers

The recipe uses these factories from `factories.py`.

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")


def first_expr(src):
    """Parse one line and return the expression of its first statement."""
    item = program(src).items[0]
    return getattr(item, "expr", None) or getattr(item, "value", None)
```

## Output

```console
top: >
left: +
left.right: *
```

---

Verified by the test `math_binds_tighter_than_compare` in `test_unit.py` (line 49). Tier: unit. It passed with every other test of the VM. Fingerprint: `42d783c875d4`.

Back: [A line can continue](../../01-unit/01-lexer/04-continuation.md) · Next: [Three forms of for](../../01-unit/02-parser/02-for-forms.md)
