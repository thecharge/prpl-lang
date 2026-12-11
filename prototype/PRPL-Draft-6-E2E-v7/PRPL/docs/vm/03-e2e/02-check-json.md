# Diagnostics are data

`prpl check --json` gives each problem with a code, file, line, message, why, and fix.

## Recipe

```python
def check_json_has_every_field(doc):
    code, out, _ = prpl("check", source_file("let n = 1\nn = 2\n"), "--json")
    d = json.loads(out)[0]
    doc.show("keys", sorted(d))
    doc.show("code", d["code"])
    assert {"code", "file", "line", "message", "why", "fix"} <= set(d) and code == 3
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
keys: ['code', 'file', 'fix', 'line', 'message', 'why']
code: E003
```

---

Verified by the test `check_json_has_every_field` in `test_e2e.py` (line 21). Tier: e2e. It passed with every other test of the VM. Fingerprint: `72b5fc2e5870`.

Back: [Exit codes say what happened](../03-e2e/01-exit-codes.md) · Next: [One canonical form](../03-e2e/03-fmt.md)
