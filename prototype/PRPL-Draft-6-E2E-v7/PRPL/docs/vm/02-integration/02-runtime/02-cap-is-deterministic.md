# Parallel loops give the same list every time

The scheduler seed changes the order of work. It never changes the result.

## Recipe

```python
def cap_gives_the_same_list_for_any_seed(doc):
    src = "let xs = for i in 0..8 cap 4 {\n    sleep(10 * (8 - i))\n    yield i * 3\n}\nprint(xs)\n"
    outs = {execute(src, seed=s) for s in range(5)}
    doc.show("different outputs over 5 seeds", len(outs))
    doc.show("output", outs.pop())
    assert len(outs) == 0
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
different outputs over 5 seeds: 1
output: [0, 3, 6, 9, 12, 15, 18, 21]
```

---

Verified by the test `cap_gives_the_same_list_for_any_seed` in `test_integration.py` (line 47). Tier: integration. It passed with every other test of the VM. Fingerprint: `66c410da4f83`.

Back: [Both memory backends agree](../../02-integration/02-runtime/01-backends-agree.md) · Next: [Overflow stops the program](../../02-integration/02-runtime/03-overflow.md)
