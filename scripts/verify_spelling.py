"""Replay package spelling through the CLI, native editor, and WASM editor."""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from threading import Timer

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "crates/prpl-spell/tests/fixtures/project"
GUIDE = ROOT / "docs/guides/package-spelling.md"


def cli_findings(cli, source, expected):
    run = subprocess.run([cli, "spell", "--json", source], capture_output=True, check=False, timeout=30)
    assert run.returncode == int(bool(expected)), run.stderr
    issues = json.loads(run.stdout)["issues"]
    assert [issue["word"] for issue in issues] == expected, issues
    data = source.read_bytes()
    for issue in issues:
        assert data[issue["start"]:issue["end"]].decode() == issue["word"]
    return issues


@contextmanager
def editor(command):
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        watchdog = Timer(45, proc.kill)
        watchdog.start()
        try:
            yield proc
        finally:
            watchdog.cancel()
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            assert proc.returncode == 0, proc.returncode


def send(proc, method, params, request=False):
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if request:
        message["id"] = 1
    data = json.dumps(message).encode()
    proc.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    proc.stdin.flush()


def reply(proc):
    length = None
    while True:
        line = proc.stdout.readline()
        if line == b"\r\n":
            break
        assert line, "Language server closed its output"
        if line.lower().startswith(b"content-length:"):
            length = int(line.split(b":", 1)[1])
    assert length is not None
    return json.loads(proc.stdout.read(length))


def virtual_files(root):
    return {path.as_uri(): path.read_text() for path in [root / "pkg.toml", root / "words.txt"]}


def refresh(proc, root, changed, virtual):
    if virtual:
        send(proc, "workspace/didChangeConfiguration", {"settings": {"projectFiles": virtual_files(root)}})
    else:
        send(proc, "workspace/didChangeWatchedFiles", {"changes": [{"type": 2, "uri": changed.as_uri()}]})


def check_editor(proc, cli, source, expected):
    issues = cli_findings(cli, source, expected)
    response = reply(proc)["params"]
    assert response["uri"] == source.as_uri(), response
    diagnostics = response["diagnostics"]
    assert len(diagnostics) == len(issues), diagnostics
    lines = source.read_bytes().splitlines()
    for diagnostic, issue in zip(diagnostics, issues, strict=True):
        assert diagnostic["code"] == "W010" and issue["word"] in diagnostic["message"]
        line = issue["line"] - 1
        prefix = lines[line][:issue["column"] - 1].decode()
        start = len(prefix.encode("utf-16-le")) // 2
        end = start + len(issue["word"])
        assert diagnostic["range"] == {"start": {"line": line, "character": start},
                                       "end": {"line": line, "character": end}}
    send(proc, "textDocument/codeAction", {"textDocument": {"uri": source.as_uri()}}, request=True)
    actions = reply(proc)["result"]
    assert len(actions) == sum(bool(issue["suggestions"]) for issue in issues), actions
    return diagnostics


def open_document(proc, source):
    send(proc, "textDocument/didOpen", {"textDocument": {
        "uri": source.as_uri(), "version": 1, "languageId": "prpl", "text": source.read_text()}})


def exercise(proc, cli, root, virtual):
    source = root / "src/main.prpl"
    manifest = root / "pkg.toml"
    dictionary = root / "words.txt"
    original = dictionary.read_text()
    setup = {"projectFiles": virtual_files(root)} if virtual else {}
    send(proc, "initialize", {"rootUri": root.as_uri(), "initializationOptions": setup}, request=True)
    assert "capabilities" in reply(proc)["result"]
    open_document(proc, source)
    diagnostics = check_editor(proc, cli, source, ["performace", "GPU"])
    for words, expected in [(original + "performace\n", ["GPU"]), (original, ["performace", "GPU"])]:
        dictionary.write_text(words)
        refresh(proc, root, dictionary, virtual)
        check_editor(proc, cli, source, expected)
    config = manifest.read_text()
    manifest.write_text(config + "enabled = false\n")
    refresh(proc, root, manifest, virtual)
    check_editor(proc, cli, source, [])
    manifest.write_text(config)
    refresh(proc, root, manifest, virtual)
    check_editor(proc, cli, source, ["performace", "GPU"])
    excluded = root / "generated/main.prpl"
    open_document(proc, excluded)
    check_editor(proc, cli, excluded, [])
    send(proc, "shutdown", None, request=True)
    assert reply(proc)["result"] is None
    send(proc, "exit", None)
    return diagnostics[0]


def verify(cli, root, native_only):
    shutil.copytree(FIXTURE, root)
    for folder in ["src", "generated"]:
        (root / folder).mkdir()
        shutil.copy(root / "main.prpl", root / folder)
    with editor([cli, "lsp"]) as proc:
        diagnostic = exercise(proc, cli, root, False)
    if not native_only:
        with editor(["node", ROOT / "web/spell_protocol_adapter.mjs"]) as proc:
            assert exercise(proc, cli, root, True) == diagnostic
    source = root / "src/main.prpl"
    source.write_text(source.read_text().removesuffix("// GPU\n"))
    run = subprocess.run([cli, "spell", "--fix", source], capture_output=True, text=True, timeout=30, check=True)
    assert "fixed 1 typo" in run.stdout
    cli_findings(cli, source, [])
    clean = subprocess.check_output([cli, "spell", "--check", source], text=True, timeout=30).strip()
    settings = (root / "pkg.toml").read_text().partition("[spell]")[2].strip()
    return f"""# Configure package spelling

Put project spelling rules in `pkg.toml`.

```toml
[spell]
{settings}
```

List accepted terms in the dictionary, one per line.
The example uses this `words.txt` file.

```text
{(root / "words.txt").read_text().rstrip()}
```

The editor updates open documents when you save the dictionary.

The following source contains a typo.

```prpl
{(root / "main.prpl").read_text().removesuffix("// GPU\n").rstrip()}
```

The editor reports this warning.

```text
{diagnostic["code"]}: {diagnostic["message"]}
```

Run `prpl spell --fix src/main.prpl` to apply the correction.

```prpl
{source.read_text().rstrip()}
```

Run `prpl spell --check src/main.prpl` again.

```text
{clean}
```
"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--native-only", action="store_true")
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    with TemporaryDirectory() as work:
        content = verify(args.compiler.resolve(strict=True), Path(work) / "spelling project", args.native_only)
    if args.write:
        GUIDE.write_text(content)
    elif content != GUIDE.read_text():
        raise SystemExit("Package spelling guide is stale.")
    print("Verified package spelling, source ranges, dictionary reload, correction, and documentation.")
