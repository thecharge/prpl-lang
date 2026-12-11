# Cleanup runs in reverse order

`defer` lines run when the block ends. The last one runs first.

## Recipe

```python
def defer_runs_last_first(doc):
    src = 'fn work() {\n    defer print("first defer")\n    defer print("second defer")\n    print("body")\n}\nwork()\n'
    out = doc.show("output", execute(src).splitlines())
    assert out == ["body", "second defer", "first defer"]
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
output: ['body', 'second defer', 'first defer']
```

---

Verified by the test `defer_runs_last_first` in `test_integration.py` (line 66). Tier: integration. It passed with every other test of the VM. Fingerprint: `614d1c5cd74c`.

Back: [Overflow stops the program](../../02-integration/02-runtime/03-overflow.md) · Next: [Files in one folder are one package](../../02-integration/03-packages/01-two-files-one-package.md)
