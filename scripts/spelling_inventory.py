"""Measure documented spelling cases with a release compiler."""

import argparse
import csv
import io
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from verify_spelling import editor, open_document, reply, send

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / "openspec/changes/deliver-prpl-beta/review/spelling-baseline.csv"


def command(cli, root, *args):
    return subprocess.run([cli, "spell", *args], cwd=root, capture_output=True, timeout=30, text=True)


def setup(root, config="", name="main.prpl", text="// performace\n"):
    (root / "pkg.toml").write_text('[package]\nname = "spelling"\nversion = "1.0.0"\n[spell]\n' + config)
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    return path


def words(cli, root, name):
    result = command(cli, root, "--json", name)
    return ",".join(i["word"] for i in json.loads(result.stdout)["issues"]) or "clean"


def cases(cli, work):
    regions = [("check_comments", "// performace"), ("check_docs", "/// performace"),
               ("check_identifiers", "let performace = 1")]
    for field, text in regions:
        for enabled in (True, False):
            name = field + "_" + str(enabled).lower()
            root = work / name
            root.mkdir()
            path = setup(root, field + " = " + str(enabled).lower(), text=text)
            yield name, "performace" if enabled else "clean", words(cli, root, path)
    checks = [
        ("markdown_regions", "", "guide.md", "performace `performace`\n\n```prpl\nperformace\n```\n", "performace"),
        ("enabled", "enabled = false", "main.prpl", "// performace", "clean"),
        ("extra_words", 'extra_words = ["performace"]', "main.prpl", "// performace", "clean"),
        ("ignore", 'ignore = ["performace"]', "main.prpl", "// performace", "clean"),
        ("forbidden", 'forbidden_words = ["GPU"]', "main.prpl", "// GPU", "GPU"),
        ("dictionary", 'dictionary_file = "words.txt"', "src/main.prpl", "// performace", "clean"),
        ("exclude", 'exclude_paths = ["generated/**"]', "generated/main.prpl", "// performace", "clean"),
        ("inline", "", "main.prpl", "// prpl-spell:ignore performace\n// performace", "clean"),
        ("technical", "", "main.prpl", "// Clang, GCC, Zig, KiB and GiB", "clean"),
    ]
    for name, config, filename, text, expected in checks:
        root = work / name
        root.mkdir()
        (root / "words.txt").write_text("performace\n")
        path = setup(root, config, filename, text)
        yield name, expected, words(cli, root, path)
    root = work / "traversal"
    root.mkdir()
    setup(root, "max_depth = 1", "src/main.prpl")
    yield "max_depth", "clean", words(cli, root, ".")
    result = command(cli, root, "--check", "missing.prpl")
    yield "missing_path", "rejected", "rejected" if result.returncode else "accepted"
    for name, text, expected in [
        ("safe_fix", "let inpt = 1\nprint(inpt)", "let input = 1\nprint(input)"),
        ("colliding_fix", "let input = 1\nlet inpt = 2\nprint(input + inpt)", None),
    ]:
        path = setup(root, text=text)
        result = command(cli, root, "--fix", path)
        ok = (result.returncode != 0 and path.read_text() == text) if expected is None else (
            result.returncode == 0 and path.read_text() == expected)
        yield name, "safe", "safe" if ok else "unsafe"
    yield from editor_cases(cli, root)


def editor_cases(cli, root):
    source = setup(root, 'dictionary_file = "words.txt"', text="// performace")
    dictionary = root / "words.txt"
    dictionary.write_text("performace\n")
    with editor([cli, "lsp"]) as proc:
        send(proc, "initialize", {"rootUri": root.as_uri()}, request=True)
        reply(proc)
        open_document(proc, source)
        warnings = reply(proc)["params"]["diagnostics"]
        yield "native_package_dictionary", "clean", "warning" if warnings else "clean"
        dictionary.write_text("")
        send(proc, "workspace/didChangeWatchedFiles", {"changes": [{"type": 2, "uri": dictionary.as_uri()}]})
        send(proc, "textDocument/documentSymbol", {"textDocument": {"uri": source.as_uri()}}, request=True)
        frame = reply(proc)
        changed = frame.get("params", {}).get("diagnostics", [])
        if "id" not in frame:
            reply(proc)
        yield "native_dictionary_reload", "W010", ",".join(d["code"] for d in changed) or "no warning published"
        send(proc, "shutdown", None, request=True)
        reply(proc)
        send(proc, "exit", None)


def measure(cli):
    rows = io.StringIO(newline="")
    writer = csv.writer(rows, lineterminator="\n")
    writer.writerow(["fixture", "expected", "observed", "result"])
    with TemporaryDirectory() as work:
        for name, expected, observed in cases(cli, Path(work)):
            writer.writerow([name, expected, observed, "pass" if expected == observed else "fail"])
    return rows.getvalue()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args = parser.parse_args()
    report = measure(args.compiler.resolve(strict=True))
    print(report, end="")
    raise SystemExit(any(row["result"] == "fail" for row in csv.DictReader(io.StringIO(report))))
