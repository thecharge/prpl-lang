# Exit codes say what happened

0 is success. 1 is `exit`. 2 is a fault. 3 is a compile error.

## Recipe

```python
def exit_codes_say_what_happened(doc):
    cases = {"ok": 'print("hi")\n', "exit": 'exit "stop here"\n', "fault": 'assert(false, "no")\n', "compile": "let n = 1\nn = 2\n"}
    got = {}
    for name, src in cases.items():
        got[name] = prpl("run", source_file(src), "--level", "2")[0]
    doc.show("codes", got)
    assert got == {"ok": 0, "exit": 1, "fault": 2, "compile": 3}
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
codes: {'ok': 0, 'exit': 1, 'fault': 2, 'compile': 3}
```

---

Verified by the test `exit_codes_say_what_happened` in `test_e2e.py` (line 9). Tier: e2e. It passed with every other test of the VM. Fingerprint: `cccf360d9a16`.

Back: [Hover shows the inferred type](../02-integration/04-language-server/05-inferred-types.md) · Next: [Diagnostics are data](../03-e2e/02-check-json.md)
