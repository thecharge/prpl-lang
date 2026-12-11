# Hover and go to definition

Hover shows the signature and the `///` text of a function. Go to definition opens the file and line.

## Recipe

```python
def lsp_hover_and_definition(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "print(double(2))\n")
    pos = {"textDocument": {"uri": uri}, "position": {"line": 0, "character": 8}}
    hover = lsp.request("textDocument/hover", pos)["contents"]["value"]
    where = lsp.request("textDocument/definition", pos)
    lsp.close()
    doc.show("hover", hover.replace("\n", " | "))
    doc.show("definition", f"{where['uri'].rsplit('/', 1)[1]} line {where['range']['start']['line'] + 1}")
    assert "export fn double(n: int): int" in hover and "Doubles a number." in hover and where["uri"].endswith("util.prpl")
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
hover: ```prpl | export fn double(n: int): int | ``` |  | Doubles a number. |  | util.prpl, line 2
definition: util.prpl line 2
```

---

Verified by the test `lsp_hover_and_definition` in `test_lsp.py` (line 50). Tier: integration. It passed with every other test of the VM. Fingerprint: `208b13501229`.

Back: [Completion knows the package](../../02-integration/04-language-server/02-completion.md) · Next: [Quick fixes come from the checker](../../02-integration/04-language-server/04-quick-fix.md)
