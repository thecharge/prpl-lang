# assert does not end a function

A function that ends with `assert` can still reach its end without a value. So it gives E007.

## Recipe

```python
def assert_does_not_end_a_function(doc):
    codes = doc.show("codes", diagnostics("fn f(n: int): int {\n    assert(n > 0)\n}\nprint(f(1))\n"))
    assert codes == ["E007"], codes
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
codes: ['E007']
```

---

Verified by the test `assert_does_not_end_a_function` in `test_integration.py` (line 109). Tier: integration. It passed with every other test of the VM. Fingerprint: `169d973fd012`.

Back: [Outside text cannot reach a database](../../02-integration/01-checker/03-taint.md) · Next: [Both memory backends agree](../../02-integration/02-runtime/01-backends-agree.md)
