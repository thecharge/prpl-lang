# Outside text cannot reach a database

Text from outside the program is tainted. A query built from it gives E016.

## Recipe

```python
def tainted_text_cannot_reach_a_sink(doc):
    src = (
        'use "std/db"\n'
        'let wanted = env("USER_ID") or "1"\n'
        'let rows = db.query("SELECT * FROM users WHERE id = {wanted}") or exit "no"\n'
        "print(len(rows))\n"
    )
    codes = doc.show("codes", diagnostics(src))
    assert codes == ["E016"], codes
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
codes: ['E016']
```

---

Verified by the test `tainted_text_cannot_reach_a_sink` in `test_integration.py` (line 23). Tier: integration. It passed with every other test of the VM. Fingerprint: `1eaec4669aaa`.

Back: [Parallel rounds cannot share a value](../../02-integration/01-checker/02-cap-shared-write.md) · Next: [assert does not end a function](../../02-integration/01-checker/04-assert-is-not-return.md)
