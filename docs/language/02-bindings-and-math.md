# Chapter 2: Variables, Functions, Operators, and Checked Math
Use `let` for immutable bindings.
Add `mut` (`let mut port = 443`) only when a value must change.
End each statement with a newline.
> **Why PRPL does this:** Immutable defaults and checked integer math stop silent overflow and accidental state mutation.
## Operators and Numeric Rules
1. PRPL never coerces `int` and `float` silently. Convert explicitly when mixing them.
2. Use `div(a, b)` for integer division because `/` returns a `float` or `decimal`.
3. Power (`^`) is right-associative: `2 ^ 3 ^ 2` equals `512`.
4. Use `cond ? a : b` for lazy single-line branches.
## Common Errors
Reassigning a `let` binding fails with `E003`. Add `mut` to allow updates.
Mixing incompatible types fails with `E005`.
## Step-by-Step: Port and Bandwidth Calculator
1. Bind a ranged `TcpPort` and increment it safely within `1..65535`.
2. Compute channel capacity using binary literals, power, and `div`.
3. Check every boundary with `assert(...)`.
See the [Language Reference](../PRPL-Syntax.html) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gYmFuZHdpZHRoKGNoOiBpbnQsIGticHM6IGludCk6IGludCB7IHJldHVybiBjaCAqIGticHMgfQpsZXQgdG90YWwgPSBiYW5kd2lkdGgoOCwgMTI4KQphc3NlcnQodG90YWwgPT0gMTAyNCkKcHJpbnQoYHRvdGFsPXt0b3RhbH1gKQo&level=1).
## Exercise
Compute total bandwidth for 8 channels at 128 kbps and assert `1024`.
<details><summary>Show solution</summary> `let total = bandwidth_kbps(8, 128); assert(total == 1024)`</details>

```prpl
type Port = int(1, 65535, `choose a port`)

type TcpPort = Port

fn service_port(): int { return 443 }

fn next_port(port: TcpPort): TcpPort { return port + 1 }

fn bandwidth_kbps(ports: int, kbps_per_port: int): int { return ports * kbps_per_port }

test `Bindings, Functions, and Checked Math` {
    let mut port: TcpPort = service_port()
    assert(port == 443, `initial port fits TcpPort range`)
    port = next_port(port)
    port += 1
    assert(port == 445, `updated port stays in range`)
    let channels: int(0b0001, 0x10) = 0B10_10
    let total_kbps = bandwidth_kbps(channels, 64)
    let half_kbps = div(total_kbps, 2)
    let pow_val = 2 ^ 3 ^ 2
    let poly = 3 + 4 ^ 2
    let sign = -5 < 0? -1: 1
    let neg = -half_kbps
    assert(channels == 10 && total_kbps == 640 && half_kbps == 320, `channel bandwidth math`)
    assert(pow_val == 512 && poly == 19, `power precedence and right associativity`)
    assert(sign == -1 && neg == -320, `ternary and unary negation`)
    print(`port={port} kbps={total_kbps} pow={pow_val} poly={poly} sign={sign}`)
}
```

Output:

```text
port=445 kbps=640 pow=512 poly=19 sign=-1
```

Verified test: `Bindings, Functions, and Checked Math` (`1685371aa794`).
