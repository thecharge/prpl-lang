# PRPL v1.0 Syntax Reference

PRPL uses one syntax across three progressive levels. End each statement with a newline.
Every example below runs in the compiler test suite.

## 1-Screen Syntax & Types Cheat Sheet

```prpl
use "std/decimal"
use "std/iso"
use "std/time"

type Port = int(1, 65535)

fn price_with_tax(net: text, rate: text): text {
    let tax = decimal.mul(net, rate) or "0"
    let sum = decimal.add(net, tax) or "0"
    return decimal.round(sum, 2) or "0.00"
}

test "1-screen cheat sheet compiles and passes" {
    let port: Port = 8080
    let pi = 3.14159
    let total = price_with_tax("19.99", "0.20")
    let mail = iso.email("ADA@EXAMPLE.COM") or "invalid"
    let ts = time.parse_rfc3339("2026-12-20T09:00:00Z") or 0
    assert(port == 8080 && total == "23.99" && mail == "ADA@example.com" && ts > 0, "cheat sheet ok")
    print("port={port} pi={pi:.2} hex={port:04x} total={total}")
}
```

| Construct | Syntax | Example |
| :--- | :--- | :--- |
| Binding | `let x = v` / `let mut x = v` | `let mut count = 0` |
| Function | `fn name(a: T): R { ... }` | `fn add(a: int, b: int): int { return a + b }` |
| Format string | `"{val:spec}"` | `"{pi:.2}"`, `"{n:04x}"`, `"{n:08b}"`, `"{s:>8}"` |
| Validation | `expr as Type or fallback` | `raw as Order or return err` |
| Pipeline | `a \|> f(b) \|> collect()` | `items \|> filter(x => x > 0) \|> collect()` |
| Parallel loop | `for x in xs cap N { yield ... }` | `for x in jobs cap 4 { yield work(x) }` |
| HTTP route | `@get("/path")` / `@post("/path")` | `@get("/health") fn health(): text { return "ok" }` |
| Proof | `prove "name" { ... }` | `prove "nonneg" { assert(abs(x) >= 0) }` |

## Primitive, Temporal & ISO Types

PRPL includes fixed-width integers (`i8`..`i256`, `u8`..`u256`, `usize`), floats (`f16`, `bf16`, `f32`, `f64`, `f128`), and `bool`.
Use `std/decimal` for exact base-10 money math with zero float drift.
Use `std/time` for RFC 3339 timestamps, dates, and monotonic durations.
Use `std/iso` for validated emails, E.164 phones, IBANs, UUIDs, URLs, IP addresses, and SemVer.
Use `std/bytes` for UTF-8 byte slices, hex codecs, Unicode code points, and CRC-32.
See the full conversion guide in [Types, Units, Decimal & ISO Conversions](guides/types-and-conversions.html).

## Progressive Levels

| Level | Focus | Features |
| :--- | :--- | :--- |
| 1 | Scripts and apps | Bindings, functions, types, enums, errors, strings, slices, and destructuring |
| 2 | Systems and concurrency | `cap`, `defer`, `yield`, pipelines, memory budgets, physical units, and proofs |
| 3 | Distributed systems and hardware | Stages, checkpoints, GPU kernels, packed layouts, alignment, unsafe operations, and foreign functions |

## Bindings and Types

Use `let` to bind a value. Add `mut` when you need to change it.
An integer range includes both endpoints. A type alias keeps those limits.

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

## Strings and Text

Double quotes support interpolation and escapes. Triple quotes also span lines.
Backticks preserve characters exactly. Iterate over text or use its character, line, and chunk methods.

```prpl
test "Raw Backticks, Multiline Text, and Streamable Text" {
    let lang = "PRPL"
    let raw_path = `C:\users\ada\{literal}`
    let banner = """Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes work cleanly.
Raw path: {raw_path}"""

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = "abcdef".chunks(2)
    assert(raw_path.contains(`{literal}`), "backticks stay 100% raw")
    assert(upper_chars == 4 && chunks == ["ab", "cd", "ef"], "iterable and chunkable text")
    assert(banner.lines.len == 3, "multiline triple-quoted text")
    print("raw={raw_path} chunks={chunks}")
}
```

Output:

```text
raw=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Raw Backticks, Multiline Text, and Streamable Text` (`063e007964f5`).

## Ranges, Slices, and Destructuring

Use `..` to exclude the upper endpoint. Use `..=` to include it.
Match record fields by name and list elements by position. Use `...rest` to collect the remaining elements.

```prpl
test "Core Types, Unified Slices, and Nested Destructuring" {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, "positive and negative indexing")
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], "half-open and inclusive slices")
    assert(arr[-2..] == [40, 50], "open-ended negative slice")
    assert(arr[-1..=2] == [50, 40, 30], "descending negative inclusive slice")
    assert(arr[::-1] == [50, 40, 30, 20, 10], "full reverse step slice")
    assert(arr[0..5:2] == [10, 30, 50], "positive step slice")
    assert("prpl"[::-1] == "lprp", "reverse text slice")

    let payload = {
        tag: "ok",
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(tag == "ok" && id == 99 && tail == [2, 3, 4, 5], "nested record and list destructuring")
    assert(head == 10 && mid == [20, 30, 40] && last == 50, "middle rest destructuring")
    print("id={id} tail={tail} mid={mid}")
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] mid=[20, 30, 40]
```

Verified test: `Core Types, Unified Slices, and Nested Destructuring` (`3ae8b6cb0a24`).

## Schemas, Enums, and Errors

Declare field types and defaults with `type`. Validate external data with `as` and handle failure with `or`.
The CSV example reads `data/people.csv` from the documentation fixtures.

```prpl
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = "unknown"
}

@e2e

test "One-Pass CSV Schema Validation" {
    let people = read("data/people.csv") as Person[] or exit "missing data/people.csv"
    let mut adults = 0
    for p in people {
        let { name, age, city } = p
        if age >= 18 {
            adults += 1
            print("{name} ({city}) is {age}")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("adults = {adults} / {people.len}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `One-Pass CSV Schema Validation` (`11761ed80ea1`).

An enum lists its variants. Use `is` to access the value carried by a variant.

```prpl
fn safe_delta(a: int, b: int): int {
    if b <= 0 {
        return 0
    }
    return a - b
}

enum ParseOutcome {
    Ready(int)
    Missing(text)
}

test "Explicit Error Handling, Enums, and Pattern Checks" {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let outcome = ParseOutcome.Ready(ok_val)
    let mut extracted = 0
    if outcome is ParseOutcome.Ready(v) {
        extracted = v
    }
    assert(extracted == 42 && fallback == 0, "enum matching and safe fallback")
    print("extracted={extracted} fallback={fallback}")
}
```

Output:

```text
extracted=42 fallback=0
```

Verified test: `Explicit Error Handling, Enums, and Pattern Checks` (`4f041225cf70`).

## Memory and Concurrency

Set a memory budget with `mem.limit`. Use a ring for bounded storage or a board for shared values.

```prpl
use "std/mem"

use "std/queue"

use "std/board"

test "Bounded Memory, Ring Buffer, and MVCC Board" {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 {
            total += i
        }
        return total
    } or exit "memory budget exceeded"

    let mut r: Ring<int> = queue.ring(3)
    queue.push(r, 10)
    queue.push(r, 20)
    queue.push(r, 30)
    queue.push(r, 40)
    let items = queue.items(r)

    let mut b: Board<int> = board.open()
    board.put(b, "hits", 7)
    let hits = board.get(b, "hits") or 0

    assert(bounded == 55 && items == [20, 30, 40] && hits == 7, "mem.limit, Ring, and Board")
    print("bounded={bounded} ring={items} board={hits}")
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] board=7
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`209649f665d4`).

Set the maximum number of concurrent iterations with `cap`.

```prpl
fn square(n: int): int {
    return n * n
}

test "Bounded Parallel Loops with cap" {
    let inputs = [2, 3, 4, 5]
    let squares = for x in inputs cap 2 {
        yield square(x)
    }
    assert(squares == [4, 9, 16, 25], "deterministic parallel cap loop")
    print("squares={squares}")
}
```

Output:

```text
squares=[4, 9, 16, 25]
```

Verified test: `Bounded Parallel Loops with cap` (`eff2d8ac3238`).

## Physical Units

Attach SI units to numeric values. The checker prevents adding incompatible dimensions such as meters and seconds.

```prpl
test "Physical Unit Algebra" {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    assert(speed == 10.0<m/s>, "meters divided by seconds equals m/s")
    print("speed={speed}")
}
```

Output:

```text
speed=10.0 m/s
```

Verified test: `Physical Unit Algebra` (`18cd70b9de8e`).

## HTTP Decorators

Decorate handler functions with `@get` or `@post` to register typed HTTP routes.

```prpl
use "std/http"

@get("/health")
fn health(req: record): record {
    return http.json(200, { ok: true })
}

test "HTTP decorator handler returns 200 JSON" {
    let res = health({})
    assert(res.status == 200, "health endpoint returns 200")
}
```

## Streams and Proofs

Use `yield` to produce values. Use `|>` to pass them through a pipeline.

```prpl
fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

test "Lazy Generators and Pull-Based Pipelines" {
    let top_three = even_numbers(20)
        |> filter(x => x > 4)
        |> map(x => x * 10)
        |> take(3)
        |> collect()
    assert(top_three == [60, 80, 100], "lazy generator pipeline")
    print("top_three={top_three}")
}
```

Output:

```text
top_three=[60, 80, 100]
```

Verified test: `Lazy Generators and Pull-Based Pipelines` (`d5913b9d328a`).

Use `prove` with `requires` and `ensures` to verify properties with the bundled Z3 solver.
Trace a program with `@span` and `prpl run --otel`.

```text
fn clamp_unit(x: int): int {
    if x < 0 { return 0 }
    if x > 100 { return 100 }
    return x
}

prove "clamp_unit stays in 0..100" {
    given x: int
    let y = clamp_unit(x)
    assert(y >= 0 && y <= 100)
}
```

```prpl
fn clamp_unit(x: int): int {
    if x < 0 {
        return 0
    }
    if x > 100 {
        return 100
    }
    return x
}

test "Formal Invariants and Verified Clamping" {
    let lo = clamp_unit(-40)
    let mid = clamp_unit(42)
    let hi = clamp_unit(250)
    assert(lo == 0 && mid == 42 && hi == 100, "clamp_unit invariant holds")
    print("clamped={lo},{mid},{hi}")
}
```

Output:

```text
clamped=0,42,100
```

Verified test: `Formal Invariants and Verified Clamping` (`9b21772312bc`).
