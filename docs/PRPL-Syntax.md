# PRPL Language Reference

PRPL uses one consistent syntax across three progressive levels.
End each statement with a newline.
Every code example below comes from a passing compiler test.

## 1. Reserved Keywords

PRPL reserves 27 words.
Do not use these words as variable or function names.

| Keyword | Category | Purpose | Example |
| :--- | :--- | :--- | :--- |
| `let` | Declaration | Bind an immutable value. | `let x = 10` |
| `mut` | Declaration | Allow reassignment on a binding. | `let mut n = 0` |
| `fn` | Declaration | Define a typed function or generator. | `fn add(a: int, b: int): int` |
| `type` | Declaration | Define a schema, range, or union type. | `type Port = int(1, 65535)` |
| `enum` | Declaration | Define a closed set of tagged variants. | `enum Status { Ok, Err(text) }` |
| `use` | Declaration | Import a standard or package module. | ``use `std/http` `` |
| `export` | Declaration | Expose a symbol to importing packages. | `export fn total(): int` |
| `extern` | Declaration | Declare an audited native C function. | `extern fn c_abs(x: int): int` |
| `if` | Control Flow | Branch on a boolean condition. | `if x > 0 { return x }` |
| `else` | Control Flow | Run the fallback branch of an `if`. | `else { return 0 }` |
| `for` | Control Flow | Loop over a range, list, stream, or condition. | `for x in 0..10 { yield x }` |
| `in` | Control Flow | Connect a loop variable to its iterable. | `for row in rows { ... }` |
| `return` | Control Flow | Return a value from a function. | `return a + b` |
| `yield` | Control Flow | Emit one item from a lazy generator. | `yield item` |
| `defer` | Control Flow | Run cleanup when the current scope exits. | `defer close(file)` |
| `skip` | Control Flow | Skip the rest of the current loop turn. | `row as User or skip` |
| `stop` | Control Flow | Exit the enclosing loop immediately. | `if done { stop }` |
| `exit` | Control Flow | Stop the process with exit code 1. | ``or exit `bad config` `` |
| `cap` | Concurrency | Bound concurrent workers in a `for` loop. | `for id in ids cap 4 { ... }` |
| `as` | Validation | Validate or cast a value to a target type. | `raw as User` |
| `is` | Validation | Test a type or unpack an enum variant. | `if res is Status.Ok { ... }` |
| `or` | Validation | Recover safely from an error or `null`. | `val or 0` |
| `test` | Verification | Define a runnable test block. | ``test `adds` { assert(1 + 1 == 2) }`` |
| `prove` | Verification | Define a formal SMT proof block. | ``prove `abs` { ... }`` |
| `true` | Literal | Boolean true value. | `let ok = true` |
| `false` | Literal | Boolean false value. | `let ok = false` |
| `null` | Literal | Empty value for optional `T?` types. | `let name: text? = null` |

## 2. Operators and Precedence

Operators are listed from highest to lowest precedence.
Every arithmetic operator checks integer overflow and traps `F002`.

| Precedence | Category | Operators | Meaning and Example |
| :---: | :--- | :--- | :--- |
| 1 | Member, Index, Call | `x.f`, `x[i]`, `x[a..b]`, `f(a)` | Access field, index, slice, or call. |
| 2 | **Power** | `^` | Right-associative power: `2^3^2 == 512`, `a + b^2`. |
| 3 | **Unary** | `-x`, `!x` | Numeric negation (`-7`, `-1.5d`) and boolean NOT (`!ok`). |
| 4 | Multiplicative | `*`, `/`, `%` | `/` yields `float` or `decimal`; use `div(a, b)` for `int`. |
| 5 | Additive | `+`, `-` | Checked math; widens `int`/`float` with `decimal`. |
| 6 | Cast | `as` | Validate or convert: `raw as decimal`, `body as User`. |
| 7 | Range | `..`, `..=` | Half-open (`0..5`) and inclusive (`0..=5`) ranges. |
| 8 | Comparison & Type Test | `<`, `<=`, `>`, `>=`, `is` | Ordering and pattern/type checks (`x is Role.Admin`). |
| 9 | Equality | `==`, `!=` | Structural equality; numeric equality on `decimal`. |
| 10 | Logical AND | `&&` | Short-circuiting boolean AND. |
| 11 | Logical OR | `\|\|` | Short-circuiting boolean OR. |
| 12 | **Ternary** | `cond ? a : b` | Right-associative lazy single-line branch (`x < 0 ? -x : x`). |
| 13 | Pipeline | `\|>` | Pass left value as first argument: `xs \|> filter(f)`. |
| 14 | Fallback | `or` | Unwrap error or `null`: `x or 0`, `x or return`, `x or skip`. |
| 15 | Assignment | `=`, `+=`, `-=`, `*=`, `/=` | Mutate a `let mut` variable. |

## 3. Progressive Levels

Set `level = 1`, `2`, or `3` in `pkg.toml`.
Higher levels unlock concurrency, formal proofs, and hardware targets.

| Level | Focus | Unlocked Features |
| :---: | :--- | :--- |
| 1 | Scripts and services | `let`/`mut`, `fn`, `type`, `enum`, `as`/`or`/`is`, backtick strings, slices, spreads, `? :`, `^`, `decimal`. |
| 2 | Systems and concurrency | `cap`, `defer`, `yield`, pipelines (`\|>`), `mem.limit`, `Ring`, `Board`, physical units, `prove`. |
| 3 | Distributed and hardware | `@stage`, checkpoints, `@gpu` kernels, embedded MCU boards, `extern fn`, `prpl build --shared`. |

## 4. Variables, Functions, Ternary, and Checked Math

`let` creates an immutable binding.
Add `mut` only when a variable must change.
Use `^` for powers and `cond ? a : b` for single-line branches.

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

## 5. Exhaustive Type System

PRPL enforces static types at compile time and validates external data at runtime.

### Primitive and Numeric Types

| Type | Literals / Construction | Precision & Rules |
| :--- | :--- | :--- |
| `int`, `i8`, `i16`, `i32`, `i64`, `i128`, `i256` | `42`, `1_000`, `0xFF`, `0b1010` | Checked signed integers; optional range bounds `int(1, 65535)`. |
| `u8`, `u16`, `u32`, `u64`, `u128`, `u256`, `usize` | `0`, `255` | Non-negative unsigned integers and platform sizes. |
| `float`, `f16`, `bf16`, `f32`, `f64`, `f128` | `3.14`, `6.02e23`, `9.81<m/s^2>` | IEEE-754 floating point; optional compile-time SI units. |
| `decimal` | `19.99d`, `10d`, `decimal(x)`, `x as decimal` | Exact base-10 arithmetic (`+`, `-`, `*`, `/`, `^`, `-x`, comparisons); auto-widens `int`/`float`. |
| `text`, `char`, `bytes` | `` `hello {name}` `` | Unified UTF-8 backtick strings, Unicode scalars, and raw byte buffers. |
| `bool`, `null`, `void` | `true`, `false`, `null` | Booleans, optional absence (`T?`), and empty return type. |

### Exact Temporal Types (`std/time`)

| Type | Meaning | Validation / Parsing |
| :--- | :--- | :--- |
| `Timestamp` | UTC instant in milliseconds since Unix epoch. | `time.parse_rfc3339(text)` / `time.format_rfc3339(ts)` |
| `Date` | Calendar date (`YYYY-MM-DD`). | `time.format_date(ts)`, `time.year`, `time.month`, `time.day` |
| `Time` | Wall-clock time of day (`HH:MM:SS`). | `time.hour`, `time.minute`, `time.second` |
| `DateTime` | Combined calendar date and wall-clock time. | `time.parse_rfc3339` / `time.add_days` |
| `Duration` | Signed elapsed span in milliseconds. | `time.diff_ms(a, b)`, `time.add_ms(ts, delta)` |
| `Timezone` | UTC offset or IANA zone identifier. | `time.utc_offset_minutes(zone)` |

### Exact Standard ISO & Network Types (`std/iso`)

| Type | Standard | Validation Function |
| :--- | :--- | :--- |
| `Email` | RFC 5322 / 5321 | `iso.email(text)` |
| `E164` | ITU-T E.164 phone number | `iso.e164(text)` |
| `CountryCode` | ISO 3166-1 alpha-2 | `iso.country_code(text)` |
| `LanguageTag` | BCP 47 / RFC 5646 | `iso.language_tag(text)` |
| `Currency` | ISO 4217 3-letter code | `iso.currency(text)` |
| `Iban` | ISO 13616 bank account (Mod-97) | `iso.iban(text)` |
| `Bic` | ISO 9362 SWIFT/BIC code | `iso.bic(text)` |
| `Uuid` | RFC 9562 (including UUIDv7) | `iso.uuid(text)` / `iso.uuid_v7()` |
| `Ulid` | Crockford Base32 ULID | `iso.ulid(text)` |
| `Url` | RFC 3986 URI / URL | `iso.url(text)` |
| `IpAddr` | IPv4 / IPv6 address | `iso.ip_addr(text)` |
| `Cidr` | IPv4 / IPv6 CIDR block | `iso.cidr(text)` |
| `MacAddr` | IEEE 802 MAC address | `iso.mac_addr(text)` |
| `Hostname` | RFC 1123 DNS hostname | `iso.hostname(text)` |
| `SemVer` | Semantic Versioning 2.0.0 | `iso.semver(text)` |
| `MimeType` | RFC 2045 media type | `iso.mime_type(text)` |

See [Types, Units, Decimal & ISO Conversions](guides/types-and-conversions.html) for full conversion and financial examples.

## 6. Unified Backtick Strings

PRPL has one string literal form: backticks (`` `...` ``).
Backtick strings span one line or many lines and support `{expr}` templating.
Double quotes (`"`) and single quotes (`'`) are rejected with `E001`.
Escape a literal backtick as `` \` `` and a literal brace as `\{`.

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

## 7. Lists, Slices, Destructuring, Spreads, and Records

Lists are ordered arrays (`[10, 20, 30]`).
Slices use `..` (exclusive) and `..=` (inclusive).
Spread lists with `[...a, ...b]` and records with `{ ...base, field: val }`.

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

## 8. Schemas, Multi-Type Spreads, and Custom Validation

Compose schemas by spreading multiple types (`...Identity`, `...Contact`).
Attach custom messages to limits (`int(1, 9999, \`id out of bounds\`)`) and `check(...)` predicates.
Validate untrusted data with `as` and recover safely with `or`.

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

## 9. Enums, Enum-Keyed Structures, and Error Recovery

Model closed states with `enum` and unpack payloads with `if x is Variant(...)`.
Map enum states to structured permissions or handlers without null checks.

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

## 10. Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`

PRPL uses zero garbage collection.
Scoped arenas reset in O(1) time.
Choose `tree`, `slab`, `fixed_slab`, or `heap` in `cluster.toml`, bound memory with `mem.limit`, and share state with `Ring` and `Board`.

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

## 11. Structured Concurrency (`cap`), Distributed `@stage`, GPU, and Embedded

Bound parallel loops with `cap N` or `cap auto`.
Scale across machines with `@stage` checkpoints, run `@gpu` kernels, or target embedded MCUs with board TOML definitions.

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

## 12. Lazy Streams, Pipelines (`|>`), and Streaming Writers

Process large files with O(1) memory using `read_lines`, `yield` generators, `|>`, `filter`, and `map`.
Write validated streams directly to disk with `write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.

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

## 13. Physical Units and Native `Decimal` Math

Attach SI units (`float<m/s^2>`) for compile-time dimensional checking.
Use `decimal` literals (`19.99d`) directly in normal equations like `a + b^2` with zero `.add`/`.mul` boilerplate.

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

## 14. Decorators Reference

Decorators start with `@` and attach metadata or compile-time behavior.

| Decorator | Purpose | Example |
| :--- | :--- | :--- |
| `@get`, `@post`, `@put`, `@patch`, `@delete` | Register HTTP route handler. | ``@get(`/health`)`` |
| `@sse`, `@stream` | Register SSE or chunked HTTP stream. | ``@sse(`/events`)`` |
| `@group` | Prefix a group of HTTP routes. | ``@group(`/api/v1`)`` |
| `@middleware` | Run auth, CORS, or logging before routes. | `@middleware fn auth(req)` |
| `@validate` | Validate JSON request body automatically. | `@validate(CreateUser)` |
| `@span` | Emit an OpenTelemetry trace span. | ``@span(`orders.create`)`` |
| `@stage` | Mark a resumable distributed stage. | `@stage fn process(batch)` |
| `@idempotent`, `@retry` | Safe retry policy for fallible calls. | `@idempotent @retry(3)` |
| `@unit`, `@integration`, `@e2e` | Tag test execution tier. | ``@unit test `adds` { ... }`` |
| `@doc` | Contribute a passing test directly to docs. | ``@doc(`language/01-hello`)`` |
| `@gpu` | Compile a pure kernel for GPU execution. | `@gpu fn saxpy(...)` |
| `@pack`, `@align` | Control C ABI struct packing and alignment. | `@pack type Header = { ... }` |

## 15. Testing, Property Tests, Fuzzing, SMT Proofs, and Targets

PRPL builds four verification layers directly into the compiler:
- **Unit, integration, and E2E tests (`test`)**: concrete inputs and `assert(...)`.
- **Table & property tests (`test ... for x in ...`)**: parameterized and randomized inputs.
- **Type-driven fuzzing (`prpl test --fuzz`)**: searches boundary values automatically.
- **Formal SMT proofs (`prove`)**: proves invariants for all inputs with vendored Z3.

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

## 16. HTTP Services, Validation, TLS, Auth, and OpenAPI

Build production HTTP servers with typed routes, `@validate`, TLS, Bearer/Basic/JWT auth, SSE, streaming `fetch`, and built-in OpenAPI generation.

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

## 17. Packages and `pkg.toml` Configuration

Every PRPL package uses one `pkg.toml` manifest in the package root.

```toml
[package]
name = "billing_api"
version = "0.1.0"
level = 2

[capabilities]
net = true
fs_read = ["./data"]
fs_write = ["./out"]

[memory]
backend = "tree"
budget = "64MB"
spill = "none"

[dependencies]
shared = { path = "../shared" }
```

## 18. Standard Library, Diagnostics, and Interop

- **All 56 Built-Ins & 32 Standard Library Modules (with target matrix):** [Built-Ins & Standard Library Reference](guides/stdlib-reference.html)
- **All Compiler & Runtime Diagnostics (`E001`–`F009`):** [Diagnostics Catalog](guides/diagnostics.html)
- **FFI & Multi-Language Interop (C / Python):** [FFI & Interop Guide](guides/ffi-and-interop.html)
- **GPU & Embedded MCU Targets:** [GPU & Embedded Guide](guides/gpu-and-embedded.html)
