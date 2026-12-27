"""Bundle exact Cargo replacement spans into switchable Rust function bodies.

The caller verifies all named outcomes before issuing qualification receipts.
"""

from collections import defaultdict
from dataclasses import dataclass, field
import hashlib
import os
import json
from pathlib import Path
import re
import subprocess
import tempfile


@dataclass
class Schema:
    text: str
    arms: dict[int, range]
    names: dict[int, str]
    edits: dict[int, tuple] = field(default_factory=dict)


def offsets(text, span):
    lines = text.splitlines(keepends=True)
    bounds = []
    for side in ("start", "end"):
        point = span[side]
        line, column = point["line"] - 1, point["column"] - 1
        if not (0 <= line < len(lines) and 0 <= column <= len(lines[line].rstrip("\r\n"))):
            raise ValueError("Invalid source position")
        bounds.append(sum(map(len, lines[:line])) + column)
    if bounds[0] >= bounds[1]:
        raise ValueError("Empty or reversed replacement")
    return tuple(bounds)


def body(text, row):
    function = row.get("function")
    if not function:
        raise ValueError("No function body for " + row["name"])
    begin, end = offsets(text, function["span"])
    start, stop = offsets(text, row["span"])
    # Cargo spans include outer documentation, often with source examples containing braces.
    signature = re.search(r"(?m)^[ \t]*(?:pub(?:\([^)]*\))? +)?(?:async +)?fn +\w+",
                          text[begin:start])
    brace = text.find("{", begin + signature.end(), start) if signature else -1
    if brace == -1 or stop >= end or text[end - 1] != "}":
        raise ValueError("Unsupported function body for " + row["name"])
    return (brace + 1, end - 1), (start, stop)


CONSTANT = re.compile(
    r"(?m)^(?P<prefix>[ \t]*(?:pub(?:\([^)]*\))? +)?)const +(?P<name>[A-Z][A-Z_0-9]*)"
    r" *: *(?P<kind>[iu](?:8|16|32|64|128|size)|bool) *= *(?P<value>[^;\n]+);[ \t]*$"
)


def constant(text, row):
    start, stop = offsets(text, row["span"])
    for item in CONSTANT.finditer(text):
        begin, end = item.span("value")
        if begin <= start < stop <= end:
            return item, (start, stop)
    raise ValueError("Unsupported constant: " + row["name"])


def verify_diff(text, row, start, stop):
    """Check both halves of cargo-mutants' hunk before using its coordinates."""
    if "diff" not in row:
        return
    lines = row["diff"].splitlines(keepends=True)
    header = re.match(r"@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@", lines[2])
    if not header or lines[0].rstrip() != "--- " + row["file"]:
        raise ValueError("Unsupported Cargo diff: " + row["name"])
    replacement = row["replacement"] + " /* ~ changed by cargo-mutants ~ */"
    changed = text[:start] + replacement + text[stop:]
    for index, (source, sign) in enumerate(((text, "-"), (changed, "+")), 1):
        first = int(header[index]) - 1
        hunk = [line[1:] for line in lines[3:] if line[0] in (" ", sign)]
        if not hunk or source.splitlines(keepends=True)[first:first + len(hunk)] != hunk:
            raise ValueError("Stale Cargo diff: " + row["name"])


def regions(text, rows):
    """A mutation of a local function also selects its enclosing function's body."""
    groups = defaultdict(list)
    constants = {}
    for number, row in rows.items():
        if row.get("function"):
            region, (start, stop) = body(text, row)
        else:
            item, (start, stop) = constant(text, row)
            region = item.span("value")
            constants[region] = item
        verify_diff(text, row, start, stop)
        groups[region].append((number, start, stop, row["replacement"], region[0]))
    outer = None
    for region in sorted(groups, key=lambda span: (span[0], -span[1])):
        if outer and region[0] < outer[1]:
            if region[1] > outer[1] or region in constants or outer in constants:
                raise ValueError("Overlapping function bodies")
            groups[outer].extend(groups.pop(region))
        else:
            outer = region
    return groups, constants


def accessor(name):
    return "__prpl_case_" + name.lower()


def activation(number):
    """Emit a witness only when this specific replacement executes."""
    return (
        "{\nstatic SEEN: ::std::sync::Once = ::std::sync::Once::new();\n"
        "SEEN.call_once(|| {\n"
        'if let Some(path) = ::std::env::var_os("PRPL_RUST_ACTIVATION") {\n'
        f'::std::fs::write(path, b"{number}\\n").expect("Cannot record mutation activation");\n'
        "}\n});\n}\n"
    )


def position(text):
    return text.count("\n") + 1, len(text) - text.rfind("\n")


def iterator_wrapper(row):
    """Keep distinct concrete iterators behind the declared item contract."""
    signature = (row.get("function") or {}).get("return_type") or ""
    if not signature.startswith("-> impl "):
        return "", ""
    trait = signature.removeprefix("-> impl ")
    if not re.fullmatch(r"Iterator<Item\s*=.+>", trait):
        raise ValueError("Unsupported opaque return type: " + signature)
    return "::std::boxed::Box::new({", "}) as ::std::boxed::Box<dyn " + trait + " + '_>"


def emit(text, rows):
    groups, constants = regions(text, rows)
    result, arms, edits, offset = "", {}, {}, 0
    for (begin, end), choices in sorted(groups.items()):
        item = constants.get((begin, end))
        prefix, suffix = iterator_wrapper(rows[choices[0][0]])
        if item:
            result += text[offset:item.start()] + item["prefix"]
            result += f'fn {accessor(item["name"])}() -> {item["kind"]} {{'
        else:
            result += text[offset:begin]
        result += '\nmatch ::std::env::var("PRPL_RUST_CASE").as_deref() {\n'
        for number, start, stop, replacement, trigger in choices:
            # Give each variant the function's actual return type, never another
            # branch's inferred type. Constants still undergo compile-time evaluation.
            result += f'Ok("{number}") => {{\n'
            if trigger == begin:
                result += activation(number)
            result += ("const" if item else "return") + " {\n"
            first = result.count("\n") + 1
            result += prefix + text[begin:trigger]
            if trigger != begin:
                result += activation(number)
            result += text[trigger:start]
            edit_start = position(result)
            result += replacement
            edits[number] = edit_start, position(result)
            result += text[stop:end] + suffix + "\n"
            arms[number] = range(first, result.count("\n") + 1)
            result += "}\n},\n"
        if item:
            result += "_ => const {" + text[begin:end] + "}\n}\n}"
            offset = item.end()
        else:
            result += "_ => {}\n}\n" + prefix + text[begin:end] + suffix
            offset = end
    schema = Schema(result + text[offset:], arms, {n: row["name"] for n, row in rows.items()}, edits)
    return schema, [item["name"] for item in constants.values()]


def bind_constants(schemas, constants):
    """Redirect qualified uses, including aliases in sibling modules and tests."""
    if len(set(constants)) != len(constants):
        raise ValueError("Ambiguous mutation constant")
    for name in constants:
        token = re.compile(r"\b" + name + r"\b")
        qualified = re.compile(r"(?<=::)" + name + r"\b")
        uses = 0
        for schema in schemas.values():
            if name not in schema.text:
                continue
            schema.text, count = qualified.subn(accessor(name) + "()", schema.text)
            if token.search(schema.text):
                raise ValueError("Unqualified mutation constant " + name)
            uses += count
        if not uses:
            raise ValueError("No qualified uses of mutation constant " + name)


def validate(rows):
    names = {row["name"] for row in rows.values()}
    if not rows or len(names) != len(rows) or any(type(n) is not int or n < 1 for n in rows):
        raise ValueError("Missing or repeated mutation")


def render(text, rows):
    validate(rows)
    schema, constants = emit(text, rows)
    bind_constants({"module": schema}, constants)
    return schema


def bind_external_uses(schemas, constants, root):
    symbols = [name.encode() for name in constants]
    sources = root / "crates" if (root / "crates").is_dir() else root
    for file in sources.rglob("*.rs"):
        relative = file.relative_to(root).as_posix()
        if relative in schemas or "target" in file.relative_to(root).parts:
            continue
        if file.resolve() != file:
            raise ValueError("Unexpected linked Rust source")
        data = file.read_bytes()
        if any(symbol in data for symbol in symbols):
            schemas[relative] = Schema(data.decode(), {}, {})
    bind_constants(schemas, constants)


def render_inventory(rows, root):
    """Render from pristine source. A retry may pass sparse, stable case IDs."""
    root = Path(root).resolve()
    selected = rows if isinstance(rows, dict) else dict(enumerate(rows, 1))
    validate(selected)
    files = defaultdict(dict)
    for number, row in selected.items():
        path = Path(row["file"])
        if (path.is_absolute() or ".." in path.parts or path.suffix != ".rs"
                or path.as_posix() != row["file"] or (root / path).resolve() != root / path):
            raise ValueError("Invalid source path")
        files[row["file"]][number] = row
    schemas, constants = {}, []
    for path, group in files.items():
        schemas[path], names = emit((root / path).read_text(), group)
        constants.extend(names)
    if constants:
        bind_external_uses(schemas, constants, root)
    if sorted(n for schema in schemas.values() for n in schema.arms) != sorted(selected):
        raise ValueError("Missing rendered mutation")
    return schemas


LET_CHAIN = "`||` operators are not supported in let chain conditions"


def valid_rejection(label):
    """Recognize only emitted rustc error codes, the overflow lint and the exact let-chain diagnostic."""
    return isinstance(label, str) and (
        bool(re.fullmatch(r"E[0-9]{4}", label)) or label in ("arithmetic_overflow", LET_CHAIN)
    )


def error_kind(diagnostic, primary):
    code = (diagnostic.get("code") or {}).get("code", "")
    if valid_rejection(code) and code.startswith("E"):
        return code
    message = diagnostic["message"]
    if code == "arithmetic_overflow" and message == "this arithmetic operation will overflow":
        return code
    # rustc emits no code for the invalid operator produced by && -> || in a let chain.
    if not code and message == LET_CHAIN:
        for span in primary:
            line, = span["text"]
            if line["text"][line["highlight_start"] - 1:line["highlight_end"] - 1] != "||":
                raise ValueError("Expected the invalid let-chain operator")
        return message
    raise ValueError("Unattributed compiler error: " + message)


def check_edit(source, number, span):
    """Reject errors from generated dispatch code or unchanged parts of the copied body."""
    if number not in source.edits or not span.get("text"):
        raise ValueError("Missing compiler source or replacement coordinates")
    start, stop = source.edits[number]
    first = (span["line_start"], span["column_start"])
    last = (span["line_end"], span["column_end"])
    if max(start, first) >= min(stop, last):
        raise ValueError("Compiler error outside the replacement")
    actual = source.text.splitlines()[first[0] - 1:last[0]]
    if actual != [line["text"] for line in span["text"]]:
        raise ValueError("Compiler span does not match the generated source")


def owner(schemas, diagnostic, root):
    primary = [span for span in diagnostic["spans"] if span["is_primary"]]
    code = error_kind(diagnostic, primary)
    owners = set()
    for span in primary:
        path = (root / span["file_name"]).resolve()
        source = schemas.get(path)
        matches = [] if not source else [
            n for n, lines in source.arms.items()
            if span["line_start"] in lines and span["line_end"] in lines
        ]
        if len(matches) != 1:
            raise ValueError("Unattributed compiler error: " + diagnostic["message"])
        check_edit(source, matches[0], span)
        owners.add(matches[0])
    if len(owners) != 1:
        raise ValueError("Cross-variant compiler error")
    return owners.pop(), code


def rejected_inventory(schemas, output, root, *, witnesses=None):
    """Accept only coded, variant-local errors from rustc or Cargo JSON lines."""
    root = Path(root).resolve()
    sources = {(root / name).resolve(): schema for name, schema in schemas.items()}
    decisions = {}
    for line in output.splitlines():
        diagnostic = json.loads(line)
        if diagnostic.get("reason") in ("compiler-artifact", "build-script-executed", "build-finished"):
            continue
        if diagnostic.get("reason") == "compiler-message":
            diagnostic = diagnostic["message"]
        if diagnostic.get("level") in ("warning", "note", "help", "failure-note"):
            continue
        if diagnostic.get("level") != "error":
            raise ValueError("Unexpected compiler diagnostic")
        if not diagnostic["spans"] and diagnostic["message"].startswith("aborting due to"):
            continue
        number, code = owner(sources, diagnostic, root)
        if decisions.setdefault(number, code) != code:
            raise ValueError("Inconsistent compiler rejection for a single replacement")
        if witnesses is not None and number not in witnesses:
            witnesses[number] = diagnostic
    if not decisions:
        raise ValueError("Compiler failed without a variant-specific error")
    return decisions


def rejected(schema, output, path="schema.rs"):
    return rejected_inventory({str(path): schema}, output, Path.cwd())


def compile_module(path, rows, directory):
    """Compile a self-contained Rust test module. Retry only as a group after type errors."""
    text = path.read_text()
    pending = dict(enumerate(rows, 1))
    errors = {}
    generated = directory / "schema.rs"
    binary = directory / "suite"
    for attempt in range(1, 4):
        schema = render(text, pending)
        generated.write_text(schema.text)
        run = subprocess.run(["rustc", "--edition=2024", "--test", "--error-format=json",
                              generated, "-o", binary], text=True, capture_output=True, timeout=90)
        if run.returncode == 0:
            return schema, binary, errors, attempt
        for key, code in rejected(schema, run.stderr, generated).items():
            errors[pending.pop(key)["name"]] = code
    raise ValueError("Bundle did not compile")


def exercise(binary, case):
    env = dict(os.environ)
    env.pop("PRPL_RUST_CASE", None)
    if case:
        env["PRPL_RUST_CASE"] = str(case)
    with tempfile.TemporaryDirectory() as work:
        marker = Path(work) / "activation"
        env["PRPL_RUST_ACTIVATION"] = str(marker)
        result = subprocess.run([binary, "--test-threads=1"], env=env, text=True, capture_output=True, timeout=10)
        observed = marker.read_bytes() if marker.is_file() else None
        if observed != (f"{case}\n".encode() if case else None):
            raise ValueError("Missing or unexpected activation marker")
    passed = re.findall(r"^test (\S+) \.\.\. ok$", result.stdout, re.M)
    failed = re.findall(r"^test (\S+) \.\.\. FAILED$", result.stdout, re.M)
    if result.returncode != (101 if failed else 0) or not (passed or failed):
        raise ValueError("Test failure without a named assertion")
    return sorted(passed + failed), failed


def replay(path: Path, rows, directory):
    if any(row["file"] != path.as_posix() for row in rows):
        raise ValueError("Wrong source file")
    schema, binary, errors, attempts = compile_module(path, rows, directory)
    tests, failures = exercise(binary, None)
    if failures:
        raise ValueError("Baseline failed")
    caught = {}
    for number, name in schema.names.items():
        names, failures = exercise(binary, number)
        if names != tests or not failures:
            raise ValueError("Missing detection for " + name)
        caught[name] = failures
    if exercise(binary, None) != (tests, []):
        raise ValueError("Baseline did not recover")
    if set(caught) | set(errors) != {row["name"] for row in rows} or len(caught) + len(errors) != len(rows):
        raise ValueError("Incomplete bundle")
    return dict(binary=hashlib.sha256(binary.read_bytes()).hexdigest(), tests=tests, caught=caught,
                compiler_errors=errors, compiler_invocations=attempts)
