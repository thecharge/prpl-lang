# The AST counts lines exactly

`prpl ast --json` gives each function its line count, from `fn` to the closing brace.

## Recipe

```python
def ast_json_counts_lines(doc):
    src = "fn f(n: int): int {\n    let m = n + 1\n    return m\n}\nprint(f(1))\n"
    meta = json.loads(prpl("ast", source_file(src), "--json")[1])[0]["meta"]
    doc.show("lines", meta["lines"])
    doc.show("complexity", meta["complexity"])
    assert meta["lines"] == 4 and meta["complexity"] == 1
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
lines: 4
complexity: 1
```

---

Verified by the test `ast_json_counts_lines` in `test_e2e.py` (line 70). Tier: e2e. It passed with every other test of the VM. Fingerprint: `a4b006baf774`.

Back: [The book comes from passing tests](../03-e2e/05-doc.md) · Next: [Each cap round is one task](../03-e2e/07-profile-tasks.md)
