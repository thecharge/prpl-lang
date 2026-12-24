# What the compiler checks
The lexer separates names, numbers and operators. The parser groups them into expressions.
The concrete syntax tree keeps spaces and comments for the formatter.
The type checker uses the abstract syntax tree to check operations before execution.

In this example the multiplication runs before addition. Parentheses change the grouping.
Try replacing the final number with `true`. The checker rejects that operand.

```prpl
test `Check how expressions group` {
    let a = 2 + 3 * 4
    let b = (2 + 3) * 4
    assert(a == 14 && b == 20)
    print(`default={a} grouped={b}`)
}
```

Output:

```text
default=14 grouped=20
```

Verified test: `Check how expressions group` (`be90363e6048`).
