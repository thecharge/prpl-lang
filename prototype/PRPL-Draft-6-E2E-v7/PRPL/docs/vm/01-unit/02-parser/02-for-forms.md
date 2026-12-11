# Three forms of for

`for x in xs` walks a list. `for test` repeats while true. Plain `for` repeats forever.

## Recipe

```python
def three_forms_of_for(doc):
    prog = program("for x in xs {\n    skip\n}\nfor n < 3 {\n    stop\n}\nfor {\n    stop\n}\n")
    kinds = []
    for item in prog.items:
        kinds.append(item.form)
    doc.show("forms", kinds)
    assert len(set(kinds)) == 3, kinds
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
forms: ['each', 'cond', 'forever']
```

---

Verified by the test `three_forms_of_for` in `test_unit.py` (line 60). Tier: unit. It passed with every other test of the VM. Fingerprint: `0906b7746d07`.

Back: [Math comes before comparison](../../01-unit/02-parser/01-precedence.md) · Next: [Comparisons do not chain](../../01-unit/02-parser/03-chained-compare.md)
