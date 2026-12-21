# Chapter 2: Variables, Functions, Operators, and Checked Math
Use `let` to declare a variable. Variables are immutable by default.
Add `mut` (`let mut x = 0`) when a variable must change later.
Write each statement on its own line.

## Operators (Including Unary)
PRPL supports unary `-x` (negate) and `!x` (boolean NOT).
Binary operators include `+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, and `|>`.
See the [Language Reference](../PRPL-Syntax.html) for the full operator table and all reserved keywords.

## Checked Arithmetic
Integer math checks overflow on every step and traps `F002` instead of wrapping silently.
Use `div(a, b)` for integer division because `/` always returns a `float`.
Bounded types like `int(1, 65535)` verify ranges on every assignment.

## Function Declarations
Write parameter types and return types with a colon: `fn add(a: int, b: int): int`.

```prpl
type Port = int(1, 65535, `choose a port`)

type TcpPort = Port

fn service_port(): int {
    return 443
}

fn next_port(port: TcpPort): TcpPort {
    return port + 1
}

test `Bindings, Functions, and Checked Math` {
    let mut port: TcpPort = service_port()
    assert(port == 443, `the computed port fits its declared range`)
    print(`Port: {port}`)
    port = next_port(port)
    port += 1
    assert(port == 445, `the next port fits the same range`)
    print(`Next port: {port}`)
    let channels: int(0b0001, 0x10) = 0B10_10
    assert(channels == 10, `binary and hexadecimal bounds accept ten`)
    print(`Selected channels: {channels}`)
    let base = 10
    let mut acc = base
    for step in 1..=4 {
        acc += step
    }
    let half = div(acc, 2)
    let neg = -half
    assert(acc == 20 && half == 10 && neg == -10, `checked integer math, div, and unary minus`)
    print(`acc={acc} half={half}`)
}
```

Output:

```text
Port: 443
Next port: 445
Selected channels: 10
acc=20 half=10
```

Verified test: `Bindings, Functions, and Checked Math` (`2911d7a1586f`).
