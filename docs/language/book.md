# PRPL Language Book

# Chapter 1: Install and Hello World
Install PRPL with one command, create a project, and run it.

## Install PRPL
Download the prebuilt Linux or macOS binary (SHA-256 verified):
```bash
curl -fsSL https://github.com/thecharge/prpl-lang/releases/latest/download/install.sh | sh
prpl --version
```

## Create and Run Your First Program
Create a new project folder and run it directly:
```bash
prpl init hello
prpl run hello/main.prpl
prpl test hello/main_test.prpl
```

## Your First Function and Test
Every PRPL file can include runnable `test` blocks right next to your code.
No extra test runner or config file is needed.

```prpl
fn square(n: int): int {
    return n * n
}

test `Hello World and First Function` {
    let mut total = 0
    for i in 1..6 {
        total += square(i)
    }
    assert(total == 55, `sum of squares 1..5 is 55`)
    print(`Hello, PRPL! sum_of_squares = {total}`)
}
```

Output:

```text
Hello, PRPL! sum_of_squares = 55
```

Verified test: `Hello World and First Function` (`1cbd0630a312`).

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

# Chapter 3: Strings and Text
PRPL has three string forms, each with one clear job:

| Form | Interpolation `{x}` | Escapes `\n` | Multiline | Best Used For |
| :--- | :--- | :--- | :--- | :--- |
| `"hi {name}"` | Yes | Yes | No | Everyday text and formatting |
| `"""..."""` | Yes | Yes | Yes | Multi-line templates and messages |
| `` `raw\text` `` | No | No | Yes | Regexes, JSON literals, file paths |

## Why Backticks Disable Interpolation
Backticks never interpret `{...}` or `\`.
That lets you write JSON (`{"ok":true}`) or regexes (`\d+`) without escaping anything.

## Formatting Cleanly
Bind complex expressions to a variable first, then interpolate the variable name (`"{label}"`).
Every `text` value also supports `for ch in s`, `.upper()`, `.lower()`, `.lines`, and `.chunks(n)`.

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

# Chapter 4: Lists (Arrays), Slices, Records, and Destructuring
A `list` is PRPL's ordered array type: `[10, 20, 30]`.
A `record` is a named-field object: `{ name: "Ada", age: 36 }`.
Both are immutable by default and expose `.len` and `.is_empty`.

## Indexing and Slicing
Use `..` to exclude the end index and `..=` to include it.
Negative indices count from the end (`arr[-1]` is the last item).

| Syntax | Meaning | Result on `[10, 20, 30, 40, 50]` |
| :--- | :--- | :--- |
| `arr[1]` | Single item (0-based) | `20` |
| `arr[-1]` | Last item | `50` |
| `arr[0..3]` | Exclusive slice | `[10, 20, 30]` |
| `arr[1..=2]` | Inclusive slice | `[20, 30]` |
| `arr[-2..]` | Last two items | `[40, 50]` |
| `arr[::-1]` | Reversed copy | `[50, 40, 30, 20, 10]` |
| `arr[0..5:2]` | Step by 2 | `[10, 30, 50]` |

## Destructuring and Rest (`...`)
Unpack record fields by name and list elements by position.
Use `...rest` to collect remaining items into a sub-list.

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

# Chapter 5: Typed Schemas and Safe Validation
External input from files or HTTP arrives as untrusted `Data`.
Define a `type` schema with field bounds and defaults, then validate with `as`.

## Recover Safely Instead of Crashing
Always pair `as` with `or` to handle invalid rows cleanly.
Use `or return fallback` or `or skip` to keep running when one input fails.

```mermaid
flowchart LR
    Raw["Untrusted Input"] --> Cast["as Person"]
    Cast -->|Valid| Typed["Typed Person"]
    Cast -->|Invalid| Safe["or fallback / skip (no crash)"]
```

## Verified Schema and Recovery Example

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

# Chapter 6: Explicit Errors, Enums, and Pattern Checks
PRPL has no hidden exceptions and no silent null pointer crashes.
Handle fallible values directly at the call site using `or`.

| Form | Effect on Failure |
| :--- | :--- |
| `expr or fallback` | Substitute a safe default value |
| `expr or return err` | Propagate the failure to the caller |
| `expr or exit "msg"` | Print a clean error and exit with code 1 |
| `expr or skip` / `stop` | Continue or break out of the enclosing loop |

## Level 1 `enum` and `is`
Model fixed states with `enum` and unpack variants safely with `if value is Enum.Variant(x)`.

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

# Chapter 7: Memory Model, Arenas, `Ring`, and `Board`
PRPL has no garbage collector. Every scope allocates in a region and frees it in O(1) time on exit.
`mem.limit(14<MB>)` bounds **all** allocations inside the block: strings, lists, records, and buffers.

## Swappable Memory Backends (`pkg.toml`)
Configure the backend and spill policy in `pkg.toml` without changing your PRPL source code:

| Setting (`[memory]` in `pkg.toml`) | Options | Behavior |
| :--- | :--- | :--- |
| `backend` | `tree`, `slab`, `fixed_slab`, `heap` | Scoped 64 KiB arena tree, segregated slab, static embedded slab, or OS heap |
| `spill` | `disk`, `forbid` | Spill cold pages to temp disk when full, or trap `MemoryError` (`F005`) |

## Bounded Structures: `Ring` and `Board`
- **`Ring<T>`** (`queue.ring(N)`): A fixed-size circular buffer that overwrites the oldest entry when full.
- **`Board<T>`** (`board.open()`): A thread-safe MVCC key-value store for sharing state across workers.

See [Memory Engines & Cluster](../guides/memory-and-cluster.html) for full visual architecture diagrams and `pkg.toml` recipes.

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

# Chapter 8: Structured Concurrency with `cap`
Run parallel work safely using `for item in items cap N`.
`cap 1` runs on one thread. `cap 4` runs up to 4 workers. `cap 0` scales to available CPU cores.
Results always return in deterministic input order.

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

# Chapter 9: Lazy Streams, Pipelines (`|>`), and File I/O
A function returning `: yield T` is a lazy generator that produces one item at a time.
Chain generators with `|>` (`filter`, `map`, `take`) so memory stays O(1) while streaming.

## File I/O and Capabilities
Read files with `read(path)` and write files with `write(path, content)` (`std/fs`).
Declare `fs = "read"` or `fs = "write"` under `[capabilities]` in `pkg.toml`.
Use `fs.safe_path(root, rel)` to block `../` path traversal automatically.

```prpl
fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

test `Lazy Generators and Pull-Based Pipelines` {
    let top_three = even_numbers(20)
        |> filter(x => x > 4)
        |> map(x => x * 10)
        |> take(3)
        |> collect()
    assert(top_three == [60, 80, 100], `lazy generator pipeline`)
    print(`top_three={top_three}`)
}
```

Output:

```text
top_three=[60, 80, 100]
```

Verified test: `Lazy Generators and Pull-Based Pipelines` (`c2ff5cc6109f`).

# Chapter 10: Physical Units and Exact Decimal Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to numbers.
The compiler verifies dimensional algebra at compile time and erases units at runtime.

## Why Exact Money Uses `std/decimal`
Binary floats (`0.1 + 0.2`) introduce rounding drift.
`std/decimal` uses explicit functions (`decimal.add`, `decimal.mul`, `decimal.round`) so money math is always exact base-10.
See [Types, Units, Decimal & ISO Conversions](../guides/types-and-conversions.html) for full invoice and physics calculators.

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

# Chapter 11: Testing, Property Tests, Formal Proofs, and Targets
PRPL separates runtime testing from formal mathematical proofs:

| Keyword / Decorator | What It Checks | Command |
| :--- | :--- | :--- |
| `test "name" { ... }` | Concrete unit, integration, or E2E assertions | `prpl test app.prpl` |
| `@property` / `--fuzz` | Hundreds of randomized inputs for edge cases | `prpl test --fuzz app.prpl` |
| `prove "name" { ... }` | Mathematical proof over **all** inputs via vendored Z3 | `prpl prove app.prpl` |

## Multi-Target Compilation
Compile the same `.prpl` file to native binaries, shared C libraries (`--shared`), WebAssembly, or OCI containers:
```bash
prpl build app.prpl -o app
prpl build --shared lib.prpl -o libapp.so
prpl build --target wasm32-wasip1 app.prpl -o app.wasm
prpl build --container app.prpl -o oci_bundle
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

test `Formal Invariants and Verified Clamping` {
    let lo = clamp_unit(-40)
    let mid = clamp_unit(42)
    let hi = clamp_unit(250)
    assert(lo == 0 && mid == 42 && hi == 100, `clamp_unit invariant holds`)
    print(`clamped={lo},{mid},{hi}`)
}
```

Output:

```text
clamped=0,42,100
```

Verified test: `Formal Invariants and Verified Clamping` (`e3560ea1a075`).

# Chapter 12: HTTP Services, Validation, TLS, Auth, and OpenAPI
Build production HTTP APIs with `@group`, `@get`, `@post`, `@put`, `@patch`, `@delete`, `@sse`, `@stream`, and `@middleware`.
Add `@validate(Schema)` to reject bad JSON with HTTP 400 before your handler runs.
Call `http.openapi(title, version)` to generate an OpenAPI 3.1 spec directly from your routes.
Use `http.serve_tls(...)` for HTTPS/TLS, `encoding.basic_auth(...)` for Basic Auth, and `crypto.hmac_sha256(...)` for signed tokens/JWTs.
See the complete [HTTP Services Guide](../guides/http-services.md) for all built-in HTTP APIs, streaming, and auth recipes.

```prpl
use `std/http`

type CreateUser = { name: text(1, 32), age: int(18, 120) }

@group(`/api/v1`)
@middleware
fn book_require_token(req: record): record? {
    if req.token != `ok` {
        return http.json(401, { error: `unauthorized` })
    }
    return null
}

@group(`/api/v1`)
@get(`/users/:id`)
fn book_get_user(req: record): record {
    return http.json(200, { id: req.params.id })
}

@group(`/api/v1`)
@validate(CreateUser)
@post(`/users`)
fn book_create_user(req: record): record {
    return http.json(201, { created: req.body.name })
}

@sse(`/events`)
fn book_events(req: record): record {
    return http.sse([{ event: `tick`, data: `1` }])
}

@stream(`/chunks`)
fn book_chunks(req: record): record {
    return http.stream([`a`, `b`], `text/plain`)
}

test `HTTP Route Decorators, SSE, and Streams` {
    let app = http.app()
    let denied = app({ method: `GET`, path: `/api/v1/users/42`, token: `no` })
    let ok = app({ method: `GET`, path: `/api/v1/users/42`, token: `ok` })
    let bad = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: `Ada`, age: 36 } })
    let ev = app({ method: `GET`, path: `/events`, token: `` })
    let st = app({ method: `GET`, path: `/chunks`, token: `` })
    assert(denied.status == 401, `middleware rejects unauthorized requests`)
    assert(ok.status == 200 && ok.body == `\{"id":"42"}`, `named route params resolve`)
    assert(bad.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201, `valid payload reaches handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    print(`http app ok: {ok.status} {created.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 201 text/event-stream
```

Verified test: `HTTP Route Decorators, SSE, and Streams` (`ef974e40da0d`).

