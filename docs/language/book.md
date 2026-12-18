# PRPL Language Book

# Chapter 1: Hello World, Install, and First Program
Run a PRPL program in the VM or compile it to a native executable.
The book shows each lesson test and its recorded output.

## Create your first project
Install PRPL using the Linux instructions in the packaging guide.
Open a terminal in a writable directory. Run `prpl --version` to check your installation.
Choose a directory without an existing `hello` folder.
```bash
prpl init hello
prpl run --vm hello/main.prpl
prpl test --vm hello/main_test.prpl
```

## How the Toolchain Works
```mermaid
flowchart LR
    Src["PRPL Source (.prpl)"] --> Check["prpl check / fmt"]
    Check --> VM["prpl run --vm (Tier-0 VM)"]
    Check --> Build["prpl build (Native C11 / WASM / GPU)"]
    Check --> Test["prpl test / mutate / prove / doc"]
    Check --> IDE["Browser WASM IDE"]
```

## Your First 15-Minute Program
Write a typed function with `fn`, loop with `for i in 1..6`, and print results clearly.
Use the browser editor to try the starter project without installing PRPL.

```prpl
fn square(n: int): int {
    return n * n
}

test "Hello World and First Function" {
    let mut total = 0
    for i in 1..6 {
        total += square(i)
    }
    assert(total == 55, "sum of squares 1..5 is 55")
    print("Hello, PRPL! sum_of_squares = {total}")
}
```

Output:

```text
Hello, PRPL! sum_of_squares = 55
```

Verified test: `Hello World and First Function` (`5ba7042a0656`).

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

# Chapter 3: Raw Strings, Multiline Text, and Streamable Text
Choose a string form based on how you want to handle line breaks and backslashes.

| Literal | Interpolation `{expr}` | Backslash Escapes `\` | Multiline |
| :--- | :--- | :--- | :--- |
| `"hello {name}"` | Yes | Yes | No |
| `"""..."""` | Yes | Yes | Yes |
| `` `C:\raw\{literal}` `` | No | No | Yes |

## Pure Raw Backtick Strings
Backticks preserve braces and backslashes. Use them for paths or regular expressions.

## Iterable and Streamable `text`
Every `text` value works directly in `for ch in s` loops, pipelines (`s |> ...`), `.chars()`, `.lines()`, and `.chunks(n)`.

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

# Chapter 4: Core Types, Unified Slices, and Destructuring
PRPL combines Python-style slicing with TypeScript-style nested destructuring.
Every core type exposes clean Day-1 properties (`.len`, `.is_empty`, `.abs`) and immutable methods.

## Unified Range and Slice Syntax
Both `for` loops and `[...]` slices use `..` (half-open) and `..=` (inclusive).
The `...` token is reserved exclusively for spread, rest patterns, and variadic arguments.

| Syntax | Meaning | Example on `[10, 20, 30, 40, 50]` |
| :--- | :--- | :--- |
| `arr[1]` | Single element (0-based) | `20` |
| `arr[-1]` | Last element via negative index | `50` |
| `arr[0..3]` | Half-open slice | `[10, 20, 30]` |
| `arr[1..=2]` | Inclusive slice | `[20, 30]` |
| `arr[-2..]` | Last two elements | `[40, 50]` |
| `arr[-1..=2]` | Descending reverse slice | `[50, 40, 30]` |
| `arr[::-1]` | Full reversed copy | `[50, 40, 30, 20, 10]` |
| `arr[0..5:2]` | Stepped stride slice | `[10, 30, 50]` |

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

# Chapter 5: Typed Schemas and One-Pass Data Validation
Reading an external file returns opaque `Data` that your code cannot touch until validated.
Define a `type` schema with numeric bounds, text length limits, and default values.
Apply `as Person[]` to validate CSV or JSON in a single pass with clear field-path errors.

```mermaid
flowchart LR
    Raw["read(file) -> Data (Untrusted)"] --> Cast["as Person[]"]
    Cast -->|Valid| Typed["Typed Person[]"]
    Cast -->|Invalid| Err["ValidationError handled by or"]
```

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

# Chapter 7: Zero-GC Memory, `mem.limit`, `Ring`, and `Board`
PRPL allocates values inside scoped regions and frees each region in O(1) time on exit.
Use `mem.limit(14<MB>) { ... }` with PRPL unit literals to enforce an exact memory ceiling.
Fixed-capacity `Ring` buffers and MVCC `Board` stores share data safely without a garbage collector.

```mermaid
stateDiagram-v2
    [*] --> ScopeEnter: Enter block or mem.limit(14<MB>)
    ScopeEnter --> Allocate: Bump-allocate in 64 KiB page
    Allocate --> Adopt: Return or yield promotes result
    Allocate --> ScopeExit: Normal exit, error, or defer unwind
    Adopt --> ScopeExit
    ScopeExit --> [*]: O(1) page reset
```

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

# Chapter 8: Structured Concurrency with `cap`
Run parallel work safely using `for item in items cap N`.
Use `cap N` to limit how many iterations can run together.
The result still needs space for each square. Larger inputs can need more memory.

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

# Chapter 9: Lazy Streams and Pipelines
Functions with `: yield T` compile into stackless state machines that produce one item at a time.
Chain streams with `|>` to filter, map, and take values.
Collecting all results can still consume memory proportional to the output size.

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

# Chapter 10: Physical Units and Compile-Time Dimensions
Attach physical units like `<m>`, `<s>`, `<kg>`, and `<MB>` directly to numeric values.
The compiler checks dimensional algebra at compile time and erases unit overhead completely at runtime.
Adding meters to seconds fails before compilation finishes instead of failing in production.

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

# Chapter 11: Formal Proofs, Packages, and Multi-Target Builds
Pure functions support automated mathematical proofs using `prove` and the bundled Z3 SMT solver.
A proof covers the stated property under its assumptions. A timeout leaves the property unresolved.
Run these commands from the source checkout. Install Zig for the container build.

```bash
prpl prove examples/12_prove_smt.prpl
prpl build --target wasm32-wasip1 examples/16_wasm_target.prpl -o app.wasm
prpl build --container examples/18_rootless_container/main.prpl -o oci_bundle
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

# Chapter 12: HTTP Services, Validation, SSE, and Streams
Group routes with `@group`, `@get`, `@post`, `@sse`, `@stream`, and `@middleware`.
Add `@validate(Schema)` to reject bad payloads with status 400 before handlers run.
Call `http.app()` to build a static radix router with automatic OpenTelemetry spans.
Native Linux builds use `epoll` persistent workers and support TLS with `http.serve_tls`.
Read the full [HTTP Services Guide](../guides/http-services.md) for logging, metrics, and error handling.

```prpl
use "std/http"

type CreateUser = { name: text(1, 32), age: int(18, 120) }

@group("/api/v1")
@middleware
fn book_require_token(req: record): record? {
    if req.token != "ok" {
        return http.json(401, { error: "unauthorized" })
    }
    return null
}

@group("/api/v1")
@get("/users/:id")
fn book_get_user(req: record): record {
    return http.json(200, { id: req.params.id })
}

@group("/api/v1")
@validate(CreateUser)
@post("/users")
fn book_create_user(req: record): record {
    return http.json(201, { created: req.body.name })
}

@sse("/events")
fn book_events(req: record): record {
    return http.sse([{ event: "tick", data: "1" }])
}

@stream("/chunks")
fn book_chunks(req: record): record {
    return http.stream(["a", "b"], "text/plain")
}

test "HTTP Route Decorators, SSE, and Streams" {
    let app = http.app()
    let denied = app({ method: "GET", path: "/api/v1/users/42", token: "no" })
    let ok = app({ method: "GET", path: "/api/v1/users/42", token: "ok" })
    let bad = app({ method: "POST", path: "/api/v1/users", token: "ok", body: { name: "", age: 12 } })
    let created = app({ method: "POST", path: "/api/v1/users", token: "ok", body: { name: "Ada", age: 36 } })
    let ev = app({ method: "GET", path: "/events", token: "" })
    let st = app({ method: "GET", path: "/chunks", token: "" })
    assert(denied.status == 401, "middleware rejects unauthorized requests")
    assert(ok.status == 200 && ok.body == `{"id":"42"}`, "named route params resolve")
    assert(bad.status == 400, "schema validation rejects invalid payload")
    assert(created.status == 201, "valid payload reaches handler")
    assert(ev.content_type == "text/event-stream", "SSE sets event-stream content type")
    assert(st.content_type == "text/plain", "chunked stream preserves content type")
    print("http app ok: {ok.status} {created.status} {ev.content_type}")
}
```

Output:

```text
http app ok: 200 201 text/event-stream
```

Verified test: `HTTP Route Decorators, SSE, and Streams` (`434552efa930`).

