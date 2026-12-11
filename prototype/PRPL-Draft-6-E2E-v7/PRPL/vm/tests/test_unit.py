"""Unit tests: one part of the VM at a time."""

from kit import case
from factories import tokens, program, first_expr
from prplvm.values import SInt, show, equal, Record


@case("01-unit/01-lexer/01-numbers", "unit")
def numbers_drop_underscores(doc):
    """# Numbers can have underscores
    The lexer drops `_` inside numbers. So `1_000` is one thousand.
    Hex and binary numbers become whole numbers too."""
    toks = doc.show("tokens", tokens("let n = 1_000 + 0xFF + 0b101 + 2.5"))
    nums = [v for k, v in toks if k == "NUM"]
    assert nums == [1000, 255, 5, 2.5], nums


@case("01-unit/01-lexer/02-units", "unit")
def units_stick_to_numbers(doc):
    """# A unit sticks to its number
    `9.81<m/s^2>` is one token. The unit has no space before it.
    A number with a unit is always a decimal."""
    from prplvm.lexer import lex

    tok = [t for t in lex("let g = 9.81<m/s^2>") if t.kind == "NUM"][0]
    doc.show("value", tok.val)
    doc.show("unit", tok.unit)
    assert tok.val == 9.81 and tok.unit == {"m": 1, "s": -2}


@case("01-unit/01-lexer/03-keywords", "unit")
def keywords_are_reserved(doc):
    """# Keywords are reserved
    A keyword cannot be a name. The lexer marks it as a keyword, not a name."""
    toks = doc.show("tokens", tokens("let mut cap = 5"))
    assert ("KW", "mut") in toks and ("KW", "cap") in toks


@case("01-unit/01-lexer/04-continuation", "unit")
def lines_join_after_operators(doc):
    """# A line can continue
    A line that ends with `+` goes on to the next line.
    A next line that starts with `|>` also continues the line."""
    toks = tokens("let x = 1 +\n    2\nlet y = xs\n    |> sum()")
    doc.show("tokens", toks)
    assert toks.count(("KW", "let")) == 2


@case("01-unit/02-parser/01-precedence", "unit")
def math_binds_tighter_than_compare(doc):
    """# Math comes before comparison
    `a + b * 2 > c` groups as `(a + (b * 2)) > c`."""
    e = first_expr("a + b * 2 > c")
    doc.show("top", e.op)
    doc.show("left", e.left.op)
    doc.show("left.right", e.left.right.op)
    assert (e.op, e.left.op, e.left.right.op) == (">", "+", "*")


@case("01-unit/02-parser/02-for-forms", "unit")
def three_forms_of_for(doc):
    """# Three forms of for
    `for x in xs` walks a list. `for test` repeats while true. Plain `for` repeats forever."""
    prog = program("for x in xs {\n    skip\n}\nfor n < 3 {\n    stop\n}\nfor {\n    stop\n}\n")
    kinds = []
    for item in prog.items:
        kinds.append(item.form)
    doc.show("forms", kinds)
    assert len(set(kinds)) == 3, kinds


@case("01-unit/02-parser/03-chained-compare", "unit")
def comparisons_do_not_chain(doc):
    """# Comparisons do not chain
    `a < b < c` is an error with a fix. Write `a < b && b < c` instead."""
    from prplvm.errors import CompileError

    try:
        program("let ok = a < b < c")
        raise AssertionError("it parsed")
    except CompileError as e:
        doc.show("code", e.code)
        doc.show("fix", e.fix)
        assert e.code == "E001"


@case("01-unit/03-values/01-show", "unit")
def values_print_as_source(doc):
    """# Values print the way you write them
    Text inside a record has quotes. Decimals always show a point."""
    text = doc.show("record", show(Record(name="Ada", age=36)))
    num = doc.show("float", show(6.0))
    assert text == '{ name: "Ada", age: 36 }' and num == "6.0"


@case("01-unit/03-values/02-equal", "unit")
def equal_compares_structure(doc):
    """# Equal means the same structure
    Two records are equal when every field is equal. Lists must also have the same order."""
    same = doc.show("same records", equal(Record(a=1, b=[1, 2]), Record(a=1, b=[1, 2])))
    order = doc.show("lists in another order", equal([1, 2], [2, 1]))
    assert same is True and order is False


@case("01-unit/03-values/03-sized", "unit")
def sized_ints_keep_their_type(doc):
    """# Sized numbers keep their type
    A `u8` value remembers that it is a `u8`. A copy keeps the same type."""
    import copy

    v = SInt(200, "u8")
    doc.show("type", v.ty)
    doc.show("copy type", copy.deepcopy(v).ty)
    assert copy.deepcopy(v).ty == "u8"


@case("01-unit/02-parser/04-cap-needs-a-number", "unit")
def cap_takes_a_number_or_auto(doc):
    """# cap takes a number or auto
    `cap 4` and `cap auto` are valid. A name after `cap` is an error.
    The mutation tests found that no test checked this."""
    from prplvm.errors import CompileError

    program("for x in xs cap 4 {\n    skip\n}\nfor x in xs cap auto {\n    skip\n}\n")
    try:
        program("for x in xs cap n {\n    skip\n}\n")
        raise AssertionError("cap n parsed")
    except CompileError as e:
        doc.show("cap n", e.code)
        assert e.code == "E001"


@case("01-unit/02-parser/05-is-before-and", "unit")
def is_binds_tighter_than_and(doc):
    """# is comes before &&
    `a is Shape.Circle(r) && r > 1` groups as `(a is ...) && (r > 1)`.
    The mutation tests found that no test checked this."""
    e = first_expr("a is Shape.Circle(r) && r > 1")
    doc.show("top", e.op)
    doc.show("left", e.left.kind)
    assert e.op == "&&" and e.left.kind == "Is"


@case("01-unit/02-parser/06-keyword-fields", "unit")
def a_field_name_can_be_a_keyword(doc):
    """# A field name can be a keyword
    After a dot, a keyword is a field name. So `job.type` and `trip.in` work."""
    e = first_expr("job.type")
    doc.show("kind", e.kind)
    doc.show("field", e.name)
    assert e.kind == "Field" and e.name == "type"


@case("01-unit/03-values/04-quantities", "unit")
def quantities_compare_value_and_unit(doc):
    """# Quantities compare value and unit
    Two quantities are equal only when the number and the unit are both the same."""
    from prplvm.values import Quantity

    same = doc.show("1 m and 1 m", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"m": 1})]))
    other = doc.show("1 m and 1 s", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"s": 1})]))
    assert same is True and other is False
