# The editor shows checker errors

The language server runs the real checker on the unsaved text. So the editor and `prpl check` agree.

## Recipe

```python
def lsp_reports_checker_errors(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "let n = 1\nn = 2\nprint(doub(n))\n")
    diags = [(d["code"], d["range"]["start"]["line"] + 1) for d in lsp.diagnostics(uri)]
    lsp.close()
    doc.show("errors (code, line)", diags)
    assert diags == [("E003", 2), ("E002", 3)]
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


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

## Output

```console
errors (code, line): [('E003', 2), ('E002', 3)]
```

---

Verified by the test `lsp_reports_checker_errors` in `test_lsp.py` (line 16). Tier: integration. It passed with every other test of the VM. Fingerprint: `a70722e3405a`.

Back: [Names are private by default](../../02-integration/03-packages/02-private-by-default.md) · Next: [Completion knows the package](../../02-integration/04-language-server/02-completion.md)
