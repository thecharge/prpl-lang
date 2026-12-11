# Hover shows the inferred type

The static checker gives every name a type. Hover shows the type, even when the code does not write it.

## Recipe

```python
def lsp_hover_shows_inferred_types(doc):
    root, lsp = lsp_session(PKG)
    src = "fn demo(): int {\n    let xs = [1, 2, 3] |> map(n => n * 2) |> collect()\n    let first = xs[0]\n    return first\n}\n"
    uri = lsp.open(root + "/main.prpl", src)
    xs = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 2, "character": 17}})
    first = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 3, "character": 12}})
    lsp.close()
    doc.show("xs", xs["contents"]["value"].splitlines()[1])
    doc.show("first", first["contents"]["value"].splitlines()[1])
    assert "xs: int[]" in xs["contents"]["value"] and "first: int" in first["contents"]["value"]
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

## Output

```console
xs: xs: int[]
first: first: int
```

---

Verified by the test `lsp_hover_shows_inferred_types` in `test_lsp.py` (line 82). Tier: integration. It passed with every other test of the VM. Fingerprint: `870b83391ce4`.

Back: [Quick fixes come from the checker](../../02-integration/04-language-server/04-quick-fix.md) · Next: [Exit codes say what happened](../../03-e2e/01-exit-codes.md)
