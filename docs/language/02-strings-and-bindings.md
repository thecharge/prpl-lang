# Chapter 2: Variables, Functions, and Template Literals
PRPL uses `let` for immutable bindings by default.
There is no `const` keyword because `let` is already immutable.
Add `mut` only when a binding must change later.

## String and Template Literals
PRPL supports three text forms with `{expr}` interpolation and backslash escapes.
- Double-quoted `"hello {name}"` for single-line text.
- Backtick template `` `line 1\nline 2 with "quotes"` `` for multiline text and unescaped quotes.
- Triple-quoted `"""..."""` for long literal blocks.

Escape `{`, `` ` ``, `"`, and `\` with a leading backslash `\`.

## Checked Arithmetic
Whole-number math checks overflow on every step and traps `F002`.
Use `div(a, b)` for integer division because `/` is for floats only.

```prpl
test "Variables and Backtick Template Literals" {
    let lang = "PRPL"
    let version = 1
    let card = `Language: "{lang}" v{version}
Quotes: 'single' and "double" work without escaping
Literal braces: \{escaped\} and \`tick\``
    assert(card.contains("PRPL"), "template embeds variables")
    assert(card.lines.len == 3, "template keeps three lines")
    print(card)
}
```

Output:

```text
Language: "PRPL" v1
Quotes: 'single' and "double" work without escaping
Literal braces: {escaped} and `tick`
```

Verified test: `Variables and Backtick Template Literals` (`94b193b0958d`).
