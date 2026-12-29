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

Verified test: `Repair one bad reading` (`be8f4ac3d89c`).

# Chapter 5: Typed Schemas, Multi-Type Spreads, and Safe Validation
External input from files or HTTP arrives as untrusted `Data`.
Compose schemas by spreading multiple types (`...Identity`, `...Contact`).
Attach custom error messages to range bounds like `int(1, 9999, \`id out of bounds\`)`.

## Step-by-Step: Validate and Recover Safely
1. Compose a record schema from reusable types with `...TypeA` and `...TypeB`.
2. Validate untrusted input with `value as Schema`.
3. Recover cleanly with `or fallback` or `if res is ValidationError`.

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

# Choose keys for a report
The index in `Test` applies to every field. An integer index would reject the text in `key_name`.
Widen it to include the literal or separate the counters as in `Report`.
A dynamic read can miss. Here a missing counter contributes zero.

When you know all the keys, list them once in `State`. The mapped type requires one count per state.
The patch copies the value types and makes each key optional. Applying it changes only the waiting count.

```prpl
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

Verified test: `Choose keys for a report` (`a3280f725127`).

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
    } else if outcome is ParseOutcome.Missing(reason) {
        assert(reason.len > 0, `missing values carry an explanation`)
        extracted = fallback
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

Verified test: `Explicit Errors, Enums, and Enum-Keyed Maps` (`363b4c4734d8`).

# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
Keep three recent readings and a separate counter. Which values survive the fourth write?
A ring has a fixed number of positions. A board associates a value with a name.

## Follow the writes
1. Add the integers from one through ten. The sum is 55.
2. Push 10, 20 and 30 into the ring. All three positions are full.
3. Push 40. It replaces 10. Reading from oldest to newest now gives 20, 30 and 40.
4. Store 7 under `hits` on the board. The ring still contains the same three readings.

## Limit the calculation
`mem.limit` sets a budget for managed storage inside the block. The example uses 14 MB.
The fallback ends the program if the calculation exceeds that budget.
The ring and board are created after the block. They have separate lifetimes.

[Compare four storage engines](../guides/memory-and-cluster.md#replay) with two ring sizes.
Follow the copy of the first reading on the board after it leaves the ring.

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
    let quad = 1.5d + 2.5d ^ 2
    assert(speed == 10.0<m/s>, `meters divided by seconds equals m/s`)
    assert(exact == 0.3d && invoice == 64.7676d && quad == 7.75d, `exact base-10 math`)
    print(`speed={speed} exact={exact} invoice={invoice} quad={quad}`)
}
```

Output:

```text
speed=10.0 m/s exact=0.30 invoice=64.7676 quad=7.75
```

Verified test: `Physical Units and Native Decimal Equations` (`7c511cbe9370`).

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

## Deploying HTTPS with `http.serve_tls`, `std/cert`, and `pkg.toml`
Grant network and read-only certificate access in `pkg.toml`:

```toml
[capabilities]
net = true
fs = "read"
```

Start the HTTPS server with certificate files on disk (or pass `cert_pem` and `key_pem` from `cert.generate_self_signed` for local TLS):

```prpl
use `std/cert`
use `std/http`

fn serve_https() {
    let _ = http.serve_tls(
        `0.0.0.0:8443`,
        { cert_path: `/etc/tls/fullchain.pem`, key_path: `/etc/tls/privkey.pem` },
        http.app(),
    )
}
```

## Step-by-Step: End-to-End JWT Issuer, Middleware, Validation, OpenAPI 3.1, and TLS
1. Expose `/auth/token` to verify credentials and mint a signed HS256 JWT with `iss`, `sub`, `role`, and `exp`.
2. Protect `/api/v1` with `@middleware` that verifies the Bearer signature, checks the expected `iss`, and rejects expired tokens.
3. Attach `@validate(CreateUser)` to reject invalid payloads with HTTP 400 before the handler runs.
4. Exercise the full login, auth, validation, `http.openapi(...)`, and `std/cert` flow inside one `test` block.

```prpl
use `std/http`

use `std/crypto`

use `std/cert`

use `std/json`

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
    if claims.iss != book_jwt_issuer() || claims.sub == `` || claims.role == `` || claims.exp <= book_now_unix() {
        return null
    }
    return { iss: claims.iss, sub: claims.sub, role: claims.role, exp: claims.exp }
}

@validate(LoginRequest)
@post(`/auth/token`)
fn book_issue_token(req: record): record {
    if req.body.username != `ada` || req.body.password != `s3cr3t-pass` {
        return http.json(401, { error: `invalid_credentials` })
    }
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

    let wrong_iss_token = crypto.jwt_sign_hs256(
        json.format({ iss: `https://evil.example.com`, sub: `ada`, role: `admin`, exp: book_now_unix() + 3600 }),
        book_jwt_secret(),
    ) or exit `wrong issuer jwt sign failed`
    let expired_token = crypto.jwt_sign_hs256(
        json.format({ iss: book_jwt_issuer(), sub: `ada`, role: `admin`, exp: book_now_unix() - 60 }),
        book_jwt_secret(),
    ) or exit `expired jwt sign failed`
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

    let tls_cert = cert.generate_self_signed(`api.internal`, [`api.internal`], 365) or exit `cert generation failed`
    let host_ok = cert.verify_hostname(tls_cert.cert_pem, `api.internal`) or exit `hostname verification failed`
    assert(host_ok && tls_cert.cert_pem.contains(`BEGIN CERTIFICATE`), `X.509 certificate verified for serve_tls`)

    print(`http app ok: {good_login.status} {wrong_iss.status} {bad_body.status} {created.status} {fetched.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 401 400 201 200 text/event-stream
```

Verified test: `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` (`35fa115dd32d`).

# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`. Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.

## GPU Targets

| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format rocm` | AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |

## Step-by-Step: Run a SAXPY Kernel
1. Mark a typed function with `@gpu` and an explicit `@allow_mutation` reason.
2. Call `gpu.run(kernel, count, ...)` to execute the same math on host or GPU.
3. Compile the same file to SPIR-V, PTX, ROCm, or WGSL without rewriting code.

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) {
    y[i] = a * x[i] + y[i]
}

test `GPU SAXPY Compute Kernel` {
    let x = [1.0, 2.0, 3.0, 4.0]
    @allow_mutation(`host staging output vector for GPU SAXPY`)
    let mut y = [10.0, 20.0, 30.0, 40.0]
    gpu.run(book_saxpy, 4, 2.0, x, y)
    assert(y[0] == 12.0 && y[3] == 48.0, `SAXPY updates every lane`)
    print(`gpu_saxpy={y}`)
}
```

Output:

```text
gpu_saxpy=[12.0, 24.0, 36.0, 48.0]
```

Verified test: `GPU SAXPY Compute Kernel` (`39d37bfdb2a8`).

# Chapter 14: Bare-Metal Embedded MCUs and Static Arenas
Compile the same typed PRPL code to bare-metal microcontrollers with zero garbage collection and fixed RAM budgets.

## Supported Board Presets

| Family | Targets | Highlights |
| :--- | :--- | :--- |
| Espressif RISC-V | `esp32c3`, `esp32c6`, `esp32c61` | Static slab, UART, CAN, USB Serial/JTAG |
| WCH RISC-V | `ch32v003`, `ch32v307` | Fits in 2 KiB RAM and 16 KiB flash |
| ARM Cortex-M | `stm32f4`, `stm32h7`, `rp2040` | CAN FD, USB device/host, DMA-ready buffers |

## Step-by-Step: Bound RAM for a Microcontroller
1. Wrap controller logic in `mem.limit(...)` to forbid unbounded heap growth.
2. Test the exact integer math in the VM or host binary first.
3. Build a board object with `prpl build --mcu stm32f4 main.prpl -o main.o`.

```prpl
use `std/mem`

fn book_pwm_duty(step: int, total_steps: int): int {
    return div(step * 1000, total_steps)
}

test `Embedded PWM Ramp in Bounded Arena` {
    let duty_sum = mem.limit(64<KB>) {
        @allow_mutation(`accumulate 11-step PWM duty ramp`)
        let mut total = 0
        for step in 0..=10 {
            total += book_pwm_duty(step, 10)
        }
        return total
    } or exit `embedded arena limit exceeded`
    assert(duty_sum == 5500, `11-step ramp sums to 5500`)
    print(`mcu_pwm_sum={duty_sum}`)
}
```

Output:

```text
mcu_pwm_sum=5500
```

Verified test: `Embedded PWM Ramp in Bounded Arena` (`884479a48262`).

# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one machine to multi-node TCP pipelines without changing business logic.

## Distributed Primitives

| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |

## Step-by-Step: Combine Bounded `cap` and `@stage`
1. Annotate remote work with `@stage` and handle failures with `or`.
2. Run independent batches in parallel using `cap`.
3. Serve any stage over TCP with `./app --serve-stage name --listen 127.0.0.1:9001`.

```prpl
@stage(`book_score`)
@allow_mutation(`sum integer values inside stage worker`)
fn book_score_batch(values: int[]): int {
    let mut sum = 0
    for v in values {
        sum += v
    }
    return sum
}

test `Distributed Stage with Bounded Fallback` {
    let batches = [[10, 20, 30], [40, 50], [60, 70, 80]]
    let scores = for b in batches cap 2 {
        yield book_score_batch(b) or 0
    }
    let total = scores[0] + scores[1] + scores[2]
    assert(total == 360, `distributed stage sums all three batches`)
    print(`stage_total={total}`)
}
```

Output:

```text
stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`f03fde5fdf36`).

# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use built-in cache-friendly sorting and searching compiled directly to native C11 and SIMD loops.

## Built-In Algorithms

| Module | Functions | Strengths |
| :--- | :--- | :--- |
| `std/sort` | `radix`, `radix_parallel`, `stable`, `unstable`, `topk`, `nth` | Multi-core MSD+LSD radix sort and O(n) selection |
| `std/search` | `binary`, `lower_bound`, `upper_bound`, `interp` | Branchless bounds and interpolation search |
| Cache Layouts | `eytzinger_build`, `eytzinger`, `btree_build`, `btree` | L1-resident layouts with hardware prefetch |

## Step-by-Step: Sort and Query Without External Crates
1. Sort numeric arrays with `sort.radix_parallel` and select order statistics with `sort.nth`.
2. Build a cache-friendly `search.eytzinger_build` layout for fast repeated lookups.
3. Verify identical results across the VM and native C11 builds.

```prpl
use `std/sort`

use `std/search`

test `Native Parallel Radix Sort and Eytzinger Search` {
    let raw = [90, 10, 50, 30, 70, 20, 80, 40, 60]
    let sorted = sort.radix_parallel(raw)
    let median = sort.nth(raw, 4)
    let layout = search.eytzinger_build(sorted)
    let pos = search.eytzinger(layout, 70)
    assert(sort.is_sorted(sorted), `radix_parallel sorts ascending`)
    assert(median == 50, `nth selects exact median`)
    assert(pos > 0 && layout[pos] == 70, `eytzinger finds target key`)
    print(`sorted_median={median} eytzinger_pos={pos}`)
}
```

Output:

```text
sorted_median=50 eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`e8e08f7585ab`).

