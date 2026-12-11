# cap takes a number or auto

`cap 4` and `cap auto` are valid. A name after `cap` is an error.
The mutation tests found that no test checked this.

## Recipe

```python
def cap_takes_a_number_or_auto(doc):
    from prplvm.errors import CompileError

    program("for x in xs cap 4 {\n    skip\n}\nfor x in xs cap auto {\n    skip\n}\n")
    try:
        program("for x in xs cap n {\n    skip\n}\n")
        raise AssertionError("cap n parsed")
    except CompileError as e:
        doc.show("cap n", e.code)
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
cap n: E001
```

---

Verified by the test `cap_takes_a_number_or_auto` in `test_unit.py` (line 117). Tier: unit. It passed with every other test of the VM. Fingerprint: `0890ec04bc72`.

Back: [Comparisons do not chain](../../01-unit/02-parser/03-chained-compare.md) · Next: [is comes before &&](../../01-unit/02-parser/05-is-before-and.md)
