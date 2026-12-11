# Completion knows the package

Completion offers keywords, built-ins, snippets, and the names of every file in the package.

## Recipe

```python
def lsp_completes_names(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", 'use "std/http"\nprint(do)\nlet s = Shape.\nhttp.\n')
    labels = {
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 1, "character": 8}})
    }
    variants = [
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 2, "character": 14}})
    ]
    members = [
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 3, "character": 5}})
    ]
    lsp.close()
    doc.show("has double, for, print, doc test", sorted({"double", "for", "print", "doc test"} & labels))
    doc.show("after Shape.", variants)
    doc.show("after http.", members)
    assert {"double", "for", "print", "doc test"} <= labels and variants == ["Circle", "Square"] and members == ["get"]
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
has double, for, print, doc test: ['doc test', 'double', 'for', 'print']
after Shape.: ['Circle', 'Square']
after http.: ['get']
```

---

Verified by the test `lsp_completes_names` in `test_lsp.py` (line 28). Tier: integration. It passed with every other test of the VM. Fingerprint: `356d27bd15a7`.

Back: [The editor shows checker errors](../../02-integration/04-language-server/01-diagnostics.md) · Next: [Hover and go to definition](../../02-integration/04-language-server/03-hover-and-definition.md)
