# Files in one folder are one package

A function in one file can call a function in another file of the same folder.

## Recipe

```python
def files_in_a_folder_share_names(doc):
    root = project(
        {
            "pkg.toml": '[package]\nname = "app"\nlevel = 2\n',
            "main.prpl": 'print(greet("Ana"))\n',
            "greet.prpl": 'fn greet(n: text): text {\n    return "Hi {n}"\n}\n',
        }
    )
    code, out, err = prpl("run", root + "/main.prpl")
    doc.show("exit", code)
    doc.show("output", out.strip())
    assert code == 0 and out == "Hi Ana\n", err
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


def project(files):
    """Write a folder of files. `files` maps a relative path to its text. Returns the folder."""
    root = tempfile.mkdtemp(prefix="prpl-proj-")
    for rel, text in files.items():
        source_file(text, root, rel)
    return root


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

## Output

```console
exit: 0
output: Hi Ana
```

---

Verified by the test `files_in_a_folder_share_names` in `test_integration.py` (line 75). Tier: integration. It passed with every other test of the VM. Fingerprint: `5522ba00eca9`.

Back: [Cleanup runs in reverse order](../../02-integration/02-runtime/04-defer-order.md) · Next: [Names are private by default](../../02-integration/03-packages/02-private-by-default.md)
