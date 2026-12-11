"""`prpl lsp`: a Language Server Protocol server for PRPL over stdio (backlog B-TOOL-1).

It uses the real checker for diagnostics, so the editor and `prpl check` always agree.
Features: diagnostics, completion, hover, go to definition, document symbols, and quick fixes from `check` patches.
"""

import io
import json
import os
import re
import shutil
import tempfile
import threading
from urllib.parse import unquote, urlparse

from .lexer import KEYWORDS

SEVERITY = {"error": 1, "warning": 2}
CONTEXTUAL = ["auto", "check", "_"]
KEYWORD_DOCS = {
    "let": "Gives a value a name. The value never changes. Add `mut` to change it.",
    "mut": "Marks a value or parameter that can change.",
    "fn": "Makes a function. `fn name(a: int): int { ... }`",
    "return": "Ends the function and gives back a value.",
    "if": "Runs a block when the test is true. `else` gives another path.",
    "else": "The other path of an `if`.",
    "is": "Asks what a value is: `x is Shape.Circle(r)`, `x is null`, `x is ValidationError`.",
    "for": "The only loop. `for x in xs`, `for test`, or plain `for` forever. Add `cap N` to run rounds at once.",
    "in": "Separates the name from the list in `for x in xs`.",
    "cap": "Runs up to N rounds of a loop at the same time. `cap auto` lets the runtime choose.",
    "skip": "Goes to the next round of the loop.",
    "stop": "Ends the loop.",
    "exit": 'Ends the program. `exit "message"` exits with code 1.',
    "yield": "Gives one value from a generator, or from a loop used as a value.",
    "or": 'Handles a result that can fail: `x or default`, `or return`, `or exit "msg"`, `or skip`, `or stop`.',
    "type": 'Names a type. Types can have limits: `int(0, 150)`, `text(1, 50, "message")`.',
    "enum": "Lists the kinds a value can be. Each kind can hold values.",
    "use": 'Uses a package: `use "std/http"`. The last part of the path is the name.',
    "export": "Makes a name visible to other packages. Names are private by default.",
    "extern": "Declares a C function. Needs `@allow_unsafe` and the `ffi` capability.",
    "defer": "Runs an expression when the block ends, last one first.",
    "test": "A test block. It runs with `prpl test`, in both memory backends.",
    "prove": "A property for the prover. `prpl prove` proves it or gives a counterexample.",
    "as": 'Turns a value into a type and checks it: `raw as Person or exit "bad"`.',
    "true": "The true value.",
    "false": "The false value.",
    "null": "No value. Only optional types `T?` can hold it.",
}
BUILTIN_DOCS = {
    "print": "print(values...) shows values on one line.",
    "len": "len(list or text): int",
    "sum": "sum(numbers): the total. Floats are added in a fixed tree order.",
    "mean": "mean(numbers): float",
    "div": "div(a: int, b: int): int divides whole numbers and rounds toward zero.",
    "map": "map(stream, f): a stream of f(x) for each x.",
    "filter": "filter(stream, test): a stream of the values that pass.",
    "take": "take(stream, n): the first n values, as a stream.",
    "collect": "collect(stream): a list.",
    "first": "first(stream): the first value, or null.",
    "sort": "sort(list): a new sorted list.",
    "assert": 'assert(test, "message") faults with F001 when the test is false.',
    "assume": "assume(test) limits the values of any() in a test or proof.",
    "any": "any() makes a value of the declared type. Only in test and prove blocks.",
    "read": "read(path): Data or IoError. Use `as T` to check it.",
    "write": "write(path, text): void or IoError.",
    "env": "env(name): text or null.",
    "sleep": "sleep(ms) waits. The VM uses a simulated clock.",
    "abs": "abs(x): the size of x without its sign.",
    "sqrt": "sqrt(x: float): float",
    "round": "round(x: float): int",
    "floor": "floor(x: float): int",
    "int": "int(x: float): int, rounded toward zero.",
    "float": "float(x: int): float",
}
SNIPPETS = [
    ("for each", "for ${1:item} in ${2:items} {\n    $0\n}"),
    ("for while", "for ${1:test} {\n    $0\n}"),
    ("for forever", "for {\n    $0\n}"),
    ("for cap", "for ${1:item} in ${2:items} cap ${3:4} {\n    $0\n}"),
    ("if else", "if ${1:test} {\n    $2\n} else {\n    $0\n}"),
    ("fn", "fn ${1:name}(${2:a}: ${3:int}): ${4:int} {\n    $0\n}"),
    ("test", 'test "${1:name}" {\n    $0\n}'),
    ("doc test", '/// # ${1:Title}\n/// ${2:One short sentence.}\n@doc("${3:01-start/01-page}")\ntest "${4:name}" {\n    $0\n}'),
    ("prove", 'prove "${1:name}" {\n    let ${2:n}: int(0, 100) = any()\n    assert($0)\n}'),
    ("test cases", 'test "${1:name} {c.${2:label}}" for c in ${3:cases()} {\n    $0\n}'),
    ("test e2e", '@e2e\ntest "${1:name}" {\n    let r = testing.run("${2:main.prpl}", { args: [$3] })\n    assert(r.exit == 0)\n}'),
    ("test integration", '@integration\ntest "${1:name}" {\n    let dir = testing.tempdir()\n    $0\n}'),
    ("enum", "enum ${1:Name} {\n    ${2:First}\n    ${3:Second}(${4:int})\n}"),
    ("type", "type ${1:Name} = {\n    ${2:field}: ${3:int}\n}"),
]


def uri_to_path(uri):
    return unquote(urlparse(uri).path)


def path_to_uri(path):
    return "file://" + path


class Server:
    def __init__(self, inp, out):
        self.inp, self.out = inp, out
        self.docs = {}  # uri -> text
        self.root = None
        self.level = None
        self.running = True
        self.published = set()
        self.types = {}  # file -> {(line, name): type text}
        from .interp import Interp

        vm = Interp(io.StringIO(), io.StringIO())
        self.builtins = sorted(vm.builtins)
        self.std = {k: sorted(m.members) for k, m in vm.std.items()}

    # ---- transport
    def read_message(self):
        length = None
        while True:
            line = self.inp.readline()
            if not line:
                return None
            line = line.decode("ascii").strip()
            if not line:
                break
            if line.lower().startswith("content-length:"):
                length = int(line.split(":", 1)[1])
        return json.loads(self.inp.read(length).decode("utf-8"))

    def send(self, msg):
        body = json.dumps(msg).encode("utf-8")
        self.out.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
        self.out.flush()

    def reply(self, mid, result):
        self.send({"jsonrpc": "2.0", "id": mid, "result": result})

    def notify(self, method, params):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def serve(self):
        while self.running:
            msg = self.read_message()
            if msg is None:
                break
            method, mid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
            handler = getattr(self, "on_" + (method or "").replace("/", "_").replace("$", "S"), None)
            try:
                result = handler(params) if handler else None
            except Exception as e:  # a bug in one request must not stop the server
                if mid is not None:
                    self.send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32603, "message": f"{type(e).__name__}: {e}"}})
                continue
            if mid is not None and method is not None:
                self.reply(mid, result)

    # ---- lifecycle
    def on_initialize(self, p):
        if p.get("rootUri"):
            self.root = uri_to_path(p["rootUri"])
        self.level = (p.get("initializationOptions") or {}).get("level")
        return {
            "capabilities": {
                "textDocumentSync": 1,
                "completionProvider": {"triggerCharacters": [".", "@", '"', "/"]},
                "hoverProvider": True,
                "definitionProvider": True,
                "documentSymbolProvider": True,
                "codeActionProvider": True,
            },
            "serverInfo": {"name": "prpl-lsp", "version": "0.1"},
        }

    def on_initialized(self, p):
        return None

    def on_shutdown(self, p):
        return None

    def on_exit(self, p):
        self.running = False

    def on_workspace_didChangeConfiguration(self, p):
        self.level = (p.get("settings") or {}).get("level", self.level)
        for uri in list(self.docs):
            self.check(uri)

    # ---- documents
    def on_textDocument_didOpen(self, p):
        d = p["textDocument"]
        self.docs[d["uri"]] = d["text"]
        self.check(d["uri"])

    def on_textDocument_didChange(self, p):
        uri = p["textDocument"]["uri"]
        self.docs[uri] = p["contentChanges"][-1]["text"]
        self.check(uri)

    def on_textDocument_didSave(self, p):
        self.check(p["textDocument"]["uri"])

    def on_textDocument_didClose(self, p):
        self.docs.pop(p["textDocument"]["uri"], None)

    # ---- diagnostics from the real checker
    def check(self, uri):
        path = uri_to_path(uri)
        result = {}

        def work():
            try:
                result.update(self.diagnose(path))
            except Exception as e:  # show the failure in the editor, not only in a log
                result[path] = [self.diag_raw(1, f"internal error: {type(e).__name__}: {e}", 1)]

        t = threading.Thread(target=work)
        t.start()
        t.join()
        files = result or {path: []}
        for f in self.published - set(files):
            if os.path.dirname(f) == os.path.dirname(path):
                files.setdefault(f, [])
        for f, diags in files.items():
            self.notify("textDocument/publishDiagnostics", {"uri": path_to_uri(f), "diagnostics": diags})
        self.published = {f for f, d in files.items() if d} | {path}

    def diagnose(self, path):
        """Copy the project to a shadow folder with the unsaved buffers, then run the checker."""
        from .cli import compile_all

        folder = os.path.dirname(path)
        root = folder
        while root != "/" and not os.path.exists(os.path.join(root, "pkg.toml")) and (self.root is None or root != self.root):
            root = os.path.dirname(root)
        if not os.path.exists(os.path.join(root, "pkg.toml")):
            root = folder
        shadow = tempfile.mkdtemp(prefix="prpl-lsp-")
        try:
            dst = os.path.join(shadow, "p")
            shutil.copytree(root, dst, ignore=shutil.ignore_patterns("docs", ".*"))
            for uri, text in self.docs.items():
                p = uri_to_path(uri)
                if p.startswith(root + os.sep):
                    target = os.path.join(dst, os.path.relpath(p, root))
                    os.makedirs(os.path.dirname(target), exist_ok=True)
                    with open(target, "w", encoding="utf-8") as f:
                        f.write(text)
            target = os.path.join(dst, os.path.relpath(path, root))
            try:
                loader, _, errors, warnings = compile_all(target, self.level, test_mode=True)
                if loader is not None:  # inferred types, for hover
                    for (f, line, name), t in getattr(loader, "types_at", {}).items():
                        real = os.path.join(root, os.path.relpath(f, dst)) if f.startswith(dst) else f
                        self.types.setdefault(real, {})[(line, name)] = t.show()
            except Exception as e:  # report a VM bug as a diagnostic, not a crash
                errors, warnings = [], []
                return {path: [self.diag_raw(1, f"internal error: {type(e).__name__}: {e}", 1)]}
            out = {path: []}
            for sev, items in (("error", errors), ("warning", warnings)):
                for e in items:
                    f = e.file or target
                    real = os.path.join(root, os.path.relpath(f, dst)) if f.startswith(dst) else path
                    out.setdefault(real, []).append(self.diag(e, sev, real))
            return out
        finally:
            shutil.rmtree(shadow, ignore_errors=True)

    def line_text(self, path, line):
        text = self.docs.get(path_to_uri(path))
        if text is None and os.path.exists(path):
            with open(path, encoding="utf-8") as f:
                text = f.read()
        lines = (text or "").splitlines()
        return lines[line - 1] if 0 < line <= len(lines) else ""

    def diag_raw(self, line, message, severity, code=None, data=None):
        return {
            "range": {"start": {"line": max(line - 1, 0), "character": 0}, "end": {"line": max(line - 1, 0), "character": 200}},
            "severity": severity,
            "source": "prpl",
            "code": code,
            "message": message,
            "data": data,
        }

    def diag(self, e, sev, path):
        line = max(e.line or 1, 1)
        text = self.line_text(path, line)
        start = len(text) - len(text.lstrip())
        msg = e.message + (f"\n{e.why}" if e.why else "") + (f"\nFix: {e.fix}" if e.fix else "")
        d = self.diag_raw(line, msg, SEVERITY[sev], e.code, {"patch": e.patch} if e.patch else None)
        d["range"] = {"start": {"line": line - 1, "character": start}, "end": {"line": line - 1, "character": max(len(text), start + 1)}}
        return d

    # ---- completion
    def word_before(self, uri, pos):
        lines = self.docs.get(uri, "").split("\n")
        line = lines[pos["line"]] if pos["line"] < len(lines) else ""
        return line[: pos["character"]]

    def symbols(self, text):
        """Declarations in a file, found with the real parser, or with patterns when the file does not parse yet."""
        out = []
        try:
            from .parser import parse

            for item in parse(text, "x.prpl").items:
                if item.kind in ("FnDecl", "TypeDecl", "EnumDecl"):
                    kind = {"FnDecl": 12, "TypeDecl": 5, "EnumDecl": 10}[item.kind]
                    extra = [v.name for v in item.variants] if item.kind == "EnumDecl" else []
                    out.append((item.name, kind, item.line, getattr(item, "end_line", item.line), extra))
                elif item.kind == "Let" and getattr(item.pat, "kind", "") == "PName":
                    out.append((item.pat.name, 13, item.line, item.line, []))
        except Exception:
            for n, line in enumerate(text.splitlines(), 1):
                m = re.match(r"\s*(?:export\s+)?(fn|type|enum|let(?:\s+mut)?)\s+([A-Za-z_]\w*)", line)
                if m:
                    kind = {"fn": 12, "type": 5, "enum": 10}.get(m.group(1).split()[0], 13)
                    out.append((m.group(2), kind, n, n, []))
        return out

    def project_symbols(self, uri):
        path = uri_to_path(uri)
        folder = os.path.dirname(path)
        result = []
        for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
            if not name.endswith(".prpl"):
                continue
            p = os.path.join(folder, name)
            text = self.docs.get(path_to_uri(p))
            if text is None:
                with open(p, encoding="utf-8") as f:
                    text = f.read()
            result += [(p, *s) for s in self.symbols(text)]
        if path_to_uri(path) in self.docs and not os.path.exists(path):
            result += [(path, *s) for s in self.symbols(self.docs[uri])]
        return result

    def on_textDocument_completion(self, p):
        uri, pos = p["textDocument"]["uri"], p["position"]
        before = self.word_before(uri, pos)
        m = re.search(r'use\s+"([\w/]*)$', before)
        if m:
            return [{"label": k, "kind": 9, "detail": "standard package"} for k in sorted(self.std)]
        m = re.search(r"([A-Za-z_]\w*)\.(\w*)$", before)
        if m:
            name = m.group(1)
            mod = f"std/{name}"
            if mod in self.std:
                return [{"label": f, "kind": 3, "detail": f"{mod}.{f}"} for f in self.std[mod]]
            for _p, sname, kind, _l, _e, extra in self.project_symbols(uri):
                if sname == name and kind == 10:
                    return [{"label": v, "kind": 20, "detail": f"{name}.{v}"} for v in extra]
            return []
        if before.rstrip().endswith("@") or re.search(r"@\w*$", before):
            decs = [
                "doc",
                "integration",
                "e2e",
                "mutate_skip",
                "decorator",
                "idempotent",
                "isolate",
                "allow_mutation",
                "allow_unsafe",
                "ignore_metric",
                "pack",
                "align",
                "pin",
                "memory",
                "no_suspend",
                "checkpoint",
                "gpu",
                "stage",
            ]
            return [{"label": d, "kind": 14} for d in decs]
        items = [{"label": k, "kind": 14, "detail": "keyword", "documentation": KEYWORD_DOCS.get(k, "")} for k in sorted(KEYWORDS)]
        items += [{"label": k, "kind": 14, "detail": "contextual word"} for k in CONTEXTUAL if k != "_"]
        items += [{"label": b, "kind": 3, "detail": "built-in", "documentation": BUILTIN_DOCS.get(b, "")} for b in self.builtins]
        seen = set()
        for _p, name, kind, _l, _e, _x in self.project_symbols(uri):
            if name not in seen:
                seen.add(name)
                items.append({"label": name, "kind": kind, "detail": "this package"})
        items += [{"label": label, "kind": 15, "insertText": body, "insertTextFormat": 2, "detail": "snippet"} for label, body in SNIPPETS]
        for t in ("int", "float", "text", "bool", "bytes", "void"):
            items.append({"label": t, "kind": 7, "detail": "type"})
        return items

    # ---- hover and definition
    def word_at(self, uri, pos):
        lines = self.docs.get(uri, "").split("\n")
        line = lines[pos["line"]] if pos["line"] < len(lines) else ""
        for m in re.finditer(r"[A-Za-z_]\w*", line):
            if m.start() <= pos["character"] <= m.end():
                return m.group(0), line
        return None, line

    def on_textDocument_hover(self, p):
        uri, pos = p["textDocument"]["uri"], p["position"]
        word, _ = self.word_at(uri, pos)
        if not word:
            return None
        text = None
        inferred = self.inferred(uri, word, pos["line"] + 1)
        if word in KEYWORD_DOCS:
            text = f"**{word}** (keyword)\n\n{KEYWORD_DOCS[word]}"
        elif inferred:
            text = inferred
        elif word in self.builtins:
            text = f"**{word}** (built-in)\n\n{BUILTIN_DOCS.get(word, '')}"
        elif f"std/{word}" in self.std:
            text = f"**std/{word}**\n\n" + ", ".join(self.std[f"std/{word}"])
        else:
            for path, name, _kind, line, _end, _x in self.project_symbols(uri):
                if name == word:
                    src = self.file_text(path).splitlines()
                    doc = []
                    k = line - 2
                    while k >= 0 and src[k].strip().startswith(("///", "@")):
                        if src[k].strip().startswith("///"):
                            doc.insert(0, src[k].strip()[3:].strip())
                        k -= 1
                    sig = src[line - 1].rstrip(" {")
                    text = f"```prpl\n{sig}\n```" + ("\n\n" + "\n".join(doc) if doc else "") + f"\n\n{os.path.basename(path)}, line {line}"
                    break
        return {"contents": {"kind": "markdown", "value": text}} if text else None

    def inferred(self, uri, word, line):
        """The type the checker inferred for a name: the nearest binding at or above the line."""
        best = None
        for (ln, name), t in self.types.get(uri_to_path(uri), {}).items():
            if name == word and ln <= line and (best is None or ln > best[0]):
                best = (ln, t)
        if best is None:
            return None
        return f"```prpl\n{word}: {best[1]}\n```\n\nType inferred by the checker (line {best[0]})."

    def file_text(self, path):
        t = self.docs.get(path_to_uri(path))
        if t is not None:
            return t
        with open(path, encoding="utf-8") as f:
            return f.read()

    def on_textDocument_definition(self, p):
        uri, pos = p["textDocument"]["uri"], p["position"]
        word, _ = self.word_at(uri, pos)
        for path, name, _kind, line, _end, _x in self.project_symbols(uri):
            if name == word:
                return {
                    "uri": path_to_uri(path),
                    "range": {"start": {"line": line - 1, "character": 0}, "end": {"line": line - 1, "character": 0}},
                }
        return None

    def on_textDocument_documentSymbol(self, p):
        uri = p["textDocument"]["uri"]
        out = []
        for name, kind, line, end, _x in self.symbols(self.docs.get(uri) or self.file_text(uri_to_path(uri))):
            r = {"start": {"line": line - 1, "character": 0}, "end": {"line": end - 1, "character": 0}}
            out.append({"name": name, "kind": kind, "range": r, "selectionRange": r})
        return out

    # ---- quick fixes from `check` patches (S-TOOL-2)
    def on_textDocument_codeAction(self, p):
        uri = p["textDocument"]["uri"]
        actions = []
        for d in p.get("context", {}).get("diagnostics", []):
            patch = (d.get("data") or {}).get("patch") if isinstance(d.get("data"), dict) else None
            if not patch:
                continue
            edits = []
            lines = self.docs.get(uri, "").split("\n")
            for ch in patch:
                n = ch["line"] - 1
                old = lines[n] if n < len(lines) else ""
                new = old.replace(ch["replace"], ch["with"], 1) if ch.get("replace") else ch["with"]
                edits.append({"range": {"start": {"line": n, "character": 0}, "end": {"line": n, "character": len(old)}}, "newText": new})
            title = "Fix: " + d["message"].split("\nFix: ")[-1] if "\nFix: " in d["message"] else "Apply the fix"
            actions.append({"title": title, "kind": "quickfix", "diagnostics": [d], "edit": {"changes": {uri: edits}}})
        return actions
