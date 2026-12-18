# Chapter 2: Bindings, Functions, and Checked Math
PRPL uses `let` for immutable bindings by default.
There is no `const` keyword because `let` values never change unless you add `mut`.
Write each statement on its own line.

## Checked Arithmetic
Whole-number math checks overflow on every step and traps `F002` instead of wrapping silently.
Use `div(a, b)` for integer division because `/` always performs floating-point division.
Use `0b` for binary and `0x` for hexadecimal. Uppercase prefixes also work.
An underscore can separate digits. A range includes both endpoints.
Reassigning a bounded integer checks the new value. A compound assignment checks its result.

## Function Declarations
Declare parameter types and return types with a colon, as in `fn add(a: int, b: int): int`.

```prpl
type Port = int(1, 65535, "choose a port")

type TcpPort = Port

fn service_port(): int {
    return 443
}

fn next_port(port: TcpPort): TcpPort {
    return port + 1
}

test "Bindings, Functions, and Checked Math" {
    let mut port: TcpPort = service_port()
    assert(port == 443, "the computed port fits its declared range")
    print("Port: {port}")
    port = next_port(port)
    port += 1
    assert(port == 445, "the next port fits the same range")
    print("Next port: {port}")
    let channels: int(0b0001, 0x10) = 0B10_10
    assert(channels == 10, "binary and hexadecimal bounds accept ten")
    print("Selected channels: {channels}")
    let base = 10
    let mut acc = base
    for step in 1..=4 {
        acc += step
    }
    let half = div(acc, 2)
    assert(acc == 20 && half == 10, "checked integer math and div")
    print("acc={acc} half={half}")
}
```

Output:

```text
Port: 443
Next port: 445
Selected channels: 10
acc=20 half=10
```

Verified test: `Bindings, Functions, and Checked Math` (`cd2c31309062`).
