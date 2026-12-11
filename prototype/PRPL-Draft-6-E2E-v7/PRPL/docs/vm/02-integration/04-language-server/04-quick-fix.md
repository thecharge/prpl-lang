# Quick fixes come from the checker

When `prpl check` has a patch, the editor offers it as a quick fix.

## Recipe

```python
def lsp_offers_the_checker_patch(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "let n = 1\nn = 2\n")
    diags = lsp.diagnostics(uri)
    actions = lsp.request(
        "textDocument/codeAction", {"textDocument": {"uri": uri}, "range": diags[0]["range"], "context": {"diagnostics": diags}}
    )
    lsp.close()
    edit = actions[0]["edit"]["changes"][uri][0]
    doc.show("title", actions[0]["title"])
    doc.show("new line 1", edit["newText"])
    assert edit["newText"] == "let mut n = 1"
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
title: Fix: On line 1, write let mut n.
new line 1: let mut n = 1
```

---

Verified by the test `lsp_offers_the_checker_patch` in `test_lsp.py` (line 65). Tier: integration. It passed with every other test of the VM. Fingerprint: `bc5aba4f67ff`.

Back: [Hover and go to definition](../../02-integration/04-language-server/03-hover-and-definition.md) · Next: [Hover shows the inferred type](../../02-integration/04-language-server/05-inferred-types.md)
