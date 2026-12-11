# One canonical form

`prpl fmt --check` fails on code that is not in the one canonical form.

## Recipe

```python
def fmt_finds_non_canonical_code(doc):
    good = prpl("fmt", source_file("let x = 1\n"), "--check")[0]
    bad = prpl("fmt", source_file("let x=1\n"), "--check")[0]
    doc.show("canonical", good)
    doc.show("not canonical", bad)
    assert good == 0 and bad != 0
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


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

## Output

```console
canonical: 0
not canonical: 1
```

---

Verified by the test `fmt_finds_non_canonical_code` in `test_e2e.py` (line 32). Tier: e2e. It passed with every other test of the VM. Fingerprint: `a67c3fcd5dc0`.

Back: [Diagnostics are data](../03-e2e/02-check-json.md) · Next: [A proof finds the bad case](../03-e2e/04-prove.md)
