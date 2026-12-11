"""Integration tests: the parser, checker, and runtime working together."""

from kit import case
from factories import diagnostics, execute, project, prpl


@case("02-integration/01-checker/01-let-is-constant", "integration")
def let_cannot_change(doc):
    """# A let value cannot change
    The checker stops a change to a value without `mut`. The code is E003."""
    codes = doc.show("codes", diagnostics("let n = 1\nn = 2\n"))
    assert codes == ["E003"]


@case("02-integration/01-checker/02-cap-shared-write", "integration")
def cap_loop_cannot_write_outside(doc):
    """# Parallel rounds cannot share a value
    A `cap` loop that changes an outside value gives E004. Rounds would race."""
    codes = doc.show("codes", diagnostics("let mut total = 0\nfor i in 0..4 cap 2 {\n    total += i\n}\n"))
    assert codes == ["E004"]


@case("02-integration/01-checker/03-taint", "integration")
def tainted_text_cannot_reach_a_sink(doc):
    """# Outside text cannot reach a database
    Text from outside the program is tainted. A query built from it gives E016."""
    src = (
        'use "std/db"\n'
        'let wanted = env("USER_ID") or "1"\n'
        'let rows = db.query("SELECT * FROM users WHERE id = {wanted}") or exit "no"\n'
        "print(len(rows))\n"
    )
    codes = doc.show("codes", diagnostics(src))
    assert codes == ["E016"], codes


@case("02-integration/02-runtime/01-backends-agree", "integration")
def backends_give_the_same_output(doc):
    """# Both memory backends agree
    The tree and slab backends must print the same text. Only time and memory may differ."""
    src = "let xs = for i in 0..50 {\n    yield [i, i * i]\n}\nprint(len(xs))\nprint(xs[49])\n"
    tree = doc.show("tree", execute(src, memory="tree"))
    slab = doc.show("slab", execute(src, memory="slab"))
    assert tree == slab == "50\n[49, 2401]\n"


@case("02-integration/02-runtime/02-cap-is-deterministic", "integration")
def cap_gives_the_same_list_for_any_seed(doc):
    """# Parallel loops give the same list every time
    The scheduler seed changes the order of work. It never changes the result."""
    src = "let xs = for i in 0..8 cap 4 {\n    sleep(10 * (8 - i))\n    yield i * 3\n}\nprint(xs)\n"
    outs = {execute(src, seed=s) for s in range(5)}
    doc.show("different outputs over 5 seeds", len(outs))
    doc.show("output", outs.pop())
    assert len(outs) == 0


@case("02-integration/02-runtime/03-overflow", "integration")
def overflow_is_a_fault(doc):
    """# Overflow stops the program
    A whole number that grows past its limit is a fault, F002. It never wraps silently."""
    code = doc.show("result", execute("let n: i8 = 120\nlet m = n + 10\nprint(m)\n", level=3))
    assert code == "F002"


@case("02-integration/02-runtime/04-defer-order", "integration")
def defer_runs_last_first(doc):
    """# Cleanup runs in reverse order
    `defer` lines run when the block ends. The last one runs first."""
    src = 'fn work() {\n    defer print("first defer")\n    defer print("second defer")\n    print("body")\n}\nwork()\n'
    out = doc.show("output", execute(src).splitlines())
    assert out == ["body", "second defer", "first defer"]


@case("02-integration/03-packages/01-two-files-one-package", "integration")
def files_in_a_folder_share_names(doc):
    """# Files in one folder are one package
    A function in one file can call a function in another file of the same folder."""
    root = project(
        {
            "pkg.toml": '[package]\nname = "app"\nlevel = 2\n',
            "main.prpl": 'print(greet("Ana"))\n',
            "greet.prpl": 'fn greet(n: text): text {\n    return "Hi {n}"\n}\n',
        }
    )
    code, out, err = prpl("run", root + "/main.prpl")
    doc.show("exit", code)
    doc.show("output", out.strip())
    assert code == 0 and out == "Hi Ana\n", err


@case("02-integration/03-packages/02-private-by-default", "integration")
def names_are_private_by_default(doc):
    """# Names are private by default
    Another package can use only names marked `export`. Other names give E002."""
    root = project(
        {
            "pkg.toml": '[package]\nname = "app"\nlevel = 2\n',
            "main.prpl": 'use "app/tools"\nprint(tools.hidden())\n',
            "tools/a.prpl": "fn hidden(): int {\n    return 1\n}\n",
        }
    )
    code, out, err = prpl("run", root + "/main.prpl")
    doc.show("exit", code)
    doc.show("first line", err.splitlines()[0].split(": ", 1)[1])
    assert code == 3 and "E002" in err


@case("02-integration/01-checker/04-assert-is-not-return", "integration")
def assert_does_not_end_a_function(doc):
    """# assert does not end a function
    A function that ends with `assert` can still reach its end without a value. So it gives E007."""
    codes = doc.show("codes", diagnostics("fn f(n: int): int {\n    assert(n > 0)\n}\nprint(f(1))\n"))
    assert codes == ["E007"], codes
