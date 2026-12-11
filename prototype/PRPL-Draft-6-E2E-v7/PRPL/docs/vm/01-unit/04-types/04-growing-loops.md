# Values that pile up in a loop

Warning W003: a loop gives a `let mut` from outside it a new list or record each round.
The region keeps every old value until its block ends. A ring keeps memory flat.

## Recipe

```python
def values_that_pile_up_in_a_loop(doc):
    failures = []
    for name, body, want in GROWS:
        got = warning_codes(HEAD + "fn t() {\n" + "\n".join("    " + line for line in body.split("\n")) + "\n}\nprint(1)\n")
        ok = got == want
        doc.show(name, f"{'ok' if ok else 'WRONG'} {got or 'no warnings'}")
        if not ok:
            failures.append(f"{name}: want {want}, got {got}")
    assert not failures, "; ".join(failures)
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


def warning_codes(src, level=2):
    """Static warning codes for one program, sorted."""
    from prplvm.cli import compile_all

    _, _, _, warnings = compile_all(source_file(src), level)
    return sorted({w.code for w in warnings})
```

## Output

```console
a record replaced in a loop: ok ['W003']
a list grown in a loop: ok ['W003']
a number in a loop: ok no warnings
made inside the loop: ok no warnings
outside any loop: ok no warnings
a ring instead: ok no warnings
```

---

Verified by the test `values_that_pile_up_in_a_loop` in `test_typecheck.py` (line 335). Tier: unit. It passed with every other test of the VM. Fingerprint: `4124804e374d`.

Back: [Messages name both types](../../01-unit/04-types/03-messages.md) · Next: [A let value cannot change](../../02-integration/01-checker/01-let-is-constant.md)
