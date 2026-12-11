# is comes before &&

`a is Shape.Circle(r) && r > 1` groups as `(a is ...) && (r > 1)`.
The mutation tests found that no test checked this.

## Recipe

```python
def is_binds_tighter_than_and(doc):
    e = first_expr("a is Shape.Circle(r) && r > 1")
    doc.show("top", e.op)
    doc.show("left", e.left.kind)
    assert e.op == "&&" and e.left.kind == "Is"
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
top: &&
left: Is
```

---

Verified by the test `is_binds_tighter_than_and` in `test_unit.py` (line 133). Tier: unit. It passed with every other test of the VM. Fingerprint: `97441f2fe18e`.

Back: [cap takes a number or auto](../../01-unit/02-parser/04-cap-needs-a-number.md) · Next: [A field name can be a keyword](../../01-unit/02-parser/06-keyword-fields.md)
