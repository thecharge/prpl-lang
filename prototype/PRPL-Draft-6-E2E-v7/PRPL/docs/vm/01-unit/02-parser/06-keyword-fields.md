# A field name can be a keyword

After a dot, a keyword is a field name. So `job.type` and `trip.in` work.

## Recipe

```python
def a_field_name_can_be_a_keyword(doc):
    e = first_expr("job.type")
    doc.show("kind", e.kind)
    doc.show("field", e.name)
    assert e.kind == "Field" and e.name == "type"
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
kind: Field
field: type
```

---

Verified by the test `a_field_name_can_be_a_keyword` in `test_unit.py` (line 144). Tier: unit. It passed with every other test of the VM. Fingerprint: `5a070548be93`.

Back: [is comes before &&](../../01-unit/02-parser/05-is-before-and.md) · Next: [Values print the way you write them](../../01-unit/03-values/01-show.md)
