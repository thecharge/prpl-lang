# A proof finds the bad case

`prpl prove` says "proved" or gives the exact values that break the claim.

## Recipe

```python
def prove_finds_a_counterexample(doc):
    src = (
        "fn twice(n: int): int {\n    return n * 2\n}\n"
        'prove "twice is bigger" {\n    let n: int(0, 100) = any()\n    assert(twice(n) > n)\n}\n'
    )
    code, out, _ = prpl("prove", source_file(src), "--level", "2")
    doc.show("exit", code)
    doc.show("report", out.strip().splitlines()[0])
    assert code != 0 and "n = 0" in out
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
exit: 1
report: FAILED twice is bigger (line 4)
```

---

Verified by the test `prove_finds_a_counterexample` in `test_e2e.py` (line 43). Tier: e2e. It passed with every other test of the VM. Fingerprint: `23a834fa81c6`.

Back: [One canonical form](../03-e2e/03-fmt.md) · Next: [The book comes from passing tests](../03-e2e/05-doc.md)
