"""Check source ownership using the syntax tree for each implementation language."""

import argparse
import re
import subprocess
import tomllib
from dataclasses import dataclass
from fnmatch import fnmatchcase
from pathlib import Path

from ast_grep_py import SgRoot

from vendor import verified_git_files


@dataclass(frozen=True, order=True)
class Finding:
    path: str
    line: int
    rule: str


POLICY = Path("tooling/standards/ownership.toml")
PRPL_BODY_RE = re.compile(
    r"(?:^|\n)\s*(?:use `[a-z0-9_/]+`|fn [a-zA-Z_][a-zA-Z0-9_]*\(|type [A-Z][a-zA-Z0-9_]*\s*=|@unit\s*\n\s*test `|let mut [a-zA-Z_])"
)
PY_TRIPLE_RE = re.compile(r'"""(.*?)"""|\'\'\'(.*?)\'\'\'', re.S)
RS_RAW_RE = re.compile(r'r(#+)"(.*?)"\1', re.S)
JS_TMPL_RE = re.compile(r"`([^`]{40,})`", re.S)
INLINE_PRPL_SKIP = ("site/", "web/pkg/", "web/vendor/", "assets/prpl/", "tooling/standards/")
RUST_ONLY_RE = re.compile(r"\bpub\s+fn\b|#\[test\]|\)\s*->\s*|\bstd::")
RAW_UI_HTML_RE = re.compile(
    r"(?:<!doctype\s+html|<style\b|<html\b|<head\b|<body\b|<table\b|<tr>\s*<td)",
    re.I,
)
HARDCODED_UI_HEX_RE = re.compile(
    r"(?:background(?:-color)?|color|border(?:-color|-bottom|-top)?)\s*:\s*#[0-9a-fA-F]{3,8}\b",
    re.I,
)
PRPL_UI_ALLOWLIST = (
    "examples/prpl_task/ui.prpl",
    "examples/design_tokens_tui/main.prpl",
)
PRPL_UI_SKIP_PREFIXES = ("tests/", "site/", "web/", "assets/")


def scan_prpl_raw_ui(path, source):
    if Path(path).suffix != ".prpl":
        return []
    if path in PRPL_UI_ALLOWLIST or path.endswith("_test.prpl"):
        return []
    if any(path.startswith(prefix) for prefix in PRPL_UI_SKIP_PREFIXES):
        return []
    findings = []
    for idx, line in enumerate(source.splitlines(), 1):
        if line.lstrip().startswith("//"):
            continue
        if RAW_UI_HTML_RE.search(line):
            findings.append(
                Finding(
                    path,
                    idx,
                    "raw-ui-string-concat (use assets/ui/ templates + typed UiNode primitives)",
                )
            )
        if HARDCODED_UI_HEX_RE.search(line):
            findings.append(
                Finding(
                    path,
                    idx,
                    "hardcoded-ui-hex (load DTCG colors via assets/ui/tokens.json + DesignTokens)",
                )
            )
    return findings


def scan_inline_prpl(path, source):
    if any(path.startswith(prefix) for prefix in INLINE_PRPL_SKIP):
        return []
    suffix = Path(path).suffix
    if suffix == ".py":
        pat, min_nl, group = PY_TRIPLE_RE, 2, None
    elif suffix == ".rs":
        pat, min_nl, group = RS_RAW_RE, 3, 2
    elif suffix in {".mjs", ".js"}:
        pat, min_nl, group = JS_TMPL_RE, 2, 1
    else:
        return []
    findings = []
    for match in pat.finditer(source):
        body = (match.group(1) or match.group(2)) if group is None else match.group(group)
        if body and body.count("\n") >= min_nl and PRPL_BODY_RE.search(body) and not RUST_ONLY_RE.search(body):
            line = source.count("\n", 0, match.start()) + 1
            findings.append(Finding(path, line, "inline-prpl-snippet"))
    return findings


def read_source(path, staged):
    if staged:
        return subprocess.check_output(["git", "show", f":{path}"]).decode()
    return Path(path).read_text()


def load_rules(policy=None):
    if policy is None:
        policy = tomllib.loads(Path(__file__).with_name("ownership.toml").read_text())
    rules = policy["rule"]
    ids = {rule["id"] for rule in rules}
    if not rules or len(ids) != len(rules):
        raise ValueError("Ownership rules must have unique identifiers.")
    return rules


def static_shell_literal(node):
    if node.kind() in {"word", "raw_string"}:
        return True
    return node.kind() == "string" and all(
        child.kind() == "string_content" for child in node.named_children()
    )


def has_literal(node, prefix, static_shell_value=False):
    if node is None:
        return False
    if static_shell_value:
        return static_shell_literal(node)
    if node.kind() in {
        "string_literal",
        "string",
        "template_string",
        "concatenated_string",
        "interpreted_string_literal",
        "raw_string_literal",
    }:
        return not prefix or node.text().lstrip('r#"`').startswith(prefix)
    if node.kind() == "macro_invocation" and node.field("macro").text() == "format":
        args = node.find(kind="token_tree").named_children()
        return bool(args) and has_literal(args[0], prefix)
    if node.kind() == "closure_expression":
        return has_literal(node.field("body"), prefix)
    if node.kind() == "call_expression":
        method = node.field("function")
        if method.kind() == "field_expression" and method.field("field").text() in {
            "to_owned",
            "to_string",
            "into",
        }:
            return has_literal(method.field("value"), prefix)
    if node.kind() in {"reference_expression", "parenthesized_expression"}:
        return any(has_literal(child, prefix) for child in node.named_children())
    return False


def stderr_nodes(root, rule):
    for node in root.find_all(kind="macro_invocation"):
        if node.field("macro").text().split("::")[-1] != rule["stderr_macro"]:
            continue
        body = node.find(kind="token_tree")
        for value in body.named_children()[:1]:
            if value.kind() in {
                "string_literal",
                "raw_string_literal",
            } and not re.fullmatch(r'"\{\w*\}"', value.text()):
                yield node


def manifest_nodes(root, rule):
    headers = {f"[{section}]" for section in rule["manifest_sections"]}
    for kind in ("string_literal", "raw_string_literal"):
        for node in root.find_all(kind=kind):
            _, _, body = node.text().partition('"')
            body = body.rpartition('"')[0]
            if kind == "string_literal":
                body = body.replace(r"\n", "\n")
            lines = body.splitlines()
            if len(lines) > 1 and any(line.strip() in headers for line in lines):
                yield node


def embedded_c_nodes(root, rule):
    for node in root.find_all(kind="const_item"):
        value = node.field("value")
        if value is None or value.kind() not in {
            "raw_string_literal",
            "string_literal",
        }:
            continue
        body = value.field("content") or value.find(kind="string_content")
        if body is None:
            continue
        c_tree = SgRoot(body.text(), "c").root()
        if any(
            c_tree.find(kind=k)
            for k in ("function_definition", "preproc_include", "type_definition")
        ):
            yield node


def named_nodes(root, rule):
    for node in root.find_all(kind=rule["kind"]):
        if node.field(rule["name_field"]).text() in rule["names"]:
            yield node


def owned_text_nodes(root, rule):
    for kind in ("string_literal", "raw_string_literal"):
        for node in root.find_all(kind=kind):
            content = node.find(kind="string_content")
            if content and any(
                content.text().startswith(prefix) for prefix in rule["owned_text"]
            ):
                yield node


def generated_include_nodes(root, rule):
    for node in root.find_all(kind="macro_invocation"):
        if node.field("macro").text().split("::")[-1] != "include_str":
            continue
        path = node.find(kind="string_content")
        if path and Path(path.text()).name in rule["generated_outputs"]:
            yield node


def error_value_nodes(root, rule):
    for node in root.find_all(kind="struct_expression"):
        if node.field("name").text().split("::")[-2:] != rule["message_field_of"].split("::"):
            continue
        for field in node.field("body").named_children():
            if field.kind() != "field_initializer":
                continue
            if field.field("field").text() == "message" and has_literal(field.field("value"), None):
                yield field


def matching_nodes(root, rule):
    matchers = {
        "stderr_macro": stderr_nodes,
        "manifest_sections": manifest_nodes,
        "c_source_constant": embedded_c_nodes,
        "kind": named_nodes,
        "message_field_of": error_value_nodes,
        "owned_text": owned_text_nodes,
        "generated_outputs": generated_include_nodes,
    }
    for key, matcher in matchers.items():
        if key in rule:
            yield from matcher(root, rule)
            return
    for pattern in rule["patterns"]:
        if rule["language"] == "c":
            pattern = {
                "context": f"void example(void) {{ int result = {pattern}; }}",
                "selector": "call_expression",
            }
        for node in root.find_all(pattern=pattern):
            arguments = rule.get("literal_arguments", [])
            if not arguments or any(
                has_literal(
                    node.get_match(key),
                    rule.get("value_prefix"),
                    rule.get("static_shell_value", False),
                )
                for key in arguments
            ):
                yield node


def applicable(path, rule):
    return any(fnmatchcase(path, glob) for glob in rule["paths"]) and not any(
        fnmatchcase(path, glob) for glob in rule.get("owners", [])
    )


def test_module(node):
    for parent in node.ancestors():
        if parent.kind() != "mod_item":
            continue
        attr = parent.prev()
        while attr and attr.kind() in {"attribute_item", "line_comment", "block_comment"}:
            if attr.kind() == "attribute_item" and "".join(attr.text().split()) == "#[cfg(test)]":
                return True
            attr = attr.prev()
    return False


def syntax_trees(source, language):
    root = SgRoot(source, language).root()
    yield root, 0, False
    if language == "rust":
        # Rust exposes macro bodies as tokens. Reparse vector elements as expressions.
        for call in root.find_all(kind="macro_invocation"):
            if call.field("macro").text() == "vec":
                body = call.find(kind="token_tree")
                if body:
                    yield (
                        SgRoot("[" + body.text()[1:-1] + "]", language).root(),
                        body.range().start.line,
                        test_module(call),
                    )


def scan(path, source, rules):
    active = [rule for rule in rules if applicable(path, rule)]
    findings = set()
    for lang in {rule["language"] for rule in active}:
        for tree, offset, test_context in syntax_trees(source, lang):
            for rule in active:
                if rule["language"] == lang:
                    for node in matching_nodes(tree, rule):
                        if rule.get("production_only") and (test_context or test_module(node)):
                            continue
                        findings.add(
                            Finding(
                                path, offset + node.range().start.line + 1, rule["id"]
                            )
                        )
    return sorted(findings)


def git_paths(*args):
    raw = subprocess.check_output(["git", *args, "-z"])
    return [path.decode() for path in raw.split(b"\0") if path]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--staged", action="store_true", help="Inspect index versions of staged files."
    )
    args = parser.parse_args()
    policy = tomllib.loads(read_source(POLICY, args.staged))
    rules = load_rules(policy)
    workflow = policy["workflow"]
    try:
        skill = read_source(workflow["skill"], args.staged)
        instructions = read_source(workflow["instructions"], args.staged)
    except (FileNotFoundError, subprocess.CalledProcessError):
        print("The required project standards skill or instructions are missing.")
        return 1
    if not skill.strip() or workflow["skill"] not in instructions:
        print("The project instructions must reference the required standards skill.")
        return 1
    paths = (
        git_paths("diff", "--cached", "--name-only", "--diff-filter=ACMR")
        if args.staged
        else git_paths("ls-files", "--cached", "--others", "--exclude-standard")
    )
    count = 0
    try:
        vendor = verified_git_files(policy["complexity"]["vendor"], args.staged, require_all=False)
    except (OSError, ValueError) as error:
        print(error)
        return 1
    for path in paths:
        if path in vendor:
            continue
        has_ast_rule = any(applicable(path, r) for r in rules)
        has_prpl_rule = Path(path).suffix in {".py", ".rs", ".mjs", ".js", ".prpl"}
        if not has_ast_rule and not has_prpl_rule:
            continue
        if not args.staged and not Path(path).exists():
            continue
        source = read_source(path, args.staged)
        issues = scan(path, source, rules) if has_ast_rule else []
        issues.extend(scan_inline_prpl(path, source))
        issues.extend(scan_prpl_raw_ui(path, source))
        for issue in sorted(set(issues)):
            print(f"{issue.path}:{issue.line}: {issue.rule}")
            count += 1
    print(f"Ownership violations: {count}")
    return int(count > 0)


if __name__ == "__main__":
    raise SystemExit(main())
