# Both memory backends agree

The tree and slab backends must print the same text. Only time and memory may differ.

## Recipe

```python
def backends_give_the_same_output(doc):
    src = "let xs = for i in 0..50 {\n    yield [i, i * i]\n}\nprint(len(xs))\nprint(xs[49])\n"
    tree = doc.show("tree", execute(src, memory="tree"))
    slab = doc.show("slab", execute(src, memory="slab"))
    assert tree == slab == "50\n[49, 2401]\n"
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
tree: 50
[49, 2401]

slab: 50
[49, 2401]
```

---

Verified by the test `backends_give_the_same_output` in `test_integration.py` (line 37). Tier: integration. It passed with every other test of the VM. Fingerprint: `1bbd4045c0e9`.

Back: [assert does not end a function](../../02-integration/01-checker/04-assert-is-not-return.md) · Next: [Parallel loops give the same list every time](../../02-integration/02-runtime/02-cap-is-deterministic.md)
