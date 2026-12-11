# A let value cannot change

The checker stops a change to a value without `mut`. The code is E003.

## Recipe

```python
def let_cannot_change(doc):
    codes = doc.show("codes", diagnostics("let n = 1\nn = 2\n"))
    assert codes == ["E003"]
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
codes: ['E003']
```

---

Verified by the test `let_cannot_change` in `test_integration.py` (line 7). Tier: integration. It passed with every other test of the VM. Fingerprint: `fd20abc78acb`.

Back: [Values that pile up in a loop](../../01-unit/04-types/04-growing-loops.md) · Next: [Parallel rounds cannot share a value](../../02-integration/01-checker/02-cap-shared-write.md)
