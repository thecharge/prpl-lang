# Names are private by default

Another package can use only names marked `export`. Other names give E002.

## Recipe

```python
def names_are_private_by_default(doc):
    root = project(
        {
            "pkg.toml": '[package]\nname = "app"\nlevel = 2\n',
            "main.prpl": 'use "app/tools"\nprint(tools.hidden())\n',
            "tools/a.prpl": "fn hidden(): int {\n    return 1\n}\n",
        }
    )
    code, out, err = prpl("run", root + "/main.prpl")
    doc.show("exit", code)
    doc.show("first line", err.splitlines()[0].split(": ", 1)[1])
    assert code == 3 and "E002" in err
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
exit: 3
first line: E002: tools.hidden is not defined (line 2)
```

---

Verified by the test `names_are_private_by_default` in `test_integration.py` (line 92). Tier: integration. It passed with every other test of the VM. Fingerprint: `5483a47bde11`.

Back: [Files in one folder are one package](../../02-integration/03-packages/01-two-files-one-package.md) · Next: [The editor shows checker errors](../../02-integration/04-language-server/01-diagnostics.md)
