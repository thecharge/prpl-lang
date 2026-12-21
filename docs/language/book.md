# PRPL Language Book

# Chapter 1: Install and Hello World
Install PRPL with one command, create a project, and run it.

## Install PRPL
On Linux x86_64, download `install.sh` from the PRPL release page.
The installer checks the archive against the published SHA-256 digest.
```bash
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
prpl --version
```

## Create and Run Your First Program
Create a new project folder and run it directly:
```bash
prpl init hello
prpl run hello/main.prpl
prpl test hello/main_test.prpl
```

## Step-by-Step: Your First Function and Test
1. Define a typed function with `fn name(arg: type): return_type`.
2. Call it inside a `test` block and check the result with `assert(...)`.
3. Run `prpl test main.prpl` to verify both code and output.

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
    let pow_val = 2^3^2
    let poly = 3 + 4^2
    let sign = -5 < 0 ? -1 : 1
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

Verified test: `Bindings, Functions, and Checked Math` (`e5858cf82773`).

# Chapter 3: Unified Backtick Strings
PRPL has one string literal form: backticks (`` `...` ``).
Backtick strings span one line or many lines and support `{expr}` templating.
Double quotes (`"`) and single quotes (`'`) are rejected with `E001`.

## Step-by-Step: Writing and Templating Strings
1. Wrap any single-line or multiline text in backticks.
2. Insert values with `{expr}`. Escape a literal brace as `\{` or backtick as `` \` ``.
3. Iterate characters with `for ch in text` or split fixed blocks with `.chunks(n)`.

```prpl
test `Unified Backtick Strings and Templating` {
    let lang = `PRPL`
    let path = `C:\\users\\ada\\\{literal}`
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes need zero escaping.
Path: {path}`

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = `abcdef`.chunks(2)
    assert(path.contains(`\{literal}`), `escaped braces stay literal`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline backtick text`)
    print(`path={path} chunks={chunks}`)
}
```

Output:

```text
path=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Unified Backtick Strings and Templating` (`0d6ce7322c2c`).

# Chapter 4: Lists, Slices, Spreads, Records, and Destructuring
A `list` is an ordered array (`[10, 20, 30]`).
A `record` is a named-field object (`{ name: \`Ada\`, age: 36 }`).
Both are immutable by default and support `...` spreads.

## Step-by-Step: Slicing, Spreading, and Destructuring
1. Slice with `arr[0..3]` (exclusive), `arr[1..=2]` (inclusive), or `arr[::-1]` (reverse).
2. Combine lists with `[...a, ...b]` and extend records with `{ ...base, key: val }`.
3. Unpack nested records and lists with `let { a, items: [head, ...tail] } = obj`.

```prpl
test `Lists, Slices, Spreads, and Nested Destructuring` {
    let arr = [10, 20, 30, 40, 50]
    let combined = [...arr[0..2], 99, ...arr[-2..]]
    assert(combined == [10, 20, 99, 40, 50], `list spread combines slices`)
    assert(arr[1] == 20 && arr[-1] == 50, `positive and negative indexing`)
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], `half-open and inclusive slices`)
    assert(arr[::-1] == [50, 40, 30, 20, 10], `full reverse step slice`)
    assert(`prpl`[::-1] == `lprp`, `reverse text slice`)

    let base_rec = { tag: `ok`, version: 1 }
    let extended = { ...base_rec, version: 2, active: true }
    let payload = {
        tag: extended.tag,
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(extended.version == 2 && extended.active, `record spread overrides fields`)
    assert(tag == `ok` && id == 99 && tail == [2, 3, 4, 5], `nested record and list destructuring`)
    assert(head == 10 && mid == [20, 30, 40] && last == 50, `middle rest destructuring`)
    print(`id={id} tail={tail} combined={combined}`)
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] combined=[10, 20, 99, 40, 50]
```

Verified test: `Lists, Slices, Spreads, and Nested Destructuring` (`729fcd2d08a1`).

# Chapter 5: Typed Schemas, Multi-Type Spreads, and Safe Validation
External input from files or HTTP arrives as untrusted `Data`.
Compose schemas by spreading multiple types (`...Identity`, `...Contact`).
Attach custom error messages to range bounds like `int(1, 9999, \`id out of bounds\`)`.

## Step-by-Step: Validate and Recover Safely
1. Compose a record schema from reusable types with `...TypeA` and `...TypeB`.
2. Validate untrusted input with `value as Schema`.
3. Recover cleanly with `or fallback` or `if res is ValidationError`.

```mermaid
flowchart LR
    Raw["Untrusted Input"] --> Cast["as Account"]
    Cast -->|Valid| Typed["Typed Account"]
    Cast -->|Invalid| Safe["or fallback / is ValidationError"]
```

## Verified Schema and Recovery Example

```prpl
type Identity = {
    id: int(1, 9999, `id must be between 1 and 9999`)
}

type Contact = {
    email: text(3, 120, `email length out of bounds`)
}

type Account = {
    ...Identity
    ...Contact
    active: bool = true
}

type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = `unknown`
}

@e2e

test `Multi-Type Spreads and Custom Validation Messages` {
    let people = read(`data/people.csv`) as Person[] or []
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
        }
    }
    let acc: Account = { id: 42, email: `ada@prpl.dev` }
    let bad = { id: 0, email: `ada@prpl.dev` } as Account
    let mut err_msg = `ok`
    if bad is ValidationError {
        err_msg = bad.message
    }
    let recovered = bad or { id: 1, email: `guest@prpl.dev`, active: false }
    assert(adults == 2 && acc.active, `CSV rows and default field`)
    assert(err_msg == `id must be between 1 and 9999`, `custom validation message`)
    assert(recovered.id == 1, `safe recovery without crashing`)
    print(`adults={adults} err={err_msg} recovered={recovered.id}`)
}
```

Output:

```text
adults=2 err=id must be between 1 and 9999 recovered=1
```

Verified test: `Multi-Type Spreads and Custom Validation Messages` (`1ecd203dc141`).

# Chapter 6: Explicit Errors, Enums, and Enum-Keyed Maps
PRPL has no hidden exceptions and no silent null crashes.
Handle fallible values directly at the call site with `or`.

## Step-by-Step: Enums, Pattern Narrowing, and Enum-Keyed Maps
1. Declare closed states with `enum Role { Admin, Editor, Viewer }`.
2. Unpack payloads safely with `if val is ParseOutcome.Ready(v)`.
3. Map enum keys cleanly with `std/map` and recover missing keys with `or`.

```prpl
use `std/map`

enum Role {
    Admin
    Editor
    Viewer
}

fn role_key(r: Role): text {
    if r is Role.Admin {
        return `admin`
    }
    if r is Role.Editor {
        return `editor`
    }
    return `viewer`
}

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

test `Explicit Errors, Enums, and Enum-Keyed Maps` {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let outcome = ParseOutcome.Ready(ok_val)
    let mut extracted = 0
    if outcome is ParseOutcome.Ready(v) {
        extracted = v
    }
    let perms = map.new()
        |> map.set(role_key(Role.Admin), `read-write`)
        |> map.set(role_key(Role.Viewer), `read-only`)
    let admin_p = map.get(perms, role_key(Role.Admin)) or `none`
    let editor_p = map.get(perms, role_key(Role.Editor)) or `none`
    assert(extracted == 42 && fallback == 0, `enum matching and safe fallback`)
    assert(admin_p == `read-write` && editor_p == `none`, `enum-keyed map lookup and fallback`)
    print(`extracted={extracted} admin={admin_p} editor={editor_p}`)
}
```

Output:

```text
extracted=42 admin=read-write editor=none
```

Verified test: `Explicit Errors, Enums, and Enum-Keyed Maps` (`f6164459e0ce`).

# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
PRPL uses zero garbage collection.
Scoped arenas free every allocation in O(1) time when a block exits.
`mem.limit(14<MB>)` caps all allocations inside the block.

## Swappable Memory Backends (`pkg.toml`)
Choose a backend in `[memory]` without changing PRPL code.

| Backend | Best For | Limits & Spill |
| :--- | :--- | :--- |
| `tree` | Request-scoped APIs and pipelines | 64 KiB arena pages; O(1) bulk reset; optional disk spill |
| `slab` | Long-lived services with mixed object sizes | Segregated size classes with CLOCK eviction |
| `fixed_slab` | Bare-metal embedded MCUs (`no_std`) | Static pre-allocated buffer; zero OS heap |
| `heap` | FFI interop and standard allocator parity | Direct OS allocator under `mem.limit` accounting |

<!-- ANIM:memory-backends -->

## Step-by-Step: Bound Memory, Ring, and Board
1. Wrap work in `mem.limit(14<MB>) { ... } or exit ...`.
2. Use `Ring<T>` (`queue.ring(N)`) for fixed sliding windows.
3. Use `Board<T>` (`board.open()`) for lock-free MVCC state across workers.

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

# Chapter 8: Structured Concurrency (`cap`), Distributed `@stage`, GPU, and Embedded
Run bounded parallel work with `for item in items cap N`.
`cap 1` runs on one thread. `cap 4` runs up to 4 workers. `cap auto` matches CPU cores.
Results always return in deterministic input order.

## Beyond One Machine: `@stage`, `@gpu`, and Embedded
- Mark resumable distributed stages with `@stage` and configure peers in `cluster.toml`.
- Mark pure numeric kernels with `@gpu` for SPIR-V / PTX compilation.
- Target MCUs with `--profile embedded` and board TOML pin definitions.

<!-- ANIM:execution-topology -->

## Step-by-Step: Bounded Parallel Map
1. Write a pure function for one work item.
2. Loop with `cap 2` and `yield` each result.
3. Check that output preserves exact input order.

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

# Chapter 9: Lazy Streams, JSONL Pipelines, and Streaming Writers
A `: yield T` function is a lazy generator that produces one item at a time.
Chain streams with `|>` (`filter`, `map`, `take`) so memory stays O(1).

## True Streaming Validated File Writers
Stream validated rows directly to disk without buffering the whole file in RAM:
`write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.

## Step-by-Step: Stream a Typed JSONL File
1. Open a JSONL file lazily with `read_lines(path)`.
2. Decode and validate each line with `json.decode(line)` and `as EventRow`, using `or skip` on bad lines.
3. Filter and aggregate with O(1) memory.

```prpl
use `std/map`

use `std/json`

type EventRow = {
    id: int(1, 100000)
    kind: text(1, 32)
    amount: text(1, 32)
}

fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

@e2e

test `Lazy JSONL Streaming Pipeline and Safe Recovery` {
    let lines = read_lines(`data/events.jsonl`) or exit `missing events`
    let mut purchases = 0
    let mut skipped = 0
    let mut total = 0d
    for line in lines {
        let obj = json.decode(line)
        if is_err(obj) {
            skipped += 1
            skip
        }
        let row = obj as EventRow or skip
        if row.kind == `purchase` {
            purchases += 1
            let amt = row.amount as decimal or 0d
            total = total + amt
        }
    }
    let top_three = even_numbers(20)
        |> filter(x => x > 4)
        |> map(x => x * 10)
        |> take(3)
        |> collect()
    assert(purchases == 2 && skipped == 1 && total == 69.94d, `lazy JSONL stream with safe recovery`)
    assert(top_three == [60, 80, 100], `lazy generator pipeline`)
    print(`purchases={purchases} skipped={skipped} total={total} top={top_three}`)
}
```

Output:

```text
purchases=2 skipped=1 total=69.94 top=[60, 80, 100]
```

Verified test: `Lazy JSONL Streaming Pipeline and Safe Recovery` (`cc71461b0e6a`).

# Chapter 10: Physical Units and Native `Decimal` Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to floats.
The compiler verifies dimensional algebra at compile time and erases units at runtime.

## First-Class `Decimal` Literals and Native Math
Suffix exact base-10 numbers with `d` (`19.99d`, `10d`) or cast with `decimal(x)`.
Use `+`, `-`, `*`, `/`, `^`, and comparisons directly—no `.add` or `.mul` boilerplate.
Mixed expressions like `a + b^2` widen `int` and `float` to `decimal` automatically.

## Step-by-Step: Units and Exact Financial Math
1. Divide `100.0<m>` by `10.0<s>` to produce `10.0<m/s>`.
2. Compute exact invoice totals and `a + b^2` using `d` literals.
3. Verify `0.10d + 0.20d == 0.3d` with zero floating-point drift.

```prpl
test `Physical Units and Native Decimal Equations` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    let exact = 0.10d + 0.20d
    let invoice = (19.99d * 3) * (1 + 0.08d)
    let quad = 1.5d + 2.5d^2
    assert(speed == 10.0<m/s>, `meters divided by seconds equals m/s`)
    assert(exact == 0.3d && invoice == 64.7676d && quad == 7.75d, `exact base-10 math`)
    print(`speed={speed} exact={exact} invoice={invoice} quad={quad}`)
}
```

Output:

```text
speed=10.0 m/s exact=0.30 invoice=64.7676 quad=7.75
```

Verified test: `Physical Units and Native Decimal Equations` (`b8d28d4aad90`).

# Chapter 11: Testing, Property Tests, Fuzzing, SMT Proofs, and Targets
PRPL builds four verification layers directly into the compiler.

| Layer | What It Checks | Command |
| :--- | :--- | :--- |
| `test` | Unit, integration, or E2E assertions | `prpl test app.prpl` |
| `test ... for` | Parameterized table and property tests | `prpl test app.prpl` |
| `--fuzz` | Type-driven boundary fuzzing | `prpl test --fuzz app.prpl` |
| `prove` | Formal SMT proof over all inputs (vendored Z3) | `prpl prove app.prpl` |

## Step-by-Step: Verify and Build for Any Target
1. Write concrete `test` blocks for normal and boundary inputs.
2. Run `prpl test --fuzz app.prpl` to search edge cases automatically.
3. Compile one source file to native, shared C ABI, WASM, GPU, or OCI container:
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
Build production HTTP APIs with typed route decorators and zero external frameworks.

## Built-In HTTP Capabilities

| Capability | Built-In API | Notes |
| :--- | :--- | :--- |
| Routing & Groups | `@get`, `@post`, `@put`, `@patch`, `@delete`, `@group` | Named `:id` path params and typed responses |
| Validation | `@validate(Schema)` | Rejects invalid JSON with HTTP 400 automatically |
| OpenAPI 3.1 | `http.openapi(title, version)` | Generates Swagger JSON directly from declared routes |
| TLS & Auth | `http.serve_tls`, `encoding.basic_auth`, `crypto.hmac_sha256` | Native HTTPS, Basic Auth, Bearer, and signed JWTs |
| Streaming & Fetch | `@sse`, `@stream`, `http.fetch` | Server-Sent Events, chunked responses, web-standard fetch |

## Step-by-Step: Test Routes, Middleware, and Validation
1. Expose `/health` for readiness probes and protect `/api/v1` with `@middleware`.
2. Attach `@validate(CreateUser)` to reject bad payloads before the handler runs.
3. Call `http.app()` inside a `test` block to verify status codes without opening a socket.

```prpl
use `std/http`

use `std/json`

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

@get(`/health`)
fn book_health(req: record): record {
    return http.json(200, { status: `ok` })
}

@sse(`/events`)
fn book_events(req: record): record {
    return http.sse([{ event: `tick`, data: `1` }])
}

@stream(`/chunks`)
fn book_chunks(req: record): record {
    return http.stream([`a`, `b`], `text/plain`)
}

test `HTTP Route Decorators, Health, Validation, and Streams` {
    let app = http.app()
    let health = app({ method: `GET`, path: `/health`, token: `` })
    let denied = app({ method: `GET`, path: `/api/v1/users/42`, token: `no` })
    let ok = app({ method: `GET`, path: `/api/v1/users/42`, token: `ok` })
    let bad = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: `Ada`, age: 36 } })
    let ev = app({ method: `GET`, path: `/events`, token: `` })
    let st = app({ method: `GET`, path: `/chunks`, token: `` })
    assert(health.status == 200, `health endpoint returns 200`)
    assert(denied.status == 401, `middleware rejects unauthorized requests`)
    assert(ok.status == 200 && ok.body == `\{"id":"42"}`, `named route params resolve`)
    assert(bad.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201, `valid payload reaches handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    print(`http app ok: {health.status} {ok.status} {created.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 200 201 text/event-stream
```

Verified test: `HTTP Route Decorators, Health, Validation, and Streams` (`ea0abcbda268`).

