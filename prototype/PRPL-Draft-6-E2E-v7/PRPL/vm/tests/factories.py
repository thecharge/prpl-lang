"""Factories: small functions that build the data each test needs."""

import io
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
VM = os.path.join(os.path.dirname(HERE), "prpl")

from prplvm.lexer import lex, join_lines  # noqa: E402
from prplvm.parser import parse  # noqa: E402


def tokens(src):
    """Lex PRPL text. Returns (kind, value) pairs without line breaks."""
    return [(t.kind, t.val) for t in join_lines(lex(src)) if t.kind not in ("NL", "EOF")]


def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")


def first_expr(src):
    """Parse one line and return the expression of its first statement."""
    item = program(src).items[0]
    return getattr(item, "expr", None) or getattr(item, "value", None)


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


def execute(src, level=2, memory="auto", seed=0):
    """Run PRPL text in the VM. Returns what it printed, or the fault code."""
    from prplvm.cli import compile_all, bind_imports
    from prplvm.interp import Interp
    from prplvm.errors import Fault

    loader, entry, errors, _ = compile_all(source_file(src), level)
    assert not errors, [e.render() for e in errors]
    out = io.StringIO()
    vm = Interp(out, io.StringIO(), level=level, memory=memory, seed=seed)
    bind_imports(vm, loader)
    try:
        for pkg in loader.order:
            vm.load_package(pkg, run_top=pkg is entry)
        vm.run_entry(entry)
    except Fault as f:
        return f.code
    return out.getvalue()


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr


class LspClient:
    """Talks to `prpl lsp` over stdio, as an editor does."""

    def __init__(self, root, level=None):
        self.p = subprocess.Popen([sys.executable, VM, "lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.next_id = 0
        self.pending = []
        self.request("initialize", {"rootUri": "file://" + root, "initializationOptions": {"level": level}})
        self.notify("initialized", {})

    def _send(self, msg):
        import json

        body = json.dumps(msg).encode()
        self.p.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
        self.p.stdin.flush()

    def _read(self):
        import json

        length = 0
        while True:
            line = self.p.stdout.readline().decode().strip()
            if not line:
                break
            if line.lower().startswith("content-length"):
                length = int(line.split(":")[1])
        return json.loads(self.p.stdout.read(length))

    def notify(self, method, params):
        self._send({"jsonrpc": "2.0", "method": method, "params": params})

    def request(self, method, params):
        self.next_id += 1
        self._send({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
        while True:
            msg = self._read()
            if msg.get("id") == self.next_id:
                return msg.get("result")
            self.pending.append(msg)

    def diagnostics(self, uri):
        """The last diagnostics the server sent for one file."""
        found = None
        for msg in self.pending:
            if msg.get("method") == "textDocument/publishDiagnostics" and msg["params"]["uri"] == uri:
                found = msg["params"]["diagnostics"]
        return found

    def open(self, path, text):
        uri = "file://" + path
        self.notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "prpl", "version": 1, "text": text}})
        self.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})  # waits until the open is handled
        return uri

    def close(self):
        self.request("shutdown", {})
        self.notify("exit", {})
        self.p.wait(timeout=10)


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)


def type_codes(src, level=2):
    """Static error codes for one program, sorted. Nothing runs."""
    return sorted(set(diagnostics(src, level)))


def warning_codes(src, level=2):
    """Static warning codes for one program, sorted."""
    from prplvm.cli import compile_all

    _, _, _, warnings = compile_all(source_file(src), level)
    return sorted({w.code for w in warnings})


def type_messages(src, level=2):
    """The first line of each static error message."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.message for e in errors]
