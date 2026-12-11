# Overflow stops the program

A whole number that grows past its limit is a fault, F002. It never wraps silently.

## Recipe

```python
def overflow_is_a_fault(doc):
    code = doc.show("result", execute("let n: i8 = 120\nlet m = n + 10\nprint(m)\n", level=3))
    assert code == "F002"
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


def execute(src, level=2, memory="auto", seed=0):
    """Run PRPL text in the VM. Returns what it printed, or the fault code."""
    from prplvm.cli import compile_all, bind_imports
    from prplvm.interp import Interp
    from prplvm.errors import Fault

    loader, entry, errors, _ = compile_all(source_file(src), level)
    assert not errors, [e.render() for e in errors]
    out = io.StringIO()
    vm = Interp(out, io.StringIO(), level=level, memory=memory, seed=seed)
    bind_imports(vm, loader)
    try:
        for pkg in loader.order:
            vm.load_package(pkg, run_top=pkg is entry)
        vm.run_entry(entry)
    except Fault as f:
        return f.code
    return out.getvalue()
```

## Output

```console
result: F002
```

---

Verified by the test `overflow_is_a_fault` in `test_integration.py` (line 58). Tier: integration. It passed with every other test of the VM. Fingerprint: `9d7d2cf89c2a`.

Back: [Parallel loops give the same list every time](../../02-integration/02-runtime/02-cap-is-deterministic.md) · Next: [Cleanup runs in reverse order](../../02-integration/02-runtime/04-defer-order.md)
