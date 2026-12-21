# PRPL Language Reference

PRPL uses one syntax across three progressive levels. End each statement with a newline.
Every code block below compiles and passes in the PRPL test suite.

## 1. Reserved Keywords

PRPL reserves these words. Do not use them as variable or function names.

| Category | Keywords |
| :--- | :--- |
| Declarations | `let`, `mut`, `fn`, `type`, `enum`, `use`, `export` |
| Control Flow | `if`, `else`, `for`, `in`, `while`, `return`, `yield`, `defer`, `skip`, `stop`, `exit` |
| Concurrency | `cap` |
| Validation & Errors | `as`, `is`, `or` |
| Testing & Proofs | `test`, `prove`, `assert` |
| Literals | `true`, `false`, `null` |

## 2. Operators and Precedence (Including Unary)

Operators are listed from highest to lowest precedence.

| Precedence | Category | Operators | Notes |
| :--- | :--- | :--- | :--- |
| 1 | Member & Call | `x.f`, `x[i]`, `f(a)` | Left-to-right |
| 2 | **Unary** | `-x`, `!x` | Arithmetic negation and boolean NOT (`bits.not(x)` for bitwise NOT) |
| 3 | Multiplicative | `*`, `/`, `%` | `/` always returns `float`; use `div(a, b)` for integer division |
| 4 | Additive | `+`, `-` | Checked integer overflow traps `F002` |
| 5 | Range | `..`, `..=` | Half-open (`0..5`) and inclusive (`0..=5`) |
| 6 | Comparison | `==`, `!=`, `<`, `<=`, `>`, `>=` | Returns `bool` |
| 7 | Logical AND | `&&` | Short-circuiting |
| 8 | Logical OR | `\|\|` | Short-circuiting |
| 9 | Pipeline | `\|>` | Passes left value as first argument to right call |
| 10 | Fallback | `or` | Handles errors or `null` safely (`expr or fallback`) |
| 11 | Assignment | `=`, `+=`, `-=`, `*=` | Requires `let mut` binding |

```prpl
use "std/bits"

test "unary operators and precedence work as documented" {
    let x = 7
    let neg = -x
    let flag = !false
    let flipped = bits.not(0)
    let val = 2 + 3 * 4
    assert(neg == -7 && flag && flipped == -1 && val == 14, "unary and precedence ok")
}
```

## 3. Progressive Levels

Set `level = 1`, `2`, or `3` in `pkg.toml` to control which features a package can use.

| Level | Focus | Unlocked Features |
| :--- | :--- | :--- |
| 1 | Scripts and apps | `let`/`let mut`, `fn`, types, enums, `as`/`or` validation, strings, slices, destructuring |
| 2 | Systems and concurrency | `cap`, `defer`, `yield`, pipelines (`\|>`), `mem.limit`, `Ring`, `Board`, physical units, `prove` |
| 3 | Distributed and hardware | `@stage`, checkpoints, `@gpu` kernels, embedded MCU targets, `prpl build --shared` C ABI |

## 4. Variables (`let` / `let mut`) and Functions

`let` creates an immutable variable. Add `mut` when a variable must change.
An integer range type checks bounds on every assignment.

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

## 5. Type System Overview

| Type | Examples | Notes |
| :--- | :--- | :--- |
| Integers | `int`, `i8`..`i256`, `u8`..`u256`, `usize` | Checked arithmetic; optional range bounds `int(1, 65535)` |
| Floats | `float`, `f16`, `bf16`, `f32`, `f64`, `f128` | IEEE-754 floating point; optional SI units `float<m/s>` |
| Exact Decimal | `std/decimal` (`"19.99"`) | Arbitrary-precision base-10 math with zero float drift |
| Text & Bytes | `text`, `bytes`, `char` | UTF-8 strings, raw byte buffers, Unicode scalars |
| Collections | `list<T>` / `T[]`, `record`, `enum`, `Map`, `Set` | Immutable by default; spread with `{ ...rec }` |
| Temporal & ISO | `std/time`, `std/iso` | RFC 3339 timestamps, dates, Email, E.164, IBAN, UUIDv7, URL, IP |

See [Types, Units, Decimal & ISO Conversions](guides/types-and-conversions.html) for full conversion and validation examples.

## 6. Strings and Text

Double quotes support `{expr}` interpolation. Triple quotes span lines. Backticks stay 100% raw.

```prpl
test `Raw Backticks, Multiline Text, and Streamable Text` {
    let lang = `PRPL`
    let raw_path = `C:\\users\\ada\\\{literal}`
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes work cleanly.
Raw path: {raw_path}`

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = `abcdef`.chunks(2)
    assert(raw_path.contains(`\{literal}`), `backticks stay 100% raw`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline triple-quoted text`)
    print(`raw={raw_path} chunks={chunks}`)
}
```

Output:

```text
raw=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Raw Backticks, Multiline Text, and Streamable Text` (`98f9f668cae2`).

## 7. Lists, Slices, and Destructuring

Lists are ordered arrays (`[10, 20, 30]`). Slices use `..` (exclusive) and `..=` (inclusive).

```prpl
test `Core Types, Unified Slices, and Nested Destructuring` {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, `positive and negative indexing`)
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], `half-open and inclusive slices`)
    assert(arr[-2..] == [40, 50], `open-ended negative slice`)
    assert(arr[-1..=2] == [50, 40, 30], `descending negative inclusive slice`)
    assert(arr[::-1] == [50, 40, 30, 20, 10], `full reverse step slice`)
    assert(arr[0..5:2] == [10, 30, 50], `positive step slice`)
    assert(`prpl`[::-1] == `lprp`, `reverse text slice`)

    let payload = {
        tag: `ok`,
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(tag == `ok` && id == 99 && tail == [2, 3, 4, 5], `nested record and list destructuring`)
    assert(head == 10 && mid == [20, 30, 40] && last == 50, `middle rest destructuring`)
    print(`id={id} tail={tail} mid={mid}`)
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] mid=[20, 30, 40]
```

Verified test: `Core Types, Unified Slices, and Nested Destructuring` (`b4c7036fec9d`).

## 8. Schemas, Enums, and Safe Error Recovery

Define a schema with `type`. Validate untrusted data with `as` and recover safely with `or`.

```prpl
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = `unknown`
}

@e2e

test `One-Pass CSV Schema Validation` {
    let people = read(`data/people.csv`) as Person[] or []
    let mut adults = 0
    for p in people {
        let { name, age, city } = p
        if age >= 18 {
            adults += 1
            print(`{name} ({city}) is {age}`)
        }
    }
    // Negative case: invalid input recovers safely with `or` instead of crashing.
    let bad_row = { name: ``, age: 999 }
    let recovered = bad_row as Person or { name: `Guest`, age: 0, city: `unknown` }
    assert(adults == 2 && recovered.name == `Guest`, `valid CSV rows and safe error recovery`)
    print(`adults = {adults} / {people.len}`)
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `One-Pass CSV Schema Validation` (`e9e2c58c9251`).

Model closed states with `enum` and unpack payloads safely with `is`.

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

test `Explicit Error Handling, Enums, and Pattern Checks` {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let outcome = ParseOutcome.Ready(ok_val)
    let mut extracted = 0
    if outcome is ParseOutcome.Ready(v) {
        extracted = v
    }
    assert(extracted == 42 && fallback == 0, `enum matching and safe fallback`)
    print(`extracted={extracted} fallback={fallback}`)
}
```

Output:

```text
extracted=42 fallback=0
```

Verified test: `Explicit Error Handling, Enums, and Pattern Checks` (`f39eb3b90300`).

## 9. Memory Budgets and Concurrency

Bound memory with `mem.limit`. Use `Ring` for fixed windows and `Board` for shared state.

```prpl
use `std/mem`

use `std/queue`

use `std/board`

test `Bounded Memory, Ring Buffer, and MVCC Board` {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 {
            total += i
        }
        return total
    } or exit `memory budget exceeded`

    let mut r: Ring<int> = queue.ring(3)
    queue.push(r, 10)
    queue.push(r, 20)
    queue.push(r, 30)
    queue.push(r, 40)
    let items = queue.items(r)

    let mut b: Board<int> = board.open()
    board.put(b, `hits`, 7)
    let hits = board.get(b, `hits`) or 0

    assert(bounded == 55 && items == [20, 30, 40] && hits == 7, `mem.limit, Ring, and Board`)
    print(`bounded={bounded} ring={items} board={hits}`)
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] board=7
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`b6f3dd1443fa`).

Run parallel loops with `cap N` to bound concurrent workers.

```prpl
fn square(n: int): int {
    return n * n
}

test `Bounded Parallel Loops with cap` {
    let inputs = [2, 3, 4, 5]
    let squares = for x in inputs cap 2 {
        yield square(x)
    }
    assert(squares == [4, 9, 16, 25], `deterministic parallel cap loop`)
    print(`squares={squares}`)
}
```

Output:

```text
squares=[4, 9, 16, 25]
```

Verified test: `Bounded Parallel Loops with cap` (`a46b4f726dbe`).

## 10. Physical Units

Attach SI units to numbers. The compiler rejects mismatched dimensions before code runs.

```prpl
test `Physical Unit Algebra` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    assert(speed == 10.0<m/s>, `meters divided by seconds equals m/s`)
    print(`speed={speed}`)
}
```

Output:

```text
speed=10.0 m/s
```

Verified test: `Physical Unit Algebra` (`fc9d81db1983`).

## 11. Decorators Reference

Decorators start with `@` and attach metadata or behavior to functions and tests.

| Decorator | Purpose | Example |
| :--- | :--- | :--- |
| `@get`, `@post`, `@put`, `@patch`, `@delete` | Register HTTP route handler | `@get("/health")` |
| `@sse`, `@stream` | Register SSE or chunked HTTP stream | `@sse("/events")` |
| `@group("/prefix")` | Prefix a group of HTTP routes | `@group("/api/v1")` |
| `@middleware` | Run auth or logging before routes | `@middleware fn auth(req)` |
| `@validate(Type)` | Validate JSON request body automatically | `@validate(CreateUser)` |
| `@span("name")` | Emit OpenTelemetry trace span | `@span("orders.create")` |
| `@stage` | Mark a resumable distributed stage | `@stage fn process(batch)` |
| `@idempotent`, `@retry(N)` | Safe retry policy for fallible calls | `@idempotent @retry(3)` |
| `@unit`, `@integration`, `@e2e` | Tag test execution tier | `@unit test "..."` |
| `@gpu` | Compile kernel for GPU execution | `@gpu fn saxpy(...)` |

```prpl
use "std/http"

@get("/health")
fn health(req: record): record {
    return http.json(200, { ok: true })
}

test "HTTP decorator handler returns 200 JSON" {
    let resp = health({})
    assert(resp.status == 200, "decorator handler returns 200")
}
```

## 12. Testing vs Property Tests vs SMT Proofs

PRPL builds three verification layers into the language:

- **`test "name" { ... }`**: Unit, integration, or E2E test with concrete inputs and `assert(...)`.
- **`@property` / `prpl test --fuzz`**: Runs randomized inputs to catch edge cases.
- **`prove "name" { ... }`**: Translates math invariants into SMT-LIB2 and proves them for **all** inputs via vendored Z3.

```prpl
fn nonneg_square(x: int): int {
    return x * x
}

test "concrete test checks specific inputs" {
    assert(nonneg_square(-5) == 25 && nonneg_square(0) == 0, "square is nonnegative")
}
```

## 13. Standard Library & Diagnostics

- **All 32 Standard Library Modules:** [Standard Library Reference](guides/stdlib-reference.html)
- **All Compiler & Runtime Error Codes (`E001`–`F009`):** [Diagnostics Catalog](guides/diagnostics.html)
- **FFI & Multi-Language Interop (C / Python):** [FFI & Interop Guide](guides/ffi-and-interop.html)
