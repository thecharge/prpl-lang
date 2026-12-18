#!/usr/bin/env python3
"""Exercise the packaged compiler, workspace imports and six typed file codecs."""
import csv
import json
from pathlib import Path
import resource
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FORMATS = ("csv", "psv", "tsv", "jsonl", "json", "yaml")
CLI = Path(sys.argv[1]).resolve()


def run(cwd, *args, success=True):
    result = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=90)
    if (result.returncode == 0) != success:
        raise AssertionError(f"{args} exited {result.returncode}\n{result.stdout}{result.stderr}")
    return result.stdout + result.stderr


def account_validation(root):
    example = ROOT / "examples/account_types/main.prpl"
    for flags in [(), ("--coverage",)]:
        output = run(root, CLI, "test", *flags, example)
        assert "7 passed, 0 failed" in output, output
    bounded = root / "bounded.prpl"
    for value, valid in (("100", True), ("101", False), ('"wrong"', False)):
        bounded.write_text(f"type Seats = int(1, 100)\nlet count: Seats = {value}\n")
        output = run(root, CLI, "check", "--json", bounded, success=valid)
        if not valid:
            assert any(d["code"] == "E005" and d["line"] == 2 for d in json.loads(output)), output
    review = root / "account"
    review.mkdir()
    (review / "pkg.toml").write_bytes(example.with_name("pkg.toml").read_bytes())
    for email, expected in (("bad", "email must have 6 to 254 characters"),
                            ("broken.example", "use an address such as name@example.org")):
        edited = review / "main.prpl"
        edited.write_text(example.read_text().replace('"hello@example.org"', json.dumps(email)))
        diags = json.loads(run(root, CLI, "check", "--json", edited, success=False))
        assert any(d["code"] == "E005" and d["message"] == expected for d in diags), diags
    proof = run(root, CLI, "prove", example)
    assert proof.count("1 obligation(s)") == 2 and "2 proved, 0 not proved" in proof, proof
    variant = review / "weakened.prpl"
    source = example.read_text()
    variant.write_text(source.replace("type SeatCount = int(1, 100)", "type SeatCount = int(1, 101)"))
    for flags in [(), ("--coverage",)]:
        output = run(root, CLI, "test", *flags, variant, success=False)
        assert "FAIL seat limits include both endpoints" in output, output
    print("Account import passed native and VM tests, caught a changed seat limit, and discharged two Z3 obligations.")


def typed_files(root):
    source = (ROOT / "examples/typed_files/main.prpl").read_text()
    main = root / "main.prpl"
    main.write_text(source)
    binary = root / "readings"
    run(root, CLI, "build", main, "--tree-shake", "--optimize", "-o", binary)
    expected = [f"{fmt} north, west|east 42" for fmt in FORMATS]
    for command in [(binary,), (CLI, "run", "--vm", "--tree-shake", main)]:
        output = run(root, *command)
        assert output.splitlines() == expected, output
        for fmt, separator in zip(FORMATS, ",|\t"):
            with (root / f"readings.{fmt}").open(newline="") as file:
                assert list(csv.DictReader(file, delimiter=separator)) == [
                    {"station": "north, west|east", "count": "42", "online": "true"}
                ]
        for fmt in ("json", "jsonl"):
            value = json.loads((root / f"readings.{fmt}").read_text())
            row = value[0] if fmt == "json" else value
            assert row == {"station": "north, west|east", "count": 42, "online": True}
    # Independent documents exercise parsing without using the PRPL writer.
    main.write_text('''use "std/data"
type Reading = { station: text, count: int }
fn main(args: text[]): int {
    let source = read(args[0]) or exit "read failed"
    let doc = data.parse(source, args[1]) or exit "parse failed"
    let rows = doc as Reading[] or exit "schema failed"
    print("{rows[0].station}={rows[0].count}")
    return 0
}
''')
    run(root, CLI, "build", main, "-o", binary)
    for fmt in FORMATS:
        separator = {"csv": ",", "psv": "|", "tsv": "\t"}.get(fmt)
        if separator:
            text = f'station{separator}count\r\n"north{separator}""A""\nB"{separator}42\r\n'
            good = f'north{separator}"A"\nB=42'
            malformed = f"station{separator}count\nonly_one\n"
            missing = "station\nnorth\n"
        else:
            good = "north=42"
            text, missing = [
                (json.dumps(row) if fmt == "jsonl" else json.dumps([row]))
                for row in ({"station": "north", "count": 42}, {"station": "north"})
            ]
            if fmt == "yaml":
                text = "- station: north\n  count: 42\n"
            malformed = "["
        file = root / f"input.{fmt}"
        for contents, status in ((text, good), (malformed, "parse failed"), (missing, "schema failed")):
            file.write_text(contents)
            ok = status == good
            for command in ((binary,), (CLI, "run", "--vm", main, "--")):
                output = run(root, *command, file.name, fmt, success=ok)
                assert status in output, (fmt, command, status, output)
    verify_nested_records(root, binary)
    verify_yaml_tokens(root, binary, main)
    print("Six format round trips, external documents, nested records and parse/schema failures passed on both engines.")


def verify_yaml_tokens(root, binary, main):
    run(root, CLI, "build", main, "-o", binary)
    source = root / "quoted.yaml"
    for text, expected, valid in (
        ('- station: "north: #1"\n  count: 42\n', "north: #1=42", True),
        ('- station: "unclosed\n', "parse failed", False),
    ):
        source.write_text(text)
        for command in ((binary,), (CLI, "run", "--vm", main, "--")):
            output = run(root, *command, source.name, "yaml", success=valid)
            if valid:
                assert output.splitlines() == [expected], output
            else:
                assert expected in output, output


def verify_nested_records(root, binary):
    nested = root / "nested.prpl"
    nested.write_text('''use "std/data"
type Reading = { count: int }
type Station = { readings: Reading[] }
fn main(args: text[]): int {
    let source = read(args[0]) or exit "read failed"
    let doc = data.parse(source, args[1]) or exit "parse failed"
    let result = doc as Station[]
    if result is ValidationError { print(result.path) }
    let stations = result or exit "schema failed"
    print("{stations[0].readings[0].count}")
    return 0
}
''')
    run(root, CLI, "build", nested, "-o", binary)
    body = root / "nested.json"
    for text, expected, ok in (
        ('[{"readings":[{"count":9007199254740993}]}]', "9007199254740993", True),
        ('[{"readings":[{"count":"bad"}]}]', "schema failed", False),
        ('[{"readings":{}}]', "schema failed", False),
        ('[{"readings":[{}]}]', "schema failed", False),
        ('[{"readings":[{"count":01}]}]', "parse failed", False),
    ):
        body.write_text(text)
        for command in ((binary,), (CLI, "run", "--vm", nested, "--")):
            output = run(root, *command, body.name, "json", success=ok)
            assert expected in output, output
            if expected == "schema failed":
                path = "[0].readings" if '"readings":{}' in text else "[0].readings[0].count"
                assert path in output.splitlines(), output

    body = root / "nested.yaml"
    for text, expected, valid in (
        ("- readings:\n  - count: 9007199254740993\n", "9007199254740993", True),
        ("- readings: [}\n", "parse failed", False),
    ):
        body.write_text(text)
        for command in ((binary,), (CLI, "run", "--vm", nested, "--")):
            output = run(root, *command, body.name, "yaml", success=valid)
            assert expected in output, output


def packages(root):
    root.mkdir()
    (root / "pkg.toml").write_text('[workspace]\nmembers = ["packages/*"]\n')
    for name, imports, code in (
        ("base", "", "export fn seven(): int { return 7 }\n"),
        ("math", 'base = { workspace = true }', 'use "base"\nexport fn answer(): int { return base.seven() * 6 }\nexport fn unused_fn(): int { return 13 }\n'),
        ("app", 'math = { workspace = true }', 'use "math"\nprint("{math.answer()}")\n'),
    ):
        pkg = root / "packages" / name
        pkg.mkdir(parents=True)
        level = 1 if name == "app" else 2
        (pkg / "pkg.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "1.0.0"\nlevel = {level}\n[dependencies]\n{imports}\n'
        )
        (pkg / ("main.prpl" if name == "app" else "lib.prpl")).write_text(code)
    main = root / "packages/app/main.prpl"
    for shake in (False, True):
        for optimize in (False, True):
            flags = (["--tree-shake"] if shake else ["--no-tree-shake"]) + (["--optimize"] if optimize else [])
            run(root, CLI, "build", main, *flags, "-o", root / "app")
            assert run(root, root / "app").strip() == "42"
            run(root, CLI, "build", main, *flags, "--emit-c", "-o", root / "app.c")
            assert ("unused_fn" in (root / "app.c").read_text()) == (not shake)
    print("All four compiler flag combinations preserved the three-package program and its reachable code.")


def union_fields(root):
    main = root / "contact.prpl"
    main.write_text('''use "std/data"
type Address = { city: text }
type EmailAddress = { email: text }
type Contact = Address | EmailAddress
type Account = { addresses: Contact[] }
fn main(args: text[]): int {
    let doc = data.parse(args[0], "json") or exit "parse failed"
    let account = doc as Account or exit "invalid address"
    print("{len(account.addresses)}")
    return 0
}
''')
    binary = root / "contact"
    run(root, CLI, "build", main, "--tree-shake", "--optimize", "-o", binary)
    for rows, ok in (([{"city": "Sofia"}, {"email": "a@example.org"}], True), ([{"other": "x"}], False)):
        for cmd in ((binary,), (CLI, "run", "--vm", main, "--")):
            output = run(root, *cmd, json.dumps({"addresses": rows}), success=ok)
            assert ("2" if ok else "invalid address") in output, output


def argument_faults(root):
    main = root / "arguments.prpl"
    main.write_text('''fn ignore(value: int): int { return 7 }
fn main(args: text[]): int {
    print("{ignore(div(1, len(args)))}")
    return 0
}
''')
    binary = root / "arguments"
    for flags in ([], ["--optimize"], ["--tree-shake"], ["--tree-shake", "--optimize"]):
        run(root, CLI, "build", main, *flags, "-o", binary)
        assert "7" == run(root, binary, "one").strip()
        assert "F004" in run(root, binary, success=False)


def preserve_output_on_error(root):
    main = root / "write_error.prpl"
    main.write_text('''use "std/data"
let unsupported = [{ nested: [1, 2] }]
let encoded = data.format(unsupported, "tsv") or exit "cannot encode nested columns"
write("existing.tsv", encoded) or exit "write failed"
''')
    binary = root / "write_error"
    run(root, CLI, "build", main, "-o", binary)
    original = root / "existing.tsv"
    original.write_text("original\n")
    for cmd in ((binary,), (CLI, "run", "--vm", main)):
        assert "cannot encode nested columns" in run(root, *cmd, success=False)
        assert original.read_text() == "original\n"


def memory(root):
    main = root / "memory.prpl"
    main.write_text('''use "std/mem"
let failure = mem.limit(128, () => {
    let xs = for i in 0..128 { yield i }
    return len(xs)
})
if failure is MemoryError.Full(needed, limit) {
    assert(needed > 0 && limit == 128, "wrong budget failure")
    print("full")
}
let recovered = mem.limit(65536, () => {
    let xs = for i in 0..8 { yield i }
    return len(xs)
}) or exit "failed to recover"
assert(recovered == 8, "wrong value after recovery")
print("recovered")
''')
    for engine in ("tree", "slab", "heap"):
        binary = root / engine
        run(root, CLI, "build", main, "--level", "2", "--mem-engine", engine, "-o", binary)
        assert run(root, binary).splitlines() == ["full", "recovered"]
    main.write_text('let chunk = "x".repeat(1024)\nlet value = chunk.repeat(100000)\nprint("{byte_len(value)}")\n')
    for engine in ("tree", "slab", "heap"):
        binary = root / engine
        run(root, CLI, "build", main, "--mem-engine", engine, "-o", binary)
        result = subprocess.run([binary], cwd=root, capture_output=True, text=True, timeout=30,
                                preexec_fn=limit_child_memory)
        assert result.returncode == 2 and "F008" in result.stderr, (engine, result)
    print("Tree, slab and heap recovered after a language budget error and reported F008 on allocator exhaustion.")


def limit_child_memory():
    bound = 64 * 1024 * 1024
    resource.setrlimit(resource.RLIMIT_AS, (bound, bound))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="prpl-alpha4-") as directory:
        root = Path(directory)
        account_validation(root)
        typed_files(root)
        union_fields(root)
        argument_faults(root)
        preserve_output_on_error(root)
        packages(root / "workspace")
        memory(root)
