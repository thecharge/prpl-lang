# Inside the PRPL VM, by Its Tests

## Unit tests

### Lexer

#### Numbers can have underscores

The lexer drops `_` inside numbers. So `1_000` is one thousand.
Hex and binary numbers become whole numbers too.

```python
def numbers_drop_underscores(doc):
    toks = doc.show("tokens", tokens("let n = 1_000 + 0xFF + 0b101 + 2.5"))
    nums = [v for k, v in toks if k == "NUM"]
    assert nums == [1000, 255, 5, 2.5], nums
```

```python
def tokens(src):
    """Lex PRPL text. Returns (kind, value) pairs without line breaks."""
    return [(t.kind, t.val) for t in join_lines(lex(src)) if t.kind not in ("NL", "EOF")]
```

Output:

```console
tokens: [('KW', 'let'), ('NAME', 'n'), ('OP', '='), ('NUM', 1000), ('OP', '+'), ('NUM', 255), ('OP', '+'), ('NUM', 5), ('OP', '+'), ('NUM', 2.5)]
```

#### A unit sticks to its number

`9.81<m/s^2>` is one token. The unit has no space before it.
A number with a unit is always a decimal.

```python
def units_stick_to_numbers(doc):
    from prplvm.lexer import lex

    tok = [t for t in lex("let g = 9.81<m/s^2>") if t.kind == "NUM"][0]
    doc.show("value", tok.val)
    doc.show("unit", tok.unit)
    assert tok.val == 9.81 and tok.unit == {"m": 1, "s": -2}
```

Output:

```console
value: 9.81
unit: {'m': 1, 's': -2}
```

#### Keywords are reserved

A keyword cannot be a name. The lexer marks it as a keyword, not a name.

```python
def keywords_are_reserved(doc):
    toks = doc.show("tokens", tokens("let mut cap = 5"))
    assert ("KW", "mut") in toks and ("KW", "cap") in toks
```

```python
def tokens(src):
    """Lex PRPL text. Returns (kind, value) pairs without line breaks."""
    return [(t.kind, t.val) for t in join_lines(lex(src)) if t.kind not in ("NL", "EOF")]
```

Output:

```console
tokens: [('KW', 'let'), ('KW', 'mut'), ('KW', 'cap'), ('OP', '='), ('NUM', 5)]
```

#### A line can continue

A line that ends with `+` goes on to the next line.
A next line that starts with `|>` also continues the line.

```python
def lines_join_after_operators(doc):
    toks = tokens("let x = 1 +\n    2\nlet y = xs\n    |> sum()")
    doc.show("tokens", toks)
    assert toks.count(("KW", "let")) == 2
```

```python
def tokens(src):
    """Lex PRPL text. Returns (kind, value) pairs without line breaks."""
    return [(t.kind, t.val) for t in join_lines(lex(src)) if t.kind not in ("NL", "EOF")]
```

Output:

```console
tokens: [('KW', 'let'), ('NAME', 'x'), ('OP', '='), ('NUM', 1), ('OP', '+'), ('NUM', 2), ('KW', 'let'), ('NAME', 'y'), ('OP', '='), ('NAME', 'xs'), ('OP', '|>'), ('NAME', 'sum'), ('OP', '('), ('OP', ')')]
```

### Parser

#### Math comes before comparison

`a + b * 2 > c` groups as `(a + (b * 2)) > c`.

```python
def math_binds_tighter_than_compare(doc):
    e = first_expr("a + b * 2 > c")
    doc.show("top", e.op)
    doc.show("left", e.left.op)
    doc.show("left.right", e.left.right.op)
    assert (e.op, e.left.op, e.left.right.op) == (">", "+", "*")
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")


def first_expr(src):
    """Parse one line and return the expression of its first statement."""
    item = program(src).items[0]
    return getattr(item, "expr", None) or getattr(item, "value", None)
```

Output:

```console
top: >
left: +
left.right: *
```

#### Three forms of for

`for x in xs` walks a list. `for test` repeats while true. Plain `for` repeats forever.

```python
def three_forms_of_for(doc):
    prog = program("for x in xs {\n    skip\n}\nfor n < 3 {\n    stop\n}\nfor {\n    stop\n}\n")
    kinds = []
    for item in prog.items:
        kinds.append(item.form)
    doc.show("forms", kinds)
    assert len(set(kinds)) == 3, kinds
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")
```

Output:

```console
forms: ['each', 'cond', 'forever']
```

#### Comparisons do not chain

`a < b < c` is an error with a fix. Write `a < b && b < c` instead.

```python
def comparisons_do_not_chain(doc):
    from prplvm.errors import CompileError

    try:
        program("let ok = a < b < c")
        raise AssertionError("it parsed")
    except CompileError as e:
        doc.show("code", e.code)
        doc.show("fix", e.fix)
        assert e.code == "E001"
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")
```

Output:

```console
code: E001
fix: Write a < b && b < c.
```

#### cap takes a number or auto

`cap 4` and `cap auto` are valid. A name after `cap` is an error.
The mutation tests found that no test checked this.

```python
def cap_takes_a_number_or_auto(doc):
    from prplvm.errors import CompileError

    program("for x in xs cap 4 {\n    skip\n}\nfor x in xs cap auto {\n    skip\n}\n")
    try:
        program("for x in xs cap n {\n    skip\n}\n")
        raise AssertionError("cap n parsed")
    except CompileError as e:
        doc.show("cap n", e.code)
        assert e.code == "E001"
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")
```

Output:

```console
cap n: E001
```

#### is comes before &&

`a is Shape.Circle(r) && r > 1` groups as `(a is ...) && (r > 1)`.
The mutation tests found that no test checked this.

```python
def is_binds_tighter_than_and(doc):
    e = first_expr("a is Shape.Circle(r) && r > 1")
    doc.show("top", e.op)
    doc.show("left", e.left.kind)
    assert e.op == "&&" and e.left.kind == "Is"
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")


def first_expr(src):
    """Parse one line and return the expression of its first statement."""
    item = program(src).items[0]
    return getattr(item, "expr", None) or getattr(item, "value", None)
```

Output:

```console
top: &&
left: Is
```

#### A field name can be a keyword

After a dot, a keyword is a field name. So `job.type` and `trip.in` work.

```python
def a_field_name_can_be_a_keyword(doc):
    e = first_expr("job.type")
    doc.show("kind", e.kind)
    doc.show("field", e.name)
    assert e.kind == "Field" and e.name == "type"
```

```python
def program(src):
    """Parse PRPL text into a program node."""
    return parse(src, "case.prpl")


def first_expr(src):
    """Parse one line and return the expression of its first statement."""
    item = program(src).items[0]
    return getattr(item, "expr", None) or getattr(item, "value", None)
```

Output:

```console
kind: Field
field: type
```

### Values

#### Values print the way you write them

Text inside a record has quotes. Decimals always show a point.

```python
def values_print_as_source(doc):
    text = doc.show("record", show(Record(name="Ada", age=36)))
    num = doc.show("float", show(6.0))
    assert text == '{ name: "Ada", age: 36 }' and num == "6.0"
```

Output:

```console
record: { name: "Ada", age: 36 }
float: 6.0
```

#### Equal means the same structure

Two records are equal when every field is equal. Lists must also have the same order.

```python
def equal_compares_structure(doc):
    same = doc.show("same records", equal(Record(a=1, b=[1, 2]), Record(a=1, b=[1, 2])))
    order = doc.show("lists in another order", equal([1, 2], [2, 1]))
    assert same is True and order is False
```

Output:

```console
same records: True
lists in another order: False
```

#### Sized numbers keep their type

A `u8` value remembers that it is a `u8`. A copy keeps the same type.

```python
def sized_ints_keep_their_type(doc):
    import copy

    v = SInt(200, "u8")
    doc.show("type", v.ty)
    doc.show("copy type", copy.deepcopy(v).ty)
    assert copy.deepcopy(v).ty == "u8"
```

Output:

```console
type: u8
copy type: u8
```

#### Quantities compare value and unit

Two quantities are equal only when the number and the unit are both the same.

```python
def quantities_compare_value_and_unit(doc):
    from prplvm.values import Quantity

    same = doc.show("1 m and 1 m", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"m": 1})]))
    other = doc.show("1 m and 1 s", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"s": 1})]))
    assert same is True and other is False
```

Output:

```console
1 m and 1 m: True
1 m and 1 s: False
```

### Static types

#### Type rules, one row each

Each row is a small program. The checker must give exactly the listed error codes, without running anything.

```python
def type_rules_by_example(doc):
    run_rows(doc, ROWS, lambda body: "fn t() {\n" + "\n".join("    " + ln for ln in body.split("\n")) + "\n}\n")
```

Output:

```console
int into int: ok no errors
int into float: ok ['E005']
float into int: ok ['E005']
text into int: ok ['E005']
unit into same unit: ok no errors
plain float into a unit: ok ['E005']
other unit: ok ['E012']
unit math: ok no errors
unit math wrong: ok ['E012']
unit power: ok no errors
unit add: ok ['E012']
unit compare: ok ['E012']
unit equal: ok ['E012']
int plus float: ok ['E010']
int times int: ok no errors
int divide: ok ['E009']
float divide: ok no errors
int power: ok no errors
float power int: ok no errors
int power float: ok ['E010']
modulo: ok no errors
text plus text: ok no errors
text plus int: ok ['E005']
compare text: ok no errors
compare bool: ok ['E005']
equal int text: ok ['E005']
and needs bool: ok ['E005']
or needs bool: ok ['E005']
not needs bool: ok ['E005']
minus needs number: ok ['E005']
if needs bool: ok ['E005']
for test needs bool: ok ['E005']
null into optional: ok no errors
null into int: ok ['E005']
optional math: ok ['E005']
optional into int: ok ['E005']
optional with or: ok no errors
optional field: ok ['E005']
result math: ok ['E006']
result field: ok ['E006']
result into int: ok ['E006']
result unused: ok ['E006']
result with or: ok no errors
or default type: ok ['E005']
or exit: ok no errors
as gives a result: ok ['E006']
as with or: ok no errors
record ok: ok no errors
record wrong field: ok ['E005']
record missing field: ok ['E005']
record unknown field read: ok ['E005']
record spread: ok no errors
field of int: ok ['E005']
value args same: ok no errors
value args differ: ok ['E005']
enum choice: ok no errors
enum payload: ok ['E005']
enum unknown choice: ok ['E005']
enum into other: ok ['E005']
list ok: ok no errors
list mixed: ok ['E005']
list int float: ok ['E010']
list into wrong: ok ['E005']
index by text: ok ['E005']
slice by float: ok ['E005']
index gives elem: ok no errors
slice gives list: ok no errors
text index: ok no errors
call arity: ok ['E005']
call not a function: ok ['E005']
generic binds: ok no errors
generic wrong: ok ['E005']
map lambda: ok no errors
map lambda wrong: ok ['E005']
filter needs bool: ok ['E005']
take needs int: ok ['E005']
first gives optional: ok ['E005']
sum of ints: ok no errors
div needs ints: ok ['E005']
sqrt needs float: ok ['E010']
range needs ints: ok ['E005']
assert needs bool: ok ['E005']
env gives optional: ok ['E005']
read gives a result: ok ['E006']
as passes an error on: ok no errors
as result unchecked: ok ['E006']
write unchecked: ok ['E006']
loop as value: ok no errors
loop as value wrong: ok ['E005']
loop walks a result: ok ['E006']
loop walks an optional: ok ['E005']
any outside a test: ok ['E005']
mock needs a body: ok ['E005']
mock status is int: ok ['E005']
run options are typed: ok ['E005']
run gives typed fields: ok ['E005']
run fields ok: ok no errors
unknown testing member: ok ['E002']
destructure gives field types: ok ['E005']
destructure unknown field: ok ['E005']
list destructure: ok no errors
list destructure wrong: ok ['E005']
generic list result: ok ['E005']
generic optional: ok ['E005']
lambda returns a type: ok ['E005']
lambda input typed: ok ['E005']
compound assign: ok ['E010']
assign wrong type: ok ['E005']
field assign wrong: ok ['E005']
mem.limit gives a result: ok ['E006']
mem.limit with or: ok no errors
mem.limit bytes are int: ok ['E005']
mem.limit result type: ok ['E005']
memory error payload: ok no errors
memory error unknown choice: ok ['E005']
memory error message: ok no errors
only ValidationError has a path: ok ['E005']
array literal fits its shape: ok no errors
array literal of a wrong shape: ok ['E005']
array of a wrong element type: ok ['E005']
array math with a number: ok no errors
array math with a wrong number type: ok ['E010']
array shapes conflict: ok ['E005']
a row broadcasts: ok no errors
size 1 broadcasts: ok no errors
broadcast result shape: ok ['E005']
unknown size is checked later: ok no errors
array units: ok ['E012']
one element: ok no errors
a row by slice: ok no errors
a column by slice: ok no errors
a column of a wrong size: ok ['E005']
too many positions: ok ['E005']
position outside an axis: ok ['E005']
matmul result shape: ok no errors
matmul shapes do not fit: ok ['E005']
matmul needs matrices: ok ['E005']
let mut list can grow: ok no errors
let list keeps its size: ok ['E005']
record rest has the other fields: ok no errors
record rest has no taken field: ok ['E005']
typed board: ok no errors
board needs its value type: ok ['E047']
board value type is checked: ok ['E005']
board get is optional: ok ['E005']
board get with a default: ok no errors
board needs a handle: ok ['E005']
boards of other types differ: ok ['E005']
ring of records: ok no errors
ring needs its value type: ok ['E047']
ring of text cannot be: ok ['E048']
ring of unsized lists cannot be: ok ['E048']
ring of sized arrays: ok no errors
ring push type: ok ['E005']
ring pop is optional: ok ['E005']
ring items: ok no errors
ring is not a board: ok ['E005']
env gives an optional: ok ['E005']
env name is checked: ok ['E005']
map result type: ok ['E005']
len of an optional list: ok no errors
sum of an optional list: ok ['E005']
sum of several values: ok no errors
sum of several values has their type: ok ['E005']
an int power stays int: ok no errors
a float power: ok no errors
generic std call without a declared type: ok ['E005']
```

#### Narrowing, returns, generics, and overloads

A check with `is` changes what a name can be in the code after it. Returns and generic bodies are checked too.

```python
def narrowing_and_functions(doc):
    run_rows(doc, NARROW, lambda body: body + "\n")
```

Output:

```console
text | null is optional: ok ['E005']
rest inputs take the element type: ok ['E005']
rest inputs of the right type: ok no errors
generic type args per use: ok ['E005']
generic type args match: ok no errors
union after is: ok no errors
union rest is not int: ok ['E005']
union inside is: ok no errors
else-if chain leaves: ok no errors
generator may not return a value: ok no errors
void function returns nothing: ok ['E005']
null check then use: ok no errors
no null check: ok ['E005']
null check without leaving: ok ['E005']
else branch is not null: ok no errors
error check then use: ok no errors
every choice handled: ok no errors
one choice handled: ok ['E006']
variant binds payload: ok no errors
variant payload type: ok ['E005']
return in a result function: ok no errors
return of a wrong type: ok ['E005']
or return passes the error: ok no errors
generator yields its type: ok no errors
generator yields a wrong type: ok ['E005']
generic body per use: ok ['E005']
overload picks a version: ok no errors
overload with no version: ok ['E005']
value-parameter generic: ok ['E005']
```

#### Messages name both types

A type error says what was expected and what came. Units are written the way you write them.

```python
def type_messages_name_both_types(doc):
    msgs = type_messages("fn t() {\n    let v: float<m/s> = 2.0<m>\n    let w: float<m/s^2> = 1.0<s>\n}\nprint(1)\n")
    for m in msgs:
        doc.show("message", m)
    assert msgs == ["expected float<m/s>, got float<m>", "expected float<m/s^2>, got float<s>"], msgs
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def type_messages(src, level=2):
    """The first line of each static error message."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.message for e in errors]
```

Output:

```console
message: expected float<m/s>, got float<m>
message: expected float<m/s^2>, got float<s>
```

#### Values that pile up in a loop

Warning W003: a loop gives a `let mut` from outside it a new list or record each round.
The region keeps every old value until its block ends. A ring keeps memory flat.

```python
def values_that_pile_up_in_a_loop(doc):
    failures = []
    for name, body, want in GROWS:
        got = warning_codes(HEAD + "fn t() {\n" + "\n".join("    " + line for line in body.split("\n")) + "\n}\nprint(1)\n")
        ok = got == want
        doc.show(name, f"{'ok' if ok else 'WRONG'} {got or 'no warnings'}")
        if not ok:
            failures.append(f"{name}: want {want}, got {got}")
    assert not failures, "; ".join(failures)
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def warning_codes(src, level=2):
    """Static warning codes for one program, sorted."""
    from prplvm.cli import compile_all

    _, _, _, warnings = compile_all(source_file(src), level)
    return sorted({w.code for w in warnings})
```

Output:

```console
a record replaced in a loop: ok ['W003']
a list grown in a loop: ok ['W003']
a number in a loop: ok no warnings
made inside the loop: ok no warnings
outside any loop: ok no warnings
a ring instead: ok no warnings
```

## Integration tests

### Checker

#### A let value cannot change

The checker stops a change to a value without `mut`. The code is E003.

```python
def let_cannot_change(doc):
    codes = doc.show("codes", diagnostics("let n = 1\nn = 2\n"))
    assert codes == ["E003"]
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]
```

Output:

```console
codes: ['E003']
```

#### Parallel rounds cannot share a value

A `cap` loop that changes an outside value gives E004. Rounds would race.

```python
def cap_loop_cannot_write_outside(doc):
    codes = doc.show("codes", diagnostics("let mut total = 0\nfor i in 0..4 cap 2 {\n    total += i\n}\n"))
    assert codes == ["E004"]
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]
```

Output:

```console
codes: ['E004']
```

#### Outside text cannot reach a database

Text from outside the program is tainted. A query built from it gives E016.

```python
def tainted_text_cannot_reach_a_sink(doc):
    src = (
        'use "std/db"\n'
        'let wanted = env("USER_ID") or "1"\n'
        'let rows = db.query("SELECT * FROM users WHERE id = {wanted}") or exit "no"\n'
        "print(len(rows))\n"
    )
    codes = doc.show("codes", diagnostics(src))
    assert codes == ["E016"], codes
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]
```

Output:

```console
codes: ['E016']
```

#### assert does not end a function

A function that ends with `assert` can still reach its end without a value. So it gives E007.

```python
def assert_does_not_end_a_function(doc):
    codes = doc.show("codes", diagnostics("fn f(n: int): int {\n    assert(n > 0)\n}\nprint(f(1))\n"))
    assert codes == ["E007"], codes
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def diagnostics(src, level=2):
    """Compile PRPL text with the checker. Returns the error codes."""
    from prplvm.cli import compile_all

    _, _, errors, _ = compile_all(source_file(src), level)
    return [e.code for e in errors]
```

Output:

```console
codes: ['E007']
```

### Runtime

#### Both memory backends agree

The tree and slab backends must print the same text. Only time and memory may differ.

```python
def backends_give_the_same_output(doc):
    src = "let xs = for i in 0..50 {\n    yield [i, i * i]\n}\nprint(len(xs))\nprint(xs[49])\n"
    tree = doc.show("tree", execute(src, memory="tree"))
    slab = doc.show("slab", execute(src, memory="slab"))
    assert tree == slab == "50\n[49, 2401]\n"
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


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
```

Output:

```console
tree: 50
[49, 2401]

slab: 50
[49, 2401]
```

#### Parallel loops give the same list every time

The scheduler seed changes the order of work. It never changes the result.

```python
def cap_gives_the_same_list_for_any_seed(doc):
    src = "let xs = for i in 0..8 cap 4 {\n    sleep(10 * (8 - i))\n    yield i * 3\n}\nprint(xs)\n"
    outs = {execute(src, seed=s) for s in range(5)}
    doc.show("different outputs over 5 seeds", len(outs))
    doc.show("output", outs.pop())
    assert len(outs) == 0
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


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
```

Output:

```console
different outputs over 5 seeds: 1
output: [0, 3, 6, 9, 12, 15, 18, 21]
```

#### Overflow stops the program

A whole number that grows past its limit is a fault, F002. It never wraps silently.

```python
def overflow_is_a_fault(doc):
    code = doc.show("result", execute("let n: i8 = 120\nlet m = n + 10\nprint(m)\n", level=3))
    assert code == "F002"
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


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
```

Output:

```console
result: F002
```

#### Cleanup runs in reverse order

`defer` lines run when the block ends. The last one runs first.

```python
def defer_runs_last_first(doc):
    src = 'fn work() {\n    defer print("first defer")\n    defer print("second defer")\n    print("body")\n}\nwork()\n'
    out = doc.show("output", execute(src).splitlines())
    assert out == ["body", "second defer", "first defer"]
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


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
```

Output:

```console
output: ['body', 'second defer', 'first defer']
```

### Packages

#### Files in one folder are one package

A function in one file can call a function in another file of the same folder.

```python
def files_in_a_folder_share_names(doc):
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
```

```python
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


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
exit: 0
output: Hi Ana
```

#### Names are private by default

Another package can use only names marked `export`. Other names give E002.

```python
def names_are_private_by_default(doc):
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
```

```python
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


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
exit: 3
first line: E002: tools.hidden is not defined (line 2)
```

### Language server

#### The editor shows checker errors

The language server runs the real checker on the unsaved text. So the editor and `prpl check` agree.

```python
def lsp_reports_checker_errors(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "let n = 1\nn = 2\nprint(doub(n))\n")
    diags = [(d["code"], d["range"]["start"]["line"] + 1) for d in lsp.diagnostics(uri)]
    lsp.close()
    doc.show("errors (code, line)", diags)
    assert diags == [("E003", 2), ("E002", 3)]
```

```python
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

Output:

```console
errors (code, line): [('E003', 2), ('E002', 3)]
```

#### Completion knows the package

Completion offers keywords, built-ins, snippets, and the names of every file in the package.

```python
def lsp_completes_names(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", 'use "std/http"\nprint(do)\nlet s = Shape.\nhttp.\n')
    labels = {
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 1, "character": 8}})
    }
    variants = [
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 2, "character": 14}})
    ]
    members = [
        i["label"] for i in lsp.request("textDocument/completion", {"textDocument": {"uri": uri}, "position": {"line": 3, "character": 5}})
    ]
    lsp.close()
    doc.show("has double, for, print, doc test", sorted({"double", "for", "print", "doc test"} & labels))
    doc.show("after Shape.", variants)
    doc.show("after http.", members)
    assert {"double", "for", "print", "doc test"} <= labels and variants == ["Circle", "Square"] and members == ["get"]
```

```python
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

Output:

```console
has double, for, print, doc test: ['doc test', 'double', 'for', 'print']
after Shape.: ['Circle', 'Square']
after http.: ['get']
```

#### Hover and go to definition

Hover shows the signature and the `///` text of a function. Go to definition opens the file and line.

```python
def lsp_hover_and_definition(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "print(double(2))\n")
    pos = {"textDocument": {"uri": uri}, "position": {"line": 0, "character": 8}}
    hover = lsp.request("textDocument/hover", pos)["contents"]["value"]
    where = lsp.request("textDocument/definition", pos)
    lsp.close()
    doc.show("hover", hover.replace("\n", " | "))
    doc.show("definition", f"{where['uri'].rsplit('/', 1)[1]} line {where['range']['start']['line'] + 1}")
    assert "export fn double(n: int): int" in hover and "Doubles a number." in hover and where["uri"].endswith("util.prpl")
```

```python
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

Output:

```console
hover: ```prpl | export fn double(n: int): int | ``` |  | Doubles a number. |  | util.prpl, line 2
definition: util.prpl line 2
```

#### Quick fixes come from the checker

When `prpl check` has a patch, the editor offers it as a quick fix.

```python
def lsp_offers_the_checker_patch(doc):
    root, lsp = lsp_session(PKG)
    uri = lsp.open(root + "/main.prpl", "let n = 1\nn = 2\n")
    diags = lsp.diagnostics(uri)
    actions = lsp.request(
        "textDocument/codeAction", {"textDocument": {"uri": uri}, "range": diags[0]["range"], "context": {"diagnostics": diags}}
    )
    lsp.close()
    edit = actions[0]["edit"]["changes"][uri][0]
    doc.show("title", actions[0]["title"])
    doc.show("new line 1", edit["newText"])
    assert edit["newText"] == "let mut n = 1"
```

```python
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

Output:

```console
title: Fix: On line 1, write let mut n.
new line 1: let mut n = 1
```

#### Hover shows the inferred type

The static checker gives every name a type. Hover shows the type, even when the code does not write it.

```python
def lsp_hover_shows_inferred_types(doc):
    root, lsp = lsp_session(PKG)
    src = "fn demo(): int {\n    let xs = [1, 2, 3] |> map(n => n * 2) |> collect()\n    let first = xs[0]\n    return first\n}\n"
    uri = lsp.open(root + "/main.prpl", src)
    xs = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 2, "character": 17}})
    first = lsp.request("textDocument/hover", {"textDocument": {"uri": uri}, "position": {"line": 3, "character": 12}})
    lsp.close()
    doc.show("xs", xs["contents"]["value"].splitlines()[1])
    doc.show("first", first["contents"]["value"].splitlines()[1])
    assert "xs: int[]" in xs["contents"]["value"] and "first: int" in first["contents"]["value"]
```

```python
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


def lsp_session(files, level=2):
    """A project folder and a language server that has it open."""
    root = project(files)
    return root, LspClient(root, level)
```

Output:

```console
xs: xs: int[]
first: first: int
```

## End-to-end tests

### Exit codes say what happened

0 is success. 1 is `exit`. 2 is a fault. 3 is a compile error.

```python
def exit_codes_say_what_happened(doc):
    cases = {"ok": 'print("hi")\n', "exit": 'exit "stop here"\n', "fault": 'assert(false, "no")\n', "compile": "let n = 1\nn = 2\n"}
    got = {}
    for name, src in cases.items():
        got[name] = prpl("run", source_file(src), "--level", "2")[0]
    doc.show("codes", got)
    assert got == {"ok": 0, "exit": 1, "fault": 2, "compile": 3}
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
codes: {'ok': 0, 'exit': 1, 'fault': 2, 'compile': 3}
```

### Diagnostics are data

`prpl check --json` gives each problem with a code, file, line, message, why, and fix.

```python
def check_json_has_every_field(doc):
    code, out, _ = prpl("check", source_file("let n = 1\nn = 2\n"), "--json")
    d = json.loads(out)[0]
    doc.show("keys", sorted(d))
    doc.show("code", d["code"])
    assert {"code", "file", "line", "message", "why", "fix"} <= set(d) and code == 3
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
keys: ['code', 'file', 'fix', 'line', 'message', 'why']
code: E003
```

### One canonical form

`prpl fmt --check` fails on code that is not in the one canonical form.

```python
def fmt_finds_non_canonical_code(doc):
    good = prpl("fmt", source_file("let x = 1\n"), "--check")[0]
    bad = prpl("fmt", source_file("let x=1\n"), "--check")[0]
    doc.show("canonical", good)
    doc.show("not canonical", bad)
    assert good == 0 and bad != 0
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
canonical: 0
not canonical: 1
```

### A proof finds the bad case

`prpl prove` says "proved" or gives the exact values that break the claim.

```python
def prove_finds_a_counterexample(doc):
    src = (
        "fn twice(n: int): int {\n    return n * 2\n}\n"
        'prove "twice is bigger" {\n    let n: int(0, 100) = any()\n    assert(twice(n) > n)\n}\n'
    )
    code, out, _ = prpl("prove", source_file(src), "--level", "2")
    doc.show("exit", code)
    doc.show("report", out.strip().splitlines()[0])
    assert code != 0 and "n = 0" in out
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
exit: 1
report: FAILED twice is bigger (line 4)
```

### The book comes from passing tests

`prpl doc --check` on the PRPL book shows that every page matches a passing test.

```python
def doc_writes_pages_only_from_passing_tests(doc):
    import os

    book = os.path.join(os.path.dirname(__file__), "..", "..", "book")
    code, out, _ = prpl("doc", book, "--check")
    doc.show("exit", code)
    doc.show("result", out.strip())
    assert code == 0
```

```python
def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
exit: 0
result: The docs match the tests.
```

### The AST counts lines exactly

`prpl ast --json` gives each function its line count, from `fn` to the closing brace.

```python
def ast_json_counts_lines(doc):
    src = "fn f(n: int): int {\n    let m = n + 1\n    return m\n}\nprint(f(1))\n"
    meta = json.loads(prpl("ast", source_file(src), "--json")[1])[0]["meta"]
    doc.show("lines", meta["lines"])
    doc.show("complexity", meta["complexity"])
    assert meta["lines"] == 4 and meta["complexity"] == 1
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
lines: 4
complexity: 1
```

### Each cap round is one task

`prpl profile` counts the main task and one task per round of a `cap` loop.

```python
def profile_counts_one_task_per_round(doc):
    src = "let xs = for i in 0..10 cap 2 {\n    yield i\n}\nprint(len(xs))\n"
    out = prpl("profile", source_file(src), "--level", "2")[1]
    line = next(x.strip() for x in out.splitlines() if "tasks:" in x)
    doc.show("profile", line)
    assert line == "tasks: 11, cap loops: 1"
```

```python
def source_file(src, folder=None, name="main.prpl"):
    """Write PRPL text to a new file and return its path."""
    folder = folder or tempfile.mkdtemp(prefix="prpl-case-")
    path = os.path.join(folder, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(src)
    return path


def prpl(*args, cwd=None):
    """Run the prpl command as a user would. Returns (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, VM, *args], capture_output=True, text=True, check=False, cwd=cwd, timeout=120)
    return p.returncode, p.stdout, p.stderr
```

Output:

```console
profile: tasks: 11, cap loops: 1
```
