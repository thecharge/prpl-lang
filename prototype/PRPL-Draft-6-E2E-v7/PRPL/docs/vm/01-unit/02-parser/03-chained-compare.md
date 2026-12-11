# Comparisons do not chain

`a < b < c` is an error with a fix. Write `a < b && b < c` instead.

## Recipe

```python
def comparisons_do_not_chain(doc):
    from prplvm.errors import CompileError

    try:
        program("let ok = a < b < c")
        raise AssertionError("it parsed")
    except CompileError as e:
        doc.show("code", e.code)
        doc.show("fix", e.fix)
        assert e.code == "E001"
```

## Helpers

The recipe uses these factories from `factories.py`.

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")
```

## Output

```console
code: E001
fix: Write a < b && b < c.
```

---

Verified by the test `comparisons_do_not_chain` in `test_unit.py` (line 72). Tier: unit. It passed with every other test of the VM. Fingerprint: `e002cf11449f`.

Back: [Three forms of for](../../01-unit/02-parser/02-for-forms.md) · Next: [cap takes a number or auto](../../01-unit/02-parser/04-cap-needs-a-number.md)
