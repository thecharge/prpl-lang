# The book comes from passing tests

`prpl doc --check` on the PRPL book shows that every page matches a passing test.

## Recipe

```python
def doc_writes_pages_only_from_passing_tests(doc):
    import os

    book = os.path.join(os.path.dirname(__file__), "..", "..", "book")
    code, out, _ = prpl("doc", book, "--check")
    doc.show("exit", code)
    doc.show("result", out.strip())
    assert code == 0
```

## Helpers

The recipe uses these factories from `factories.py`.

```python
def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

## Output

```console
exit: 0
result: The docs match the tests.
```

---

Verified by the test `doc_writes_pages_only_from_passing_tests` in `test_e2e.py` (line 57). Tier: e2e. It passed with every other test of the VM. Fingerprint: `0b308230f68d`.

Back: [A proof finds the bad case](../03-e2e/04-prove.md) · Next: [The AST counts lines exactly](../03-e2e/06-ast-metrics.md)
