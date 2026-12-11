"""Integration tests for the language server, as an editor talks to it."""

from factories import lsp_session
from kit import case

PKG = {
    "pkg.toml": '[package]\nname = "app"\nlevel = 2\n',
    "util.prpl": (
        "/// Doubles a number.\nexport fn double(n: int): int {\n    return n * 2\n}\n\n"
        "enum Shape {\n    Circle(float)\n    Square(float)\n}\n"
    ),
    "main.prpl": "print(double(2))\n",
}


@case("02-integration/04-language-server/01-diagnostics", "integration")
def lsp_reports_checker_errors(doc):
    """# The editor shows checker errors
    The language server runs the real checker on the unsaved text. So the editor and `prpl check` agree."""
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "let n = 1\nn = 2\nprint(doub(n))\n")
    diags = [(d["code"], d["range"]["start"]["line"] + 1) for d in lsp.diagnostics(uri)]
    lsp.close()
    doc.show("errors (code, line)", diags)
    assert diags == [("E003", 2), ("E002", 3)]


@case("02-integration/04-language-server/02-completion", "integration")
def lsp_completes_names(doc):
    """# Completion knows the package
    Completion offers keywords, built-ins, snippets, and the names of every file in the package."""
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


@case("02-integration/04-language-server/03-hover-and-definition", "integration")
def lsp_hover_and_definition(doc):
    """# Hover and go to definition
    Hover shows the signature and the `///` text of a function. Go to definition opens the file and line."""
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "print(double(2))\n")
    pos = {"textDocument": {"uri": uri}, "position": {"line": 0, "character": 8}}
    hover = lsp.request("textDocument/hover", pos)["contents"]["value"]
    where = lsp.request("textDocument/definition", pos)
    lsp.close()
    doc.show("hover", hover.replace("\n", " | "))
    doc.show("definition", f"{where['uri'].rsplit('/', 1)[1]} line {where['range']['start']['line'] + 1}")
    assert "export fn double(n: int): int" in hover and "Doubles a number." in hover and where["uri"].endswith("util.prpl")


@case("02-integration/04-language-server/04-quick-fix", "integration")
def lsp_offers_the_checker_patch(doc):
    """# Quick fixes come from the checker
    When `prpl check` has a patch, the editor offers it as a quick fix."""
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


@case("02-integration/04-language-server/05-inferred-types", "integration")
def lsp_hover_shows_inferred_types(doc):
    """# Hover shows the inferred type
    The static checker gives every name a type. Hover shows the type, even when the code does not write it."""
    root, lsp = lsp_session(PKG)
    src = "fn demo(): int {\n    let xs = [1, 2, 3] |> map(n => n * 2) |> collect()\n    let first = xs[0]\n    return first\n}\n"
    uri = lsp.open(root + "/main.prpl", src)
    xs = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 2, "character": 17}})
    first = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 3, "character": 12}})
    lsp.close()
    doc.show("xs", xs["contents"]["value"].splitlines()[1])
    doc.show("first", first["contents"]["value"].splitlines()[1])
    assert "xs: int[]" in xs["contents"]["value"] and "first: int" in first["contents"]["value"]
