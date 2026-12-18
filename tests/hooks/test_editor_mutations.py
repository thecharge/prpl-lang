"""Run four reviewed regressions against isolated copies of the shipping implementations."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from ast_grep_py import SgRoot

ROOT = Path(__file__).resolve().parents[2]
CSV = "web/test_csv_editor.mjs"
SPELL = "web/test_spelling_editor.mjs"
ROW = "indexed_reading_preserves_its_fields"
ROW_TEST = ["cargo", "test", "--offline", "--locked", "-p", "prpl-check", "--test", "typed_csv", ROW, "--", "--exact"]
CSV_PASS = "cleared diagnostics, and refreshed AST spans after undo."
SPELL_PASS = "cleared the warning after the quick fix."


def one(nodes):
    node, = nodes
    return node


def change_node(path, language, locate, replacement):
    root = SgRoot(path.read_text(), language).root()
    node = locate(root)
    return root.commit_edits([node.replace(replacement(node))])


def row_element(tree):
    owner = one(fn for fn in tree.find_all(kind="function_item") if fn.field("name").text() == "resolve_indexed_type")
    arm = one(arm for arm in owner.find_all(kind="match_arm") if arm.field("pattern").text() == "SoundTy::List(elem)")
    return one(arm.find_all(kind="unary_expression"))


def run_test(work, command, status, expected):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"), CARGO_INCREMENTAL="0")
    env.pop("PRPL_CSV_CONTAINER_URL", None)
    result = subprocess.run(command, cwd=work, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, timeout=360)
    if result.returncode != status or expected not in result.stdout:
        raise AssertionError(f"Expected exit {status} and {expected!r}:\n{result.stdout}")
    print(f"Observed exit {status} and {expected!r}", flush=True)


def check_mutant(work, path, language, locate, replacement, command, status, marker):
    source = path.read_bytes()
    try:
        path.write_text(change_node(path, language, locate, replacement))
        run_test(work, command, status, marker)
    finally:
        path.write_bytes(source)


def check_checker(work):
    for filename in ("Cargo.lock", "Cargo.toml"):
        shutil.copyfile(ROOT / filename, work / filename)
    shutil.copytree(ROOT / "crates", work / "crates")
    for folder in ("examples", "tests", "docs", "security", "runtime", "editors", "grammar"):
        if (ROOT / folder).exists():
            (work / folder).symlink_to(ROOT / folder, target_is_directory=True)
    file = work / "crates/prpl-check/src/soundness/expr.rs"
    run_test(work, ROW_TEST, 0, f"test {ROW} ... ok")
    check_mutant(work, file, "rust", row_element, lambda _: "SoundTy::Unknown",
                 ROW_TEST, 101, "Indexed row lost its record type")
    run_test(work, ROW_TEST, 0, f"test {ROW} ... ok")


def match(pattern):
    return lambda root: one(root.find_all(pattern=pattern))


def check_browser(work):
    shutil.copytree(ROOT / "site", work / "site")
    web = work / "web"
    web.mkdir()
    for name in (CSV, SPELL, "web/preview_server.mjs", "web/csv_edit_cases.mjs"):
        shutil.copyfile(ROOT / name, work / name)
    (web / "node_modules").symlink_to(ROOT / "web/node_modules", target_is_directory=True)
    for suite, marker in ((CSV, CSV_PASS), (SPELL, SPELL_PASS)):
        run_test(work, ["node", suite], 0, marker)
    ide = work / "site/ide"
    check_mutant(work, ide / "monaco-lsp.js", "javascript", match("items.map($FN)"),
                 lambda node: "(state.savedCompletions ??= items).map" + node.field("arguments").text(),
                 ["node", CSV], 1, "Missing field completion for city")
    check_mutant(work, ide / "app.js", "javascript", match("params.diagnostics || []"),
                 lambda _: '(params.diagnostics || []).filter(d => d.code !== "W010")',
                 ["node", SPELL], 1, "Missing W010 for the edited typo")
    check_mutant(work, ide / "app.js", "javascript", match("state.diagnostics.set(uri, diags)"),
                 lambda node: "diags.length && " + node.text(),
                 ["node", CSV], 1, "Corrected field still has a diagnostic")
    for suite, marker in ((CSV, CSV_PASS), (SPELL, SPELL_PASS)):
        run_test(work, ["node", suite], 0, marker)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="prpl-editor-mutations-") as directory:
        work = Path(directory)
        check_checker(work)
        check_browser(work)
    print("All four reviewed mutants failed their designated regression tests.")
