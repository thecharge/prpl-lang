# Messages name both types

A type error says what was expected and what came. Units are written the way you write them.

## Recipe

```python
def type_messages_name_both_types(doc):
    msgs = type_messages("fn t() {\n    let v: float<m/s> = 2.0<m>\n    let w: float<m/s^2> = 1.0<s>\n}\nprint(1)\n")
    for m in msgs:
        doc.show("message", m)
    assert msgs == ["expected float<m/s>, got float<m>", "expected float<m/s^2>, got float<s>"], msgs
```

## Helpers

The recipe uses these factories from `factories.py`.

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def type_messages(src, level=2):
    """The first line of each static error message."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.message for e in errors]
```

## Output

```console
message: expected float<m/s>, got float<m>
message: expected float<m/s^2>, got float<s>
```

---

Verified by the test `type_messages_name_both_types` in `test_typecheck.py` (line 315). Tier: unit. It passed with every other test of the VM. Fingerprint: `8c084d8e0be8`.

Back: [Narrowing, returns, generics, and overloads](../../01-unit/04-types/02-narrowing.md) · Next: [Values that pile up in a loop](../../01-unit/04-types/04-growing-loops.md)
