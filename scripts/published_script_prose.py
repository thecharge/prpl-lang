"""Check authored text in first-party scripts shipped with the portal and editor."""

from itertools import product
import sys
from pathlib import Path

from ast_grep_py import SgRoot

from check_prose import MAX_WORDS, count_words, split_sentences


def literal_parts(node):
    if node.kind() == "string_fragment":
        return (node.text(),)
    if node.kind() == "escape_sequence":
        value = {"\\n": " ", "\\t": " ", "\\r": " "}.get(node.text(), node.text()[1:])
        return (value,)
    if node.kind() == "template_substitution":
        return expression_parts(node.children()[1])
    return ("",)


def expression_parts(node):
    kind = node.kind()
    if kind in {"string", "template_string"}:
        return ("".join(parts) for parts in product(*(literal_parts(child) for child in node.children())))
    if kind == "binary_expression" and node.field("operator").text() == "+":
        return (a + b for a, b in product(expression_parts(node.field("left")), expression_parts(node.field("right"))))
    if kind == "parenthesized_expression":
        return expression_parts(node.children()[1])
    if kind == "ternary_expression":
        return (part for field in ("consequence", "alternative") for part in expression_parts(node.field(field)))
    return ("value",)


def sentences(node):
    return (sentence for text in expression_parts(node) for sentence in split_sentences(text))


_CODE_FIELD_KEYS = frozenset({"starter", "solution", "grader"})


def _is_code_fixture_literal(node):
    parent = node.parent()
    if parent is None or parent.kind() != "pair":
        return False
    key = parent.field("key")
    return key is not None and key.text().strip("\"'") in _CODE_FIELD_KEYS


def check_script(path):
    tree = SgRoot(path.read_text(), "javascript").root()
    errors = []
    for node in tree.find_all(kind="ERROR"):
        errors.append(f"{path}:{node.range().start.line + 1}: cannot parse published JavaScript")
    for kind in ("string", "template_string", "binary_expression"):
        for node in tree.find_all(kind=kind):
            if _is_code_fixture_literal(node):
                continue
            line = node.range().start.line + 1
            for sentence in sentences(node):
                count = count_words(sentence)
                if count > MAX_WORDS:
                    errors.append(f"{path}:{line}: {count} words (maximum {MAX_WORDS}): {sentence}")
    return sorted(set(errors))


def scripts(site):
    supplied = {site / "assets/mermaid.min.js", site / "ide/pkg/prpl_wasm_web.js"}
    vendor = site / "ide/vendor"
    return sorted(path for path in site.rglob("*.js") if path not in supplied and not path.is_relative_to(vendor))


if __name__ == "__main__":
    paths = scripts(Path(sys.argv[1]))
    if not paths:
        sys.exit("No published first-party scripts found")
    findings = [error for path in paths for error in check_script(path)]
    if findings:
        sys.exit("\n".join(findings))
    print(f"Checked text in {len(paths)} published first-party scripts.")
