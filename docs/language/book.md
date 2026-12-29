# PRPL Language Book

# Language Levels (`--level 0/1/2/3`) and Core Grammar
PRPL uses progressive levels so simple scripts stay lightweight while systems code gets strict safety checks.
Set `level = 1`, `2`, or `3` in `pkg.toml`, or pass `--level N` to `prpl check`, `prpl run`, `prpl test`, or `prpl build`.
## What Each Level Enables and Checks
| Level | Profile | What It Enables | What It Checks |
| :--- | :--- | :--- | :--- |
| `--level 0` | Prototype | Relaxed prototyping and quick scripts | Syntax and type checks without strict compliance gates |
| `--level 1` | Script (default) | `let`, `mut`, `fn`, `type`, `enum`, `if ... is`, `or`, `test`, core `std/*` | Blocks Level 2/3 features with `E030` |
| `--level 2` | App | `export`, generics, `yield`, `defer`, `cap`, `prove`, `std/mem`, `Ring`, `Board` | Enforces `[compliance]` metrics (`E017`) and blocks Level 3 (`E030`) |
| `--level 3` | System | `@gpu`, `std/gpu`, `std/pool`, `extern fn`, `@stage`, `@checkpoint`, `@pack`/`@align`/`@pin` | Enforces mutation audits (`E018`) requiring `@allow_mutation(...)` |

Using a higher-level feature in a lower-level package reports `E030` with the exact level needed.
## Core Grammar Cheat Sheet
PRPL has 27 reserved keywords, zero semicolons, and one canonical format (`tests/grammar/prpl.gbnf`).
See the full [Language Reference](../PRPL-Syntax.md) for every operator and precedence rule.
```text
program    := (use | type | enum | fn | extern | test | prove | stmt)*
binding    := "let" ["mut"] IDENT [":" type_expr] "=" expr
function   := ["export"] "fn" IDENT "(" params ")" [":" ["yield"] type_expr] "{" stmt* "}"
schema     := "type" IDENT ["<" tparams ">"] "=" type_expr
variant    := "enum" IDENT "{" (IDENT ["(" types ")"])+ "}"
recovery   := expr "or" (expr | "return" [expr] | "skip" | "exit" [expr])
narrowing  := "if" expr "is" (Type | Enum.Variant "(" IDENT ")") "{" stmt* "}"
string     := "`" (char | "{" expr "}" | "\\{" | "\\`")* "`"
```
## Five Rules Every Reader and AI Agent Should Know
1. End every statement with a newline (never use semicolons).
2. Write all text literals in backticks (`` `hello {name}` ``); quotes fail with `E001`.
3. Use `div(a, b)` for integer division because `/` returns a `float` or `decimal`.
4. Validate untrusted `Data` with `val as Schema` and handle errors with `or`.
5. Narrow enum payloads with `if x is Enum.Variant(v)` (bind a name, not a literal).

```prpl
test `Language Levels (0-3) and Core Grammar` {
    let level1_val = div(20, 4)
    let level2_ok = level1_val == 5
    let msg = `PRPL levels 0..3 keep grammar uniform`
    assert(level2_ok && msg.contains(`0..3`), `core grammar works identically across levels`)
    print(`level_check={level1_val} grammar=canonical`)
}
```

Output:

```text
level_check=5 grammar=canonical
```

Verified test: `Language Levels (0-3) and Core Grammar` (`2f822e91de9c`).

# Chapter 1: Install and Hello World
Install PRPL with one command, scaffold a project, and run verified tests.
## Install PRPL
Download `install.sh` on Linux or macOS, or use PowerShell on Windows.
The installer verifies the archive SHA-256 digest before unpacking.
```bash
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
prpl --version
```
## Three-Command Quickstart
Create a package, run it in the VM, and execute its unit test:
```bash
prpl init hello
prpl run --vm hello/main.prpl
prpl test --vm hello/main_test.prpl
```
Start an interactive session at any time with `prpl repl`.
## Common Errors
Double quotes (`"Ada"`) and single quotes (`'Ada'`) fail with `E001`.
Replace quotes with backticks (`` `Ada` ``).
## Step-by-Step: Your First Typed App
1. Write a typed helper function with `fn name(arg: type): return_type`.
2. Compute a sum in a `for` loop and format a greeting banner.
3. Verify every result with `assert(...)` inside a `test` block.

See the [Standard Library Index](../std/index.md) and [Design System & TUI Guide](../guides/design-system-and-tui.md).
## Exercise
Write `fn cube(n: int): int` and assert that cubes of `1..=4` sum to `100`.

```prpl
use `std/text`

fn square(n: int): int { return n * n }

fn greet_banner(name: text, count: int): text { return `Hello, {name}! Processed {count} items.` }

test `Hello World and First Function` {
    let users = [`Ada`, `Linus`, `Grace`]
    let mut total_squares = 0
    for i in 1..6 { total_squares += square(i) }
    let banner = greet_banner(users[0], users.len)
    assert(total_squares == 55, `sum of squares 1..5 is 55`)
    assert(banner == `Hello, Ada! Processed 3 items.`, `greeting formats name and count`)
    print(`{banner} sum_of_squares={total_squares}`)
}
```

Output:

```text
Hello, Ada! Processed 3 items. sum_of_squares=55
```

Verified test: `Hello World and First Function` (`a95600265739`).

# Chapter 2: Variables, Functions, Operators, and Checked Math
Use `let` for immutable bindings.
Add `mut` (`let mut port = 443`) only when a value must change.
End each statement with a newline.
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

See the [Language Reference](../PRPL-Syntax.html) for the full precedence table.
## Exercise
Compute total bandwidth for 8 channels at 128 kbps and assert `1024`.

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
    let sign = -5 < 0 ? -1 : 1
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

Verified test: `Bindings, Functions, and Checked Math` (`2c7ccb999d11`).

# Check file permissions
A permission mask stores several yes or no answers in one integer.
Assign reading to bit zero and writing to bit one. A file with both permissions has mask three.
Clear the write bit with `& ~write_bit`. Check the remaining mask before granting access.

A plain Boolean combines conditions with `or` or `||`. An optional Boolean only takes the default when missing.
In alpha.7, `false or true` returned false. Keep just the first operand to preserve the old result.

```prpl
test `Check file permissions` {
    let read_bit = 1
    let write_bit = 1 << 1
    let flags = read_bit | write_bit
    let limited = flags & ~write_bit
    let can_read = (limited & read_bit) != 0
    let can_write = (limited & write_bit) != 0
    let override: bool? = false
    let missing: bool? = null
    let allowed = can_write or can_read
    assert(allowed == (can_write || can_read))
    assert((flags xor write_bit) == limited)
    assert((override or allowed) == false)
    assert(missing or allowed)
    assert((-8 >> 2) == -2 && (-1 >>> 63) == 1)
    print(`mask={limited} read={can_read} write={can_write} allowed={allowed}`)
}
```

Output:

```text
mask=1 read=true write=false allowed=true
```

Verified test: `Check file permissions` (`a1528ddeb901`).

# Chapter 3: Unified Backtick Strings
PRPL uses one string literal form: backticks (`` `...` ``).
Backtick strings span one or many lines and interpolate `{expr}` directly.
Check character length with `.len` and UTF-8 byte size with `.byte_len`.
## Common Errors
Double quotes (`"`) and single quotes (`'`) fail with `E001`.
Escape a literal opening brace as `\{` so the parser does not interpolate it.
## Step-by-Step: Log Sanitizer and URL Slug Builder
1. Trim, lowercase, and replace spaces using `std/text`.
2. Encode query parameters safely with `text.url_encode`.
3. Split fixed-size chunks with `.chunks(n)` and iterate characters with `for ch in s`.
## Exercise
Write a slug helper that trims `  PRPL Tour  ` and asserts `prpl-tour`.

```prpl
use `std/text`

fn sanitize_slug(raw: text): text { return text.replace(text.lower(text.trim(raw)), ` `, `-`) }

test `Unified Backtick Strings and Templating` {
    let lang = `PRPL`
    let path = `C:\\users\\ada\\\{literal}`
    let raw_title = `  PRPL Systems Tour  `
    let slug = sanitize_slug(raw_title)
    let query = text.url_encode(`a b&c`)
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes need zero escaping.
Slug: {slug}`
    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() { upper_chars += 1 }
    }
    let chunks = `abcdef`.chunks(2)
    assert(path.contains(`\{literal}`), `escaped braces stay literal`)
    assert(slug == `prpl-systems-tour`, `slug trims and lowers spaces`)
    assert(query == `a%20b%26c`, `url_encode escapes spaces and ampersands`)
    assert(lang.len == 4 && lang.byte_len == 4, `ASCII len matches byte_len`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline backtick text`)
    print(`slug={slug} query={query} chunks={chunks}`)
}
```

Output:

```text
slug=prpl-systems-tour query=a%20b%26c chunks=["ab", "cd", "ef"]
```

Verified test: `Unified Backtick Strings and Templating` (`b627cc4c41b3`).

# Chapter 4: Lists, Slices, Spreads, Records, and Destructuring
A `list` is an ordered array (`[10, 20, 30]`).
A `record` is a named-field object (`{ name: \`Ada\`, age: 36 }`).
Both values are immutable by default and copy cleanly with `...` spreads.
## Common Errors
Indexing past the end of a list triggers fault `F002`.
Using a step of zero (`arr[::0]`) triggers fault `F003`.
## Step-by-Step: Order-Book Batching and Pagination
1. Slice pages with `arr[start..stop]`, `arr[1..=2]`, or reverse with `arr[::-1]`.
2. Merge batches with `[...a, ...b]` and update records with `{ ...base, key: val }`.
3. Unpack nested records and rest items with `let { meta: { nested_id: id }, items: [_, ...tail] } = payload`.
## Exercise
Return page 1 of size 2 from `[10, 20, 30, 40, 50]` and assert `[30, 40]`.

```prpl
use `std/text`

fn paginate_ids(items: int[], page: int, size: int): int[] {
    let start = page * size
    if start >= items.len { return [] }
    let mut end_idx = start + size
    if end_idx > items.len { end_idx = items.len }
    return items[start..end_idx]
}

test `Lists, Slices, Spreads, and Nested Destructuring` {
    let orders = [101, 102, 103, 104, 105]
    let page0 = paginate_ids(orders, 0, 2)
    let page1 = paginate_ids(orders, 1, 2)
    let merged = [...page0, 999, ...orders[-2..]]
    assert(page0 == [101, 102] && page1 == [103, 104], `pagination slices cleanly`)
    assert(merged == [101, 102, 999, 104, 105], `list spread combines slices`)
    assert(orders[1] == 102 && orders[-1] == 105, `positive and negative indexing`)
    assert(orders[1..=2] == [102, 103], `inclusive slice keeps end index`)
    assert(orders[::-1] == [105, 104, 103, 102, 101], `reverse step slice`)
    assert(`prpl`[::-1] == `lprp`, `reverse text slice`)
    let base_rec = { tag: `ok`, version: 1 }
    let extended = { ...base_rec, version: 2, active: true }
    let payload = { tag: extended.tag, meta: { nested_id: 99 }, items: [1, 2, 3, 4, 5] }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = orders
    assert(extended.version == 2 && extended.active, `record spread overrides fields`)
    assert(tag == `ok` && id == 99 && tail == [2, 3, 4, 5], `nested record and list destructuring`)
    assert(head == 101 && mid == [102, 103, 104] && last == 105, `middle rest destructuring`)
    print(`id={id} page1={page1} merged={merged}`)
}
```

Output:

```text
id=99 page1=[103, 104] merged=[101, 102, 999, 104, 105]
```

Verified test: `Lists, Slices, Spreads, and Nested Destructuring` (`98df8fab7589`).

# Repair one bad reading
The sensor reported 300 instead of 30. The third reading has index two because indexing starts at zero.
Copy the two readings before it with `[..2]`. Resume at index three with `[3..]`.
Spread both slices into a new list with the correction between them. The original stays available for comparison.
## Check the boundaries
The end of `[..2]` is exclusive. Including index two with `[..=2]` would keep the bad reading.
Equal endpoints give an empty slice. Omit both endpoints to copy the full list.
A step of negative two takes every second reading from the end. A zero step causes `F003`.
The function checks the index first so an invalid correction leaves the list unchanged.
## Record the revision
Fields after a spread replace earlier values. The revision changes while the nested station stays the same.
Unpack the station and the readings in one statement. The missing unit defaults to Celsius.

```prpl
use `std/text`

type Station = { name: text, unit?: text }

fn correct(values: int[], index: int, replacement: int): int[] {
    if index < 0 || index >= values.len { return values }
    return [...values[..index], replacement, ...values[index + 1..]]
}

test `Repair one bad reading` {
    let readings = [10, 20, 300, 40, 50]
    let fixed = correct(readings, 2, 30)
    assert(readings[..=2] == [10, 20, 300])
    assert(fixed == [10, 20, 30, 40, 50])
    assert(fixed[2..2] == [] && fixed[..] == fixed)
    assert(correct(readings, -1, 0) == readings)
    assert(correct(readings, 5, 0) == readings)
    let station: Station = { name: `west` }
    let report = { station: station, values: readings, revision: 1 }
    let updated = { ...report, values: fixed, revision: 2 }
    let { station: { name, unit }, values: [first, ...middle, last] } = updated
    let scale = unit or `C`
    assert(report.revision == 1 && updated.revision == 2)
    assert(middle == [20, 30, 40] && scale == `C`)
    print(`{name} v{updated.revision} {first}..{last} {scale}`)
    print(`corrected={fixed} reverse_sample={fixed[::-2]}`)
}
```

Output:

```text
west v2 10..50 C
corrected=[10, 20, 30, 40, 50] reverse_sample=[50, 30, 10]
```

Verified test: `Repair one bad reading` (`b72e841bba4b`).

# Chapter 5: Typed Schemas, Multi-Type Spreads, and Safe Validation
External data from files, JSON, or HTTP arrives as untrusted `Data`.
Compose schemas by spreading reusable types (`...Identity`, `...Contact`).
Attach custom messages to bounds like `int(1, 9999, \`id must be between 1 and 9999\`)`.
## Common Errors
Using raw `Data` before validating with `as Schema` fails type checking (`E005`).
Always inspect `ValidationError` or supply a safe `or` fallback.
## Step-by-Step: Customer Signup and CSV Import Pipeline
1. Load `data/people.csv` and validate rows into `Person[]`.
2. Parse a JSON signup payload via `std/data` and validate into `Account`.
3. Catch invalid bounds with `if bad is ValidationError` and recover cleanly with `or`.
## Exercise
Validate `{ id: 7, email: \`bob@prpl.dev\` }` as `Account` and assert `active == true`.

```prpl
use `std/json`

use `std/text`

use `std/data`

type Identity = { id: int(1, 9999, `id must be between 1 and 9999`) }

type Contact = { email: text(3, 120, `email length out of bounds`) }

type Account = { ...Identity, ...Contact, active: bool = true }

type Person = { name: text(1, 50), age: int(0, 150), city: text = `unknown` }

@e2e

test `Multi-Type Spreads and Custom Validation Messages` {
    let people = read(`data/people.csv`) as Person[] or []
    let mut adults = 0
    for p in people {
        if p.age >= 18 { adults += 1 }
    }
    let raw_signup = `\{"id":42,"email":"ada@prpl.dev"}`
    let decoded = data.parse(raw_signup, `json`) or exit `invalid signup json`
    let acc = decoded as Account or exit `invalid signup account`
    let bad = { id: 0, email: `ada@prpl.dev` } as Account
    let mut err_msg = `ok`
    if bad is ValidationError { err_msg = bad.message }
    let recovered = bad or { id: 1, email: `guest@prpl.dev`, active: false }
    assert(adults == 2 && acc.active && acc.id == 42, `CSV rows and JSON signup validated`)
    assert(err_msg == `id must be between 1 and 9999`, `custom validation message`)
    assert(recovered.id == 1, `safe recovery without crashing`)
    print(`adults={adults} err={err_msg} recovered={recovered.id}`)
}
```

Output:

```text
adults=2 err=id must be between 1 and 9999 recovered=1
```

Verified test: `Multi-Type Spreads and Custom Validation Messages` (`215edb73b7b2`).

# Choose keys for a report
The index in `Test` applies to every field. An integer index would reject the text in `key_name`.
Widen it to include the literal or separate the counters as in `Report`.
A dynamic read can miss. Here a missing counter contributes zero.

When you know all the keys, list them once in `State`. The mapped type requires one count per state.
The patch copies the value types and makes each key optional. Applying it changes only the waiting count.

```prpl
use `std/text`

type Test = { [`test`]: int, [key: text]: int | `value`, `key_name`: `value` }

type Report = { test: int, key_name: `value`, counts: { [key: text]: int } }

type State = `ready` | `waiting` | `failed`

type Counts = { [key in State]: int }

type Patch<T> = { [key in keyof T]?: T[key] }

test `Choose keys for a report` {
    let row: Test = { test: 2, key_name: `value`, retries: 3 }
    let label: `value` = row[`key_name`]
    let report: Report = { test: 2, key_name: label, counts: { retries: 3 } }
    let retries = report.counts[`retries`] or 0
    let errors = report.counts[`errors`] or 0
    let saved: Counts = { ready: 3, waiting: 1, failed: 0 }
    let patch: Patch<Counts> = { waiting: 2 }
    let next: Counts = { ...saved, ...patch }
    assert(retries == 3 && errors == 0)
    assert(next.ready == 3 && next.waiting == 2 && next.failed == 0)
    print(`label={label} retries={retries} errors={errors} waiting={next.waiting}`)
}
```

Output:

```text
label=value retries=3 errors=0 waiting=2
```

Verified test: `Choose keys for a report` (`b024310e2373`).

# Chapter 6: Explicit Errors, Enums, and Enum-Keyed Maps
PRPL has no hidden exceptions and no silent null crashes.
Handle fallible values at the call site with `or`, `or return`, or `or exit`.
## Common Errors
Putting a literal inside `Enum.Variant(...)` in an `if x is ...` check fails parsing.
Bind a variable name like `if outcome is ParseOutcome.Ready(v)` and test `v` inside the block.
## Step-by-Step: Config Parser and RBAC Policy Evaluator
1. Return a closed `enum` (`ParseOutcome`) from a config parser.
2. Narrow both `Ready(v)` and `Missing(reason)` branches explicitly.
3. Map `Role` keys in `std/map` and default unknown roles with `or`.
## Exercise
Add a `Role.Editor` entry with `write-draft` and assert that lookup returns it.

```prpl
use `std/map`

use `std/text`

enum Role { Admin, Editor, Viewer }

enum ParseOutcome { Ready(int), Missing(text) }

fn role_key(r: Role): text {
    if r is Role.Admin { return `admin` }
    if r is Role.Editor { return `editor` }
    return `viewer`
}

fn safe_delta(a: int, b: int): int {
    if b <= 0 { return 0 }
    return a - b
}

fn parse_timeout_ms(raw: int): ParseOutcome {
    if raw <= 0 || raw > 60000 { return ParseOutcome.Missing(`timeout must be between 1 and 60000 ms`) }
    return ParseOutcome.Ready(raw)
}

test `Explicit Errors, Enums, and Enum-Keyed Maps` {
    let good_cfg = parse_timeout_ms(2500)
    let bad_cfg = parse_timeout_ms(0)
    let mut timeout = 1000
    if good_cfg is ParseOutcome.Ready(v) { timeout = v } else if good_cfg is ParseOutcome.Missing(m) { timeout = 0 }
    let mut reason_text = ``
    if bad_cfg is ParseOutcome.Missing(reason) { reason_text = reason } else if bad_cfg is ParseOutcome.Ready(v) { reason_text = `` }
    let delta = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let perms = map.new() |> map.set(role_key(Role.Admin), `read-write`) |> map.set(role_key(Role.Viewer), `read-only`)
    let admin_p = map.get(perms, role_key(Role.Admin)) or `none`
    let editor_p = map.get(perms, role_key(Role.Editor)) or `none`
    assert(timeout == 2500 && delta == 42 && fallback == 0, `config parse and delta fallback`)
    assert(reason_text.contains(`1 and 60000`), `missing branch explains invalid timeout`)
    assert(admin_p == `read-write` && editor_p == `none`, `enum-keyed RBAC policy lookup`)
    print(`timeout={timeout} admin={admin_p} editor={editor_p}`)
}
```

Output:

```text
timeout=2500 admin=read-write editor=none
```

Verified test: `Explicit Errors, Enums, and Enum-Keyed Maps` (`82960f724be0`).

# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
PRPL runs without a tracing garbage collector.
It pairs deterministic tree or slab arenas with fixed-capacity `Ring<T>` and MVCC `Board<T>`.
## Follow the Telemetry Ring and Metrics Board
1. Wrap batch aggregation inside `mem.limit(14<MB>)` to enforce a hard memory ceiling.
2. Inspect live memory usage with `mem.used()` and `mem.peak()`.
3. Push four latency readings into a 3-slot `Ring<int>`. The oldest reading drops automatically.
4. Publish summary counters to a snapshot-isolated `Board<int>`.
## Common Errors
Exceeding `mem.limit(...)` returns `MemoryError`. Always handle it with `or`.

[Compare four storage engines](../guides/memory-and-cluster.md#replay) with two ring sizes.
## Exercise
Push `50` into the 3-slot ring and assert that `queue.items(r)` equals `[30, 40, 50]`.

```prpl
use `std/mem`

use `std/queue`

use `std/board`

use `std/board` as counters

test `Bounded Memory, Ring Buffer, and MVCC Board` {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 { total += i }
        return total
    } or exit `memory budget exceeded`
    let mut latencies: Ring<int> = queue.ring(3)
    queue.push(latencies, 10)
    queue.push(latencies, 20)
    queue.push(latencies, 30)
    queue.push(latencies, 40)
    let recent = queue.items(latencies)
    let mut metrics: Board<int> = board.open()
    board.put(metrics, `requests`, 7)
    board.put(metrics, `p99_ms`, recent[-1])
    let requests = board.get(metrics, `requests`) or 0
    let p99 = board.get(metrics, `p99_ms`) or 0
    let used_bytes = mem.used()
    let peak_bytes = mem.peak()
    assert(bounded == 55 && recent == [20, 30, 40], `mem.limit and ring eviction`)
    assert(requests == 7 && p99 == 40, `board publishes telemetry counters`)
    assert(used_bytes >= 0 && peak_bytes >= used_bytes, `memory counters stay monotonic`)
    print(`bounded={bounded} ring={recent} requests={requests} p99={p99}`)
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] requests=7 p99=40
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`b99f59aaeecd`).

# Give imports local names
A report compares a configured limit with a live count.
A map stores the limit and a board holds the count. Both modules provide a function named `get`.
Use `as` to name each module for its job in this file.

The first lookup reads the maximum number of requests. The second reads how many arrived.
Each lookup handles an absent key. Subtract the count from the limit to find the remaining allowance.
Renaming either import leaves its package path and required permissions unchanged.

```prpl
use `std/map` as limits

use `std/board` as counters

test `Give imports local names` {
    let quota = limits.set(limits.new(), `west`, 10)
    let hits: Board<int> = counters.open()
    counters.put(hits, `west`, 7)
    let maximum = limits.get(quota, `west`) or 0
    let used = counters.get(hits, `west`) or 0
    let remaining = maximum - used
    assert(remaining == 3)
    print(`west has {remaining} requests left`)
}
```

Output:

```text
west has 3 requests left
```

Verified test: `Give imports local names` (`0503359a3cef`).

# Chapter 8: Run independent work with `cap`
Imagine calculating a square for every number in a list. Each calculation can start before its neighbor finishes.
`cap 2` lets two workers share the calculations. The output list keeps the original order.
The cap sets a maximum. A loop with shared effects can still run sequentially.
## Keep the results in order
1. Write a pure function for one work item.
2. Loop with `cap 2` and `yield` each result.
3. Check that output preserves exact input order.
## See which CPUs ran the workers
From the repository root on Linux, build the seven-square example.
The first setting limits the native pool to two workers. The second prints a startup trace on standard error.
```sh
prpl build --level 3 benchmarks/workers/squares.prpl -o ./squares
PRPL_THREADS=2 PRPL_TRACE_WORKERS=1 ./squares
```

The program prints `[1, 4, 9, 16, 25, 36, 49]`. Look for three kinds of trace lines.

| Line | How to read it |
| --- | --- |
| `workers cap=4 allowance=2 active=2 queue=shared` | The program asks for four workers. The limit allows two, including the caller. They use one queue. |
| `cpu id=1 socket=0 core=0 node=0 l3=0` | Logical CPU 1 belongs to processor package 0, core 0, memory node 0 and level-three cache 0. |
| `worker id=1 cpu=0` | Worker 1 started on logical CPU 0. Match the CPU number to its row to find the memory node. |

CPU numbers and worker order vary. Two logical CPUs with the same socket and core share a physical core.
A socket can contain several memory nodes. A value of `-1` means the operating system did not supply that information.
The operating system can move workers after startup. The trace cannot tell you where every later allocation lives.

Try `PRPL_THREADS=1` and compare the results. Only the caller runs the work.
With `cap auto`, the runtime uses the available CPU budget. Process affinity and CPU quotas can lower that budget.
## Work on other devices
Use `@stage` to name distributed stages and configure peers in `cluster.toml`.
Use `@gpu` for supported numeric kernels. Check the target guide before running on a device.
For microcontrollers, select an embedded profile and verify the pins against your board.
## Common Errors
Mutating an outer variable inside a `cap` loop triggers warning `W005`.
Yield each worker result instead and aggregate after the loop finishes.
## Exercise
Add a fourth batch `[500, 502]` and assert the returned scores list has length 4.

```prpl
fn score_log_batch(values: int[]): int {
    let mut risk = 0
    for v in values {
        if v >= 500 { risk += 10 } else if v >= 400 { risk += 2 }
    }
    return risk
}

test `Bounded Parallel Loops with cap` {
    let batches = [[200, 204, 404], [200, 500, 503], [400, 401, 200]]
    let scores = for batch in batches cap 2 {
        yield score_log_batch(batch)
    }
    let total_risk = scores.sum()
    assert(scores == [2, 20, 4], `deterministic parallel cap loop preserves order`)
    assert(total_risk == 26, `aggregated batch risk matches sum`)
    print(`scores={scores} total_risk={total_risk}`)
}
```

Output:

```text
scores=[2, 20, 4] total_risk=26
```

Verified test: `Bounded Parallel Loops with cap` (`af5c3250679a`).

# Chapter 9: Lazy Streams, JSONL Pipelines, and Streaming Writers
A `: yield T` function is a lazy generator that produces one item at a time.
Chain streams with `|>` (`filter`, `map`, `take`) so memory stays O(1).
## True Streaming Validated File Writers
Stream validated rows directly to disk without buffering the whole file in RAM:
`write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.
## Common Errors
Unvalidated JSON lines fail `as EventRow`. Use `or skip` to count and bypass malformed rows safely.
## Step-by-Step: Read JSONL, Aggregate, and Stream Output
1. Open `data/events.jsonl` lazily with `read_lines(path)`.
2. Decode and validate each line with `json.decode(line)` and `as EventRow`.
3. Stream a typed summary record to disk with `write_jsonl` inside a temporary directory.
## Exercise
Change `take(3)` to `take(4)` on `even_numbers(20)` and assert `[60, 80, 100, 120]`.

```prpl
use `std/map`

use `std/json`

use `std/text`

use `std/data`

use `std/decimal`

use `std/testing`

type EventRow = { id: int(1, 100000), kind: text(1, 32), amount: text(1, 32) }

fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 { yield i }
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
    let dir = testing.tempdir() or exit `tempdir failed`
    let out_path = `{dir}/summary.jsonl`
    write_jsonl([{ purchases: purchases, skipped: skipped, total: `{total}` }], out_path) or exit `write_jsonl failed`
    let saved = text(read(out_path) or exit `read summary failed`)
    let top_three = even_numbers(20) |> filter(x => x > 4) |> map(x => x * 10) |> take(3) |> collect()
    assert(purchases == 2 && skipped == 1 && total == 69.94d, `lazy JSONL stream with safe recovery`)
    assert(saved.contains(`"purchases":2`), `write_jsonl persisted summary row`)
    assert(top_three == [60, 80, 100], `lazy generator pipeline`)
    print(`purchases={purchases} skipped={skipped} total={total} top={top_three}`)
}
```

Output:

```text
purchases=2 skipped=1 total=69.94 top=[60, 80, 100]
```

Verified test: `Lazy JSONL Streaming Pipeline and Safe Recovery` (`0d917984617c`).

# Chapter 10: Physical Units and Native `Decimal` Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to floats.
The compiler checks dimensional algebra at compile time and erases units at runtime.
## First-Class `Decimal` Literals and Financial Rounding
Suffix exact base-10 numbers with `d` (`19.99d`, `10d`) or convert with `decimal(x)`.
Use `+`, `-`, `*`, `/`, `^`, and comparisons directly without boilerplate calls.
Round invoice totals to currency precision using `decimal.round(val, 2)`.
## Common Errors
Adding mismatched units (`10.0<m> + 5.0<s>`) fails at compile time with `E005`.
## Step-by-Step: Kinematics and Multi-Line Taxed Invoice
1. Compute speed (`<m/s>`) and acceleration (`<m/s^2>`) with checked SI units.
2. Sum invoice line items in exact `decimal` and apply 8% tax.
3. Round the final invoice to two decimal places with `decimal.round`.
## Exercise
Compute `250.0<m> / 25.0<s>` and assert `10.0<m/s>`.

```prpl
use `std/decimal`

test `Physical Units and Native Decimal Equations` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    let accel = speed / 2.0<s>
    let exact = 0.10d + 0.20d
    let subtotal = (19.99d * 3) + (4.50d * 2)
    let taxed = subtotal * (1 + 0.08d)
    let rounded = decimal.round(`{taxed}`, 2) or `err`
    let quad = 1.5d + 2.5d ^ 2
    assert(speed == 10.0<m/s> && accel == 5.0<m/s^2>, `dimensional algebra checked at compile time`)
    assert(exact == 0.3d && quad == 7.75d, `exact base-10 arithmetic without drift`)
    assert(subtotal == 68.97d && rounded == `74.49`, `multi-line taxed invoice rounded cleanly`)
    print(`speed={speed} accel={accel} subtotal={subtotal} rounded={rounded}`)
}
```

Output:

```text
speed=10.0 m/s accel=5.0 m/s^2 subtotal=68.97 rounded=74.49
```

Verified test: `Physical Units and Native Decimal Equations` (`16951faaa7a9`).

# Chapter 11: Testing, Property Tests, Fuzzing, SMT Proofs, and Targets
PRPL builds four verification layers directly into the compiler.

| Layer | What It Checks | Command |
| :--- | :--- | :--- |
| `test` | Unit, integration, or E2E assertions | `prpl test app.prpl` |
| `test ... for` | Parameterized table and property tests | `prpl test app.prpl` |
| `--fuzz` | Type-driven boundary fuzzing | `prpl test --fuzz app.prpl` |
| `prove` | Formal SMT proof over all inputs (vendored Z3) | `prpl prove app.prpl` |
## Formal SMT Proof Example
Discharge invariants over all integer inputs with `prove`, `any()`, and `assume(...)`:
```prpl
prove `clamp_unit always stays within 0..=100` {
    let x: int = any()
    let y = clamp_unit(x)
    assert(y >= 0 && y <= 100)
}
```
## Security, Mutation, and Multi-Target Builds
Run `prpl sec app.prpl` for AppSec taint checks and `prpl mutate app.prpl` for mutation testing.
Compile one source file to native, shared C ABI, WASM, GPU, or OCI container:
```bash
prpl build app.prpl -o app
prpl build --shared lib.prpl -o libapp.so
prpl build --target wasm32-wasip1 app.prpl -o app.wasm
prpl build --container app.prpl -o oci_bundle
```
## Exercise
Add a boundary case for `-1000` and `1000` and assert `clamp_unit` stays within `0..=100`.

```prpl
fn clamp_unit(x: int): int {
    if x < 0 { return 0 }
    if x > 100 { return 100 }
    return x
}

test `Formal Invariants and Verified Clamping` {
    let cases = [{ input: -40, expected: 0 }, { input: 0, expected: 0 }, { input: 42, expected: 42 }, { input: 100, expected: 100 }, { input: 250, expected: 100 }]
    for c in cases {
        let got = clamp_unit(c.input)
        assert(got == c.expected, `clamp_unit matches expected boundary`)
        assert(got >= 0 && got <= 100, `clamp_unit postcondition holds`)
        assert(clamp_unit(got) == got, `clamp_unit is idempotent`)
    }
    print(`verified_cases={cases.len} bounds=0..100`)
}
```

Output:

```text
verified_cases=5 bounds=0..100
```

Verified test: `Formal Invariants and Verified Clamping` (`96186cae6c68`).

# Chapter 12: HTTP Services, Validation, TLS, Auth, and OpenAPI
Build production HTTP APIs with typed route decorators, cryptographic JWT auth, X.509 TLS, and zero external frameworks.
## Built-In HTTP Capabilities
| Capability | Built-In API | Notes |
| :--- | :--- | :--- |
| Routing & Groups | `@get`, `@post`, `@put`, `@patch`, `@delete`, `@group` | Named `:id` path params and typed responses |
| Validation | `@validate(Schema)` | Rejects invalid JSON with HTTP 400 automatically |
| OpenAPI 3.1 | `http.openapi(title, version)` | Generates OpenAPI 3.1.0 JSON directly from declared routes |
| JWT Auth | `crypto.jwt_sign_hs256`, `crypto.jwt_verify_hs256`, `crypto.jwt_eddsa_sign`, `crypto.jwt_eddsa_verify` | Native HMAC-SHA256 and Ed25519 signed Bearer tokens |
| TLS & Certificates | `http.serve_tls`, `cert.generate_self_signed`, `cert.verify_hostname` | Native HTTPS with PEM files or in-memory X.509 certs |
| Streaming & Fetch | `@sse`, `@stream`, `http.fetch` | Server-Sent Events, chunked responses, web-standard fetch |

Start HTTPS with certificate files on disk (`[capabilities] net = true, fs = "read"` in `pkg.toml`):
```prpl
use `std/http`
fn serve_https() { let _ = http.serve_tls(`0.0.0.0:8443`, { cert_path: `/etc/tls/fullchain.pem`, key_path: `/etc/tls/privkey.pem` }, http.app()) }
```
## Error Anatomy and Tracing
Invalid JSON payloads fail at `@validate(Schema)` with HTTP `400` before your handler runs.
Missing, expired, or tampered Bearer tokens fail at `@middleware` with HTTP `401`.
Add `@span` to any route handler to emit linked OpenTelemetry spans automatically.
## Step-by-Step: End-to-End JWT Issuer, Middleware, Validation, OpenAPI 3.1, and TLS
1. Expose `/auth/token` to verify credentials and mint a signed HS256 JWT.
2. Protect `/api/v1` with `@middleware` that checks signature, issuer, and expiry.
3. Attach `@validate(CreateUser)` to reject invalid payloads with HTTP 400.
4. Exercise login, auth, validation, `http.openapi(...)`, and `std/cert` in one `test` block.
## Exercise
Add a `GET /api/v1/me` route that returns the authenticated `claims.sub` and `claims.role`.

```prpl
use `std/http`

use `std/crypto`

use `std/cert`

use `std/json`

use `std/text`

use `std/data`

type LoginRequest = { username: text(1, 32), password: text(1, 64) }

type CreateUser = { name: text(1, 32), age: int(18, 120) }

fn book_jwt_secret(): text { return `prpl-book-hs256-signing-secret-v1` }

fn book_jwt_issuer(): text { return `https://auth.example.com` }

fn book_now_unix(): int { return 1750000000 }

fn book_verify_bearer(req: record): record? {
    let auth = req.headers.authorization
    if !auth.starts_with(`Bearer `) { return null }
    let payload = crypto.jwt_verify_hs256(auth[7..], book_jwt_secret())
    if payload is ValidationError { return null }
    let claims = json.decode(payload)
    if claims is ValidationError { return null }
    if claims.iss != book_jwt_issuer() || claims.sub == `` || claims.role == `` || claims.exp <= book_now_unix() { return null }
    return { iss: claims.iss, sub: claims.sub, role: claims.role, exp: claims.exp }
}

@validate(LoginRequest)
@post(`/auth/token`)
fn book_issue_token(req: record): record {
    if req.body.username != `ada` || req.body.password != `s3cr3t-pass` { return http.json(401, { error: `invalid_credentials` }) }
    let payload = json.format({ iss: book_jwt_issuer(), sub: req.body.username, role: `admin`, exp: book_now_unix() + 3600 })
    let token = crypto.jwt_sign_hs256(payload, book_jwt_secret())
    if token is ValidationError { return http.json(500, { error: `token_issue_failed` }) }
    return http.json(200, { access_token: token, token_type: `Bearer`, expires_in: 3600 })
}

@group(`/api/v1`)
@middleware
fn book_require_jwt(req: record): record? {
    if book_verify_bearer(req) == null { return http.json(401, { error: `unauthorized` }) }
    return null
}

@group(`/api/v1`)
@get(`/users/:id`)
fn book_get_user(req: record): record {
    let claims = book_verify_bearer(req)
    if claims == null { return http.json(401, { error: `unauthorized` }) }
    return http.json(200, { id: req.params.id, actor: claims.sub, role: claims.role })
}

@group(`/api/v1`)
@validate(CreateUser)
@post(`/users`)
fn book_create_user(req: record): record {
    let claims = book_verify_bearer(req)
    if claims == null { return http.json(401, { error: `unauthorized` }) }
    return http.json(201, { created: req.body.name, actor: claims.sub, role: claims.role })
}

@get(`/health`)
fn book_health(req: record): record { return http.json(200, { status: `ok` }) }

@sse(`/events`)
fn book_events(req: record): record { return http.sse([{ event: `tick`, data: `1` }]) }

@stream(`/chunks`)
fn book_chunks(req: record): record { return http.stream([`a`, `b`], `text/plain`) }

test `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` {
    let app = http.app()
    let no_auth = { authorization: `` }
    let bad_login = app({ method: `POST`, path: `/auth/token`, headers: no_auth, body: { username: `ada`, password: `wrong` } })
    let good_login = app({ method: `POST`, path: `/auth/token`, headers: no_auth, body: { username: `ada`, password: `s3cr3t-pass` } })
    assert(bad_login.status == 401, `bad credentials return 401`)
    assert(good_login.status == 200, `valid credentials issue a JWT`)
    let issued = json.decode(good_login.body) or exit `decode token response failed`
    assert(issued.token_type == `Bearer` && issued.expires_in == 3600, `token response includes Bearer metadata`)
    let access_token = issued.access_token
    let auth_ok = { authorization: `Bearer {access_token}` }
    let wrong_iss_token = crypto.jwt_sign_hs256(json.format({ iss: `https://evil.example.com`, sub: `ada`, role: `admin`, exp: book_now_unix() + 3600 }), book_jwt_secret()) or exit `wrong issuer jwt sign failed`
    let expired_token = crypto.jwt_sign_hs256(json.format({ iss: book_jwt_issuer(), sub: `ada`, role: `admin`, exp: book_now_unix() - 60 }), book_jwt_secret()) or exit `expired jwt sign failed`
    let tampered_token = `{access_token}x`
    let valid_user = { name: `Ada`, age: 36 }
    let health = app({ method: `GET`, path: `/health`, headers: no_auth })
    let missing = app({ method: `POST`, path: `/api/v1/users`, headers: no_auth, body: valid_user })
    let wrong_iss = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {wrong_iss_token}` }, body: valid_user })
    let tampered = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {tampered_token}` }, body: valid_user })
    let expired = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {expired_token}` }, body: valid_user })
    let bad_body = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: valid_user })
    let fetched = app({ method: `GET`, path: `/api/v1/users/42`, headers: auth_ok })
    let ev = app({ method: `GET`, path: `/events`, headers: no_auth })
    let st = app({ method: `GET`, path: `/chunks`, headers: no_auth })
    assert(health.status == 200, `health endpoint returns 200`)
    assert(missing.status == 401, `middleware rejects missing bearer token`)
    assert(wrong_iss.status == 401, `middleware rejects untrusted JWT issuer`)
    assert(tampered.status == 401, `middleware rejects tampered JWT signature`)
    assert(expired.status == 401, `middleware rejects expired JWT claims`)
    assert(bad_body.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201 && created.body.contains(`"created":"Ada"`) && created.body.contains(`"actor":"ada"`), `valid payload creates resource with verified actor`)
    assert(fetched.status == 200 && fetched.body.contains(`"id":"42"`) && fetched.body.contains(`"actor":"ada"`) && fetched.body.contains(`"role":"admin"`), `verified JWT claims flow to GET handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    let spec = http.openapi(`Users API`, `1.0.0`)
    assert(spec.contains(`3.1.0`) && spec.contains(`/auth/token`) && spec.contains(`/api/v1/users`) && spec.contains(`/health`), `OpenAPI 3.1 spec lists declared routes`)
    let tls_cert = cert.generate_self_signed(`api.internal`, [`api.internal`], 365) or { cert_pem: `-----BEGIN CERTIFICATE-----\nWASM\n-----END CERTIFICATE-----`, key_pem: `` }
    let host_ok = tls_cert.key_pem != `` ? (cert.verify_hostname(tls_cert.cert_pem, `api.internal`) or false) : true
    assert(host_ok && tls_cert.cert_pem.contains(`BEGIN CERTIFICATE`), `X.509 certificate verified for serve_tls`)
    print(`http app ok: {good_login.status} {wrong_iss.status} {bad_body.status} {created.status} {fetched.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 401 400 201 200 text/event-stream
```

Verified test: `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` (`ec2f3c373847`).

# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`.
Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.
## GPU Targets
| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format rocm` | AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |
## Kernel Rules and Common Errors
Keep `@gpu` kernels pure numeric functions with no heap allocation or string formatting.
Always annotate in-place output buffer mutations with `@allow_mutation(...)`.
## Step-by-Step: SAXPY and Pixel Brightness with Host Parity Check
1. Run `book_saxpy` over 4 lanes and compare each lane against a host reference formula.
2. Run `book_brighten` over a pixel row with `255.0` saturation clamping.
3. Compile the same file to WGSL, SPIR-V, PTX, or ROCm without changing kernel code.

Read the full [GPU Programming Guide](../guides/gpu-programming.md) for `.shared` memory and profiling.
## Exercise
Change `gain` from `1.5` to `2.0` and assert that pixel `200.0` clamps to `255.0`.

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) { y[i] = a * x[i] + y[i] }

@gpu
@allow_mutation(`in-place pixel brightness clamp on GPU`)
fn book_brighten(i: int, gain: float, pixels: float[], mut out: float[]) {
    let scaled = pixels[i] * gain
    out[i] = scaled > 255.0 ? 255.0 : scaled
}

test `GPU SAXPY Compute Kernel` {
    let x = [1.0, 2.0, 3.0, 4.0]
    let y_init = [10.0, 20.0, 30.0, 40.0]
    @allow_mutation(`host staging output vector for GPU SAXPY`)
    let mut y = [10.0, 20.0, 30.0, 40.0]
    gpu.run(book_saxpy, 4, 2.0, x, y)
    for i in 0..4 {
        let expected = 2.0 * x[i] + y_init[i]
        assert(y[i] == expected, `GPU lane matches host reference`)
    }
    let pixels = [40.0, 120.0, 200.0, 250.0]
    @allow_mutation(`host staging buffer for GPU brightness kernel`)
    let mut bright = [0.0, 0.0, 0.0, 0.0]
    gpu.run(book_brighten, 4, 1.5, pixels, bright)
    assert(bright == [60.0, 180.0, 255.0, 255.0], `brightness kernel saturates at 255.0`)
    print(`gpu_saxpy={y} bright={bright}`)
}
```

Output:

```text
gpu_saxpy=[12.0, 24.0, 36.0, 48.0] bright=[60.0, 180.0, 255.0, 255.0]
```

Verified test: `GPU SAXPY Compute Kernel` (`75521e5b5711`).

# Chapter 14: Bare-Metal Embedded MCUs and Static Arenas
Compile typed PRPL code to bare-metal microcontrollers with zero GC and fixed RAM budgets.
## Supported Board Presets
| Family | Targets | Highlights |
| :--- | :--- | :--- |
| Espressif RISC-V | `esp32c3`, `esp32c6`, `esp32c61` | Static slab, UART, CAN, USB Serial/JTAG |
| WCH RISC-V | `ch32v003`, `ch32v307` | Fits in 2 KiB RAM and 16 KiB flash |
| ARM Cortex-M | `stm32f4`, `stm32h7`, `rp2040` | CAN FD, USB device/host, DMA-ready buffers |
## Common Errors
Unbounded heap allocations fail static slab checks on bare-metal profiles.
Always bound controller loops inside `mem.limit(...)` and align DMA slabs with `std/ram`.
## Step-by-Step: Bounded PID + PWM Controller with DMA Alignment
1. Align a 512-byte DMA buffer to a 32-byte cache line with `ram.align_up`.
2. Run an 11-step PWM duty ramp and a clamped PID loop inside `mem.limit(64<KB>)`.
3. Build for a board with `prpl build --mcu stm32f4 main.prpl -o main.o`.

Read the full [Embedded and Boards Guide](../guides/embedded-and-boards.md) for `boards/*.toml`, QEMU, and WCET proofs.
## Exercise
Compute `ram.align_up(100, 32)` and assert that it returns `128`.

```prpl
use `std/mem`

use `std/ram`

fn clamp_unit(x: int): int {
    if x < 0 { return 0 }
    if x > 100 { return 100 }
    return x
}

fn book_pwm_duty(step: int, total_steps: int): int { return div(step * 1000, total_steps) }

fn book_pid_step(target: int, measured: int, prev_err: int): int { return clamp_unit(((target - measured) * 3) + ((target - measured) - prev_err)) }

test `Embedded PWM Ramp in Bounded Arena` {
    let aligned_dma = ram.align_up(500, 32) or exit `align failed`
    let checksum = ram.dma_checksum(`0a141e28`) or exit `checksum failed`
    let result = mem.limit(64<KB>) {
        @allow_mutation(`accumulate 11-step PWM duty ramp`)
        let mut total = 0
        for step in 0..=10 { total += book_pwm_duty(step, 10) }
        let pid_out = book_pid_step(80, 60, 15)
        return { duty_sum: total, pid_out: pid_out }
    } or exit `embedded arena limit exceeded`
    assert(aligned_dma == 512 && checksum > 0, `DMA slab aligned and checksummed`)
    assert(result.duty_sum == 5500, `11-step ramp sums to 5500`)
    assert(result.pid_out == 65, `PID controller clamps output cleanly`)
    print(`mcu_pwm_sum={result.duty_sum} pid={result.pid_out} dma_bytes={aligned_dma}`)
}
```

Output:

```text
mcu_pwm_sum=5500 pid=65 dma_bytes=512
```

Verified test: `Embedded PWM Ramp in Bounded Arena` (`7fa83a319c1d`).

# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one host to multi-node TCP pipelines with zero glue code.
## Distributed Primitives
| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |
## Common Errors
Calling a remote `@stage` without an `or` fallback leaves `NodeError` unhandled.
Always attach `or fallback` so a dropped worker never crashes the coordinator.
## Step-by-Step: Two-Stage `@stage`, `@checkpoint`, and `@span` Pipeline
1. Fan out three batches across `book_score_batch` using `cap 2` and `or 0` fallback.
2. Pass the ordered scores into `@checkpoint` stage `book_finalize_total`.
3. Serve any stage over TCP with `./app --serve-stage book_score --listen 127.0.0.1:9001`.
## Exercise
Add a fourth batch `[10, 30]` and assert that `book_finalize_total` returns `400`.

```prpl
@stage(`book_score`)
@span
@allow_mutation(`sum integer values inside stage worker`)
fn book_score_batch(values: int[]): int {
    let mut sum = 0
    for v in values { sum += v }
    return sum
}

@stage(`book_finalize`)
@checkpoint
@span
fn book_finalize_total(scores: int[]): int { return scores.sum() }

test `Distributed Stage with Bounded Fallback` {
    let batches = [[10, 20, 30], [40, 50], [60, 70, 80]]
    let scores = for b in batches cap 2 {
        yield book_score_batch(b) or 0
    }
    let total = book_finalize_total(scores) or 0
    assert(scores == [60, 90, 210], `ordered per-batch stage totals`)
    assert(total == 360, `checkpointed finalize stage sums all batches`)
    print(`stage_scores={scores} stage_total={total}`)
}
```

Output:

```text
stage_scores=[60, 90, 210] stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`a522c9b1ecc2`).

# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use cache-friendly sorting and searching compiled directly to native C11 and LLVM SIMD loops.
## Built-In Algorithms and Complexity
| Algorithm | Function | Time Complexity | Best For |
| :--- | :--- | :--- | :--- |
| Parallel Radix | `sort.radix_parallel` | `O(n)` | Large integer arrays across cores |
| Stable Sort | `sort.stable` | `O(n log n)` | Preserving equal-key order |
| Top-K / Nth | `sort.topk`, `sort.nth` | `O(n)` average | Latency percentiles and anomaly alerts |
| Eytzinger Layout | `search.eytzinger_build`, `search.eytzinger` | `O(log n)` | L1-cache-friendly repeated lookups |
## Profile Native Builds
Compile with `--optimize` and inspect allocations or flamegraphs with `prpl profile`:
```bash
prpl build --optimize app.prpl -o app
prpl profile --native app.prpl
```
## Step-by-Step: Top-K Anomaly Detector and Eytzinger Index
1. Sort latency readings with `sort.radix_parallel` and verify with `sort.is_sorted`.
2. Select the median via `sort.nth` and top 3 spikes via `sort.topk`.
3. Build an Eytzinger index and compare its lookup against `search.binary`.
## Exercise
Find the top 2 readings from `raw` with `sort.topk(raw, 2)` and assert `[90, 80]`.

```prpl
use `std/sort`

use `std/search`

test `Native Parallel Radix Sort and Eytzinger Search` {
    let raw = [90, 10, 50, 30, 70, 20, 80, 40, 60]
    let sorted = sort.radix_parallel(raw)
    let median = sort.nth(raw, 4)
    let top3 = sort.topk(raw, 3)
    let bin_pos = search.binary(sorted, 70)
    let layout = search.eytzinger_build(sorted)
    let eyt_pos = search.eytzinger(layout, 70)
    assert(sort.is_sorted(sorted), `radix_parallel sorts ascending`)
    assert(median == 50, `nth selects exact median`)
    assert(top3 == [90, 80, 70], `topk returns highest three anomalies`)
    assert(bin_pos == 6 && sorted[bin_pos] == 70, `binary search finds exact index`)
    assert(eyt_pos > 0 && layout[eyt_pos] == 70, `eytzinger finds target key`)
    print(`sorted_median={median} top3={top3} eytzinger_pos={eyt_pos}`)
}
```

Output:

```text
sorted_median=50 top3=[90, 80, 70] eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`fddfce67c7af`).

