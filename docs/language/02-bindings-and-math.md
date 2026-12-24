# Chapter 2: Variables, Functions, Operators, and Checked Math
Use `let` to declare an immutable variable.
Add `mut` (`let mut x = 0`) only when a variable must change.
Write each statement on its own line.

## Step-by-Step: Operators, Power, and Ternary
1. Use unary `-x` for negation and `!flag` for boolean NOT.
2. Use `^` for right-associative powers (`2^3^2 == 512`, `a + b^2`).
3. Use `cond ? a : b` for lazy single-line conditional branches.
4. Use `div(a, b)` for whole-number division because `/` returns a `float` or `decimal`.
See the [Language Reference](../PRPL-Syntax.html) for the full precedence table and all 27 keywords.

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
    port = next_port(port)
    port += 1
    assert(port == 445, `the next port fits the same range`)
    let channels: int(0b0001, 0x10) = 0B10_10
    let pow_val = 2 ^ 3 ^ 2
    let poly = 3 + 4 ^ 2
    let sign = -5 < 0? -1: 1
    let half = div(20, 2)
    let neg = -half
    assert(channels == 10 && pow_val == 512 && poly == 19, `power and binary bounds`)
    assert(sign == -1 && half == 10 && neg == -10, `ternary, div, and unary minus`)
    print(`port={port} pow={pow_val} poly={poly} sign={sign}`)
}
```

Output:

```text
port=445 pow=512 poly=19 sign=-1
```

Verified test: `Bindings, Functions, and Checked Math` (`677686a9ef66`).
