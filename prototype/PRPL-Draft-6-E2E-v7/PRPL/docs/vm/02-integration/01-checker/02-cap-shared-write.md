# Parallel rounds cannot share a value

A `cap` loop that changes an outside value gives E004. Rounds would race.

## Recipe

```python
def cap_loop_cannot_write_outside(doc):
    codes = doc.show("codes", diagnostics("let mut total = 0\nfor i in 0..4 cap 2 {\n    total += i\n}\n"))
    assert codes == ["E004"]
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


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]
```

## Output

```console
codes: ['E004']
```

---

Verified by the test `cap_loop_cannot_write_outside` in `test_integration.py` (line 15). Tier: integration. It passed with every other test of the VM. Fingerprint: `199d9dd11c0c`.

Back: [A let value cannot change](../../02-integration/01-checker/01-let-is-constant.md) · Next: [Outside text cannot reach a database](../../02-integration/01-checker/03-taint.md)
