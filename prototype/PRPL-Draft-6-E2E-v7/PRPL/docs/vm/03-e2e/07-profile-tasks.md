# Each cap round is one task

`prpl profile` counts the main task and one task per round of a `cap` loop.

## Recipe

```python
def profile_counts_one_task_per_round(doc):
    src = "let xs = for i in 0..10 cap 2 {\n    yield i\n}\nprint(len(xs))\n"
    out = prpl("profile", source_file(src), "--level", "2")[1]
    line = next(x.strip() for x in out.splitlines() if "tasks:" in x)
    doc.show("profile", line)
    assert line == "tasks: 11, cap loops: 1"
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
profile: tasks: 11, cap loops: 1
```

---

Verified by the test `profile_counts_one_task_per_round` in `test_e2e.py` (line 81). Tier: e2e. It passed with every other test of the VM. Fingerprint: `a2c13f96ed9c`.

Back: [The AST counts lines exactly](../03-e2e/06-ast-metrics.md)
