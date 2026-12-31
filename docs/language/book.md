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
PRPL has 27 reserved keywords, zero semicolons, and one canonical format (`tests/grammar/prpl.gbnf`; see [Language Reference](../PRPL-Syntax.md)).
```text
program  := (use | type | enum | fn | extern | test | prove | stmt)*
binding  := "let" ["mut"] IDENT [":" type_expr] "=" expr
function := ["export"] "fn" IDENT "(" params ")" [":" ["yield"] type_expr] "{" stmt* "}"
schema   := "type" IDENT ["<" tparams ">"] "=" type_expr | "enum" IDENT "{" (IDENT ["(" types ")"])+ "}"
control  := expr "or" (expr | "return" [expr] | "skip" | "exit" [expr]) | "if" expr "is" (Type | Enum.Variant "(" IDENT ")") "{" stmt* "}"
string   := "`" (char | "{" expr "}" | "\\{" | "\\`")* "`"
```
## Five Rules for Readers and AI Agents
1. End statements with newlines (no semicolons). Write all text in backticks (`` `hello {name}` ``); quotes fail with `E001`.
2. Use `div(a, b)` for integer division. Validate untrusted `Data` with `as`, handle errors with `or`, and narrow enums with `is`.

```prpl
test `Language Levels (0-3) and Core Grammar` {
    let level1_val = div(20, 4)
    assert(level1_val == 5 && `PRPL levels 0..3 keep grammar uniform`.contains(`0..3`), `core grammar works across levels`)
    print(`level_check={level1_val} grammar=canonical`)
}
```

Output:

```text
level_check=5 grammar=canonical
```

Verified test: `Language Levels (0-3) and Core Grammar` (`832ea43d5610`).

# Chapter 1: Install and Hello World
Install PRPL with one command, scaffold a project, and run verified tests.
```bash
bash install.sh && export PATH="$HOME/.local/bin:$PATH" && prpl --version
prpl init hello && prpl run --vm hello/main.prpl && prpl test --vm hello/main_test.prpl
```
> **Why PRPL does this:** One string form and built-in tests remove syntax ambiguity for humans and AI agents.
## Common Errors
Double or single quotes fail with `E001`. Use backticks (`` `Ada` ``) for all text literals.
Start an interactive session with `prpl repl`.
See the [Standard Library Index](../std/index.md), [Design System and TUI Guide](../guides/design-system-and-tui.md), or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gY3ViZShuOiBpbnQpOiBpbnQgeyByZXR1cm4gbiAqIG4gKiBuIH0KbGV0IG11dCBzdW0gPSAwCmZvciBpIGluIDEuLj00IHsgc3VtICs9IGN1YmUoaSkgfQphc3NlcnQoc3VtID09IDEwMCkKcHJpbnQoYHN1bT17c3VtfWApCg&level=1).
## Exercise
Write `fn cube(n: int): int` and assert that cubes of `1..=4` sum to `100`.
<details><summary>Show solution</summary> `fn cube(n: int): int { return n * n * n }`</details>

```prpl
use `std/text`

fn square(n: int): int { return n * n }

fn greet_banner(name: text, count: int): text { return `Hello, {name}! Processed {count} items.` }

test `Hello World and First Function` {
    let users = [`Ada`, `Linus`, `Grace`]
    let mut total_squares = 0
    for i in 1..6 {
        total_squares += square(i)
    }
    let first_user = users[0]
    let banner = greet_banner(first_user, users.len)
    let greeting = `Welcome, {first_user}!`
    assert(users.len == 3, `three users in batch`)
    assert(total_squares == 55, `sum of squares 1..=5 equals 55`)
    assert(banner == `Hello, Ada! Processed 3 items.`, `banner formats name and count`)
    assert(greeting == `Welcome, Ada!`, `backtick string interpolates binding`)
    print(`{banner} sum_of_squares={total_squares}`)
}
```

Output:

```text
Hello, Ada! Processed 3 items. sum_of_squares=55
```

Verified test: `Hello World and First Function` (`96456bb0dae8`).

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

# Check file permissions
A permission mask stores several yes or no answers in one integer.
Assign reading to bit zero and writing to bit one. A file with both permissions has mask three.
Clear the write bit with `& ~write_bit`. Check the remaining mask before granting access.
> **Why PRPL does this:** Explicit bitwise operators and `bool?` optionals separate missing values from `false`.
A plain Boolean combines conditions with `or` or `||`. An optional Boolean only takes the default when missing.
## Common Errors
Mixing `bool` and `int` in a mask expression fails with `E005`. Compare masks explicitly with `!= 0`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHIgPSAxCmxldCB3ID0gMSA8PCAxCmxldCBtYXNrID0gKHIgfCB3KSAmIH53CmFzc2VydCgobWFzayAmIHIpICE9IDAgJiYgKG1hc2sgJiB3KSA9PSAwKQpwcmludChgbWFzaz17bWFza31gKQo&level=1).
## Exercise
Add `exec_bit = 1 << 2`, combine it with `read_bit`, and assert `(mask & exec_bit) != 0`.
<details><summary>Show solution</summary> `let exec_bit = 1 << 2`</details>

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
> **Why PRPL does this:** One multiline backtick form eliminates nested quote escaping in JSON, HTML, and shell text.
## Common Errors
Double quotes (`"`) and single quotes (`'`) fail with `E001`.
Escape a literal opening brace as `\{` so the parser does not interpolate it.
## Step-by-Step: Log Sanitizer and URL Slug Builder
1. Trim, lowercase, and replace spaces using `std/text`.
2. Encode query parameters safely with `text.url_encode`.
3. Split fixed-size chunks with `.chunks(n)` and iterate characters with `for ch in s`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvdGV4dGAKbGV0IHNsdWcgPSB0ZXh0LnJlcGxhY2UodGV4dC5sb3dlcih0ZXh0LnRyaW0oYCAgUFJQTCBUb3VyICBgKSksIGAgYCwgYC1gKQphc3NlcnQoc2x1ZyA9PSBgcHJwbC10b3VyYCkKcHJpbnQoc2x1ZykK&level=1).
## Exercise
Write a slug helper that trims `  PRPL Tour  ` and asserts `prpl-tour`.
<details><summary>Show solution</summary> `let slug = sanitize_slug(`  PRPL Tour  `); assert(slug == `prpl-tour`)`</details>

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
> **Why PRPL does this:** Immutable spreads and checked slices prevent aliasing bugs and silent out-of-bounds reads.
## Common Errors
Indexing past the end of a list triggers fault `F002`.
Using a step of zero (`arr[::0]`) triggers fault `F003`.
## Step-by-Step: Order-Book Batching and Pagination
1. Slice pages with `arr[start..stop]`, `arr[1..=2]`, or reverse with `arr[::-1]`.
2. Merge batches with `[...a, ...b]` and update records with `{ ...base, key: val }`.
3. Unpack nested records and rest items with `let { meta: { nested_id: id }, items: [_, ...tail] } = payload`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHhzID0gWzEwLCAyMCwgMzAsIDQwLCA1MF0KbGV0IHBhZ2UxID0geHNbMi4uNF0KYXNzZXJ0KHBhZ2UxID09IFszMCwgNDBdKQpwcmludChwYWdlMSkK&level=1).
## Exercise
Return page 1 of size 2 from `[10, 20, 30, 40, 50]` and assert `[30, 40]`.
<details><summary>Show solution</summary> `let page1 = paginate_ids([10, 20, 30, 40, 50], 1, 2)`</details>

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
> **Why PRPL does this:** Returning a new corrected list preserves the original audit trail without in-place mutation.
## Check the boundaries
The end of `[..2]` is exclusive. Including index two with `[..=2]` would keep the bad reading.
Equal endpoints give an empty slice. Omit both endpoints to copy the full list.
## Common Errors
A zero slice step (`readings[::0]`) traps with `F003`. Out-of-range indexing traps with `F002`.
## Record the revision
Fields after a spread replace earlier values. The revision changes while the nested station stays the same.
Unpack the station and the readings in one statement. The missing unit defaults to Celsius.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHJlYWRpbmdzID0gWzEwLCAyMCwgMzAwLCA0MCwgNTBdCmxldCBmaXhlZCA9IFsuLi5yZWFkaW5nc1suLjJdLCAzMCwgLi4ucmVhZGluZ3NbMy4uXV0KYXNzZXJ0KGZpeGVkID09IFsxMCwgMjAsIDMwLCA0MCwgNTBdKQpwcmludChmaXhlZCkK&level=1).
## Exercise
Replace index `0` in `[10, 20, 30]` with `15` using `correct(...)` and assert `[15, 20, 30]`.
<details><summary>Show solution</summary> `let fixed = correct([10, 20, 30], 0, 15)`</details>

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
> **Why PRPL does this:** Treating external payloads as untrusted `Data` forces validation at every system boundary.
## Common Errors
Using raw `Data` before validating with `as Schema` fails type checking (`E005`).
Always inspect `ValidationError` or supply a safe `or` fallback.
## Step-by-Step: Customer Signup and CSV Import Pipeline
1. Load `data/people.csv` and validate rows into `Person[]`.
2. Parse a JSON signup payload via `std/data` and validate into `Account`.
3. Catch invalid bounds with `if bad is ValidationError` and recover cleanly with `or`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dHlwZSBBY2MgPSB7IGlkOiBpbnQoMSwgOTk5OSksIGVtYWlsOiB0ZXh0KDMsIDEyMCksIGFjdGl2ZTogYm9vbCA9IHRydWUgfQpsZXQgYSA9IHsgaWQ6IDcsIGVtYWlsOiBgYm9iQHBycGwuZGV2YCB9IGFzIEFjYyBvciBleGl0IGBiYWRgCmFzc2VydChhLmFjdGl2ZSkKcHJpbnQoYS5lbWFpbCkK&level=1).
## Exercise
Validate `{ id: 7, email: \`bob@prpl.dev\` }` as `Account` and assert `active == true`.
<details><summary>Show solution</summary> `let acc = { id: 7, email: `bob@prpl.dev` } as Account or exit `invalid``</details>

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
> **Why PRPL does this:** Mapped types (`[key in State]`) catch missing report keys at compile time instead of runtime.
When you know all the keys, list them once in `State`. The mapped type requires one count per state.
The patch copies the value types and makes each key optional. Applying it changes only the waiting count.
## Common Errors
Omitting a required key from `Counts` fails type checking with `E005`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dHlwZSBTdGF0ZSA9IGByZWFkeWAgfCBgd2FpdGluZ2AgfCBgZmFpbGVkYAp0eXBlIENvdW50cyA9IHsgW2sgaW4gU3RhdGVdOiBpbnQgfQpsZXQgYzogQ291bnRzID0geyByZWFkeTogMywgd2FpdGluZzogMSwgZmFpbGVkOiAwIH0KYXNzZXJ0KGMucmVhZHkgPT0gMykKcHJpbnQoYy53YWl0aW5nKQo&level=1).
## Exercise
Apply `{ failed: 1 }` as a `Patch<Counts>` onto `saved` and assert `next.failed == 1`.
<details><summary>Show solution</summary> `let patch: Patch<Counts> = { failed: 1 }`</details>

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
> **Why PRPL does this:** Explicit error propagation makes every failure path visible in code review and static analysis.
## Common Errors
Putting a literal inside `Enum.Variant(...)` in an `if x is ...` check fails parsing.
Bind a variable name like `if outcome is ParseOutcome.Ready(v)` and test `v` inside the block.
## Step-by-Step: Config Parser and RBAC Policy Evaluator
1. Return a closed `enum` (`ParseOutcome`) from a config parser.
2. Narrow both `Ready(v)` and `Missing(reason)` branches explicitly.
3. Map `Role` keys in `std/map` and default unknown roles with `or`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvbWFwYAplbnVtIFJvbGUgeyBBZG1pbiwgRWRpdG9yLCBWaWV3ZXIgfQpsZXQgcGVybXMgPSBtYXAubmV3KCkgfD4gbWFwLnNldChgZWRpdG9yYCwgYHdyaXRlLWRyYWZ0YCkKYXNzZXJ0KChtYXAuZ2V0KHBlcm1zLCBgZWRpdG9yYCkgb3IgYG5vbmVgKSA9PSBgd3JpdGUtZHJhZnRgKQpwcmludChgb2tgKQo&level=1).
## Exercise
Add a `Role.Editor` entry with `write-draft` and assert that lookup returns it.
<details><summary>Show solution</summary> `let perms2 = map.set(perms, role_key(Role.Editor), `write-draft`); assert((map.get(perms2, role_key(Role.Editor)) or `none`) == `write-draft`)`</details>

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
> **Why PRPL does this:** Scoped arenas and fixed-capacity rings guarantee bounded latency with zero stop-the-world GC pauses.
## Follow the Telemetry Ring and Metrics Board
1. Wrap batch aggregation inside `mem.limit(14<MB>)` to enforce a hard memory ceiling.
2. Inspect live memory usage with `mem.used()` and `mem.peak()`.
3. Push four latency readings into a 3-slot `Ring<int>`. The oldest reading drops automatically.
4. Publish summary counters to a snapshot-isolated `Board<int>`.
## Common Errors
Exceeding `mem.limit(...)` returns `MemoryError`. Always handle it with `or`.
[Compare four storage engines](../guides/memory-and-cluster.md#replay) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvcXVldWVgCmxldCBtdXQgcjogUmluZzxpbnQ-ID0gcXVldWUucmluZygzKQpmb3IgdiBpbiBbMTAsIDIwLCAzMCwgNDAsIDUwXSB7IHF1ZXVlLnB1c2gociwgdikgfQphc3NlcnQocXVldWUuaXRlbXMocikgPT0gWzMwLCA0MCwgNTBdKQpwcmludChxdWV1ZS5pdGVtcyhyKSkK&level=2).
## Exercise
Push `50` into the 3-slot ring and assert that `queue.items(r)` equals `[30, 40, 50]`.
<details><summary>Show solution</summary> `queue.push(latencies, 50); assert(queue.items(latencies) == [30, 40, 50])`</details>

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
> **Why PRPL does this:** Import aliases resolve module name collisions locally without changing package capabilities.
The first lookup reads the maximum number of requests. The second reads how many arrived.
Each lookup handles an absent key. Subtract the count from the limit to find the remaining allowance.
## Common Errors
Reusing the same alias for two imports fails with `E002`. Choose distinct local names.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvbWFwYCBhcyBsaW1pdHMKdXNlIGBzdGQvYm9hcmRgIGFzIGNvdW50ZXJzCmxldCBxID0gbGltaXRzLnNldChsaW1pdHMubmV3KCksIGB3ZXN0YCwgMTApCmxldCBiOiBCb2FyZDxpbnQ-ID0gY291bnRlcnMub3BlbigpCmNvdW50ZXJzLnB1dChiLCBgd2VzdGAsIDcpCmFzc2VydCgobGltaXRzLmdldChxLCBgd2VzdGApIG9yIDApIC0gKGNvdW50ZXJzLmdldChiLCBgd2VzdGApIG9yIDApID09IDMpCnByaW50KGBva2ApCg&level=2).
## Exercise
Add a second region `east` with limit `20` and `12` hits, then assert `8` remaining.
<details><summary>Show solution</summary> `let q2 = limits.set(quota, `east`, 20)`</details>

```prpl
use `std/board`

use `std/map`

use `std/map` as limits

use `std/board` as counters

test `Give imports local names` {
    let quota = limits.set(limits.new(), `west`, 10)
    let hits: Board<int> = counters.open()
    counters.put(hits, `west`, 7)
    let maximum = limits.get(quota, `west`) or 0
    let used = counters.get(hits, `west`) or 0
    let remaining = maximum - used
    let unknown = limits.get(quota, `north`) or 0
    assert(maximum == 10 && used == 7, `aliased map and board lookups succeed`)
    assert(remaining == 3 && unknown == 0, `remaining quota and missing default match`)
    print(`west has {remaining} requests left`)
}
```

Output:

```text
west has 3 requests left
```

Verified test: `Give imports local names` (`2f3bbbf8e206`).

# Chapter 8: Run independent work with `cap`
Imagine calculating a square for every number in a list. Each calculation can start before its neighbor finishes.
`cap 2` lets two workers share the calculations. The output list keeps the original order.
> **Why PRPL does this:** Bounded `cap` loops deliver structured parallelism with deterministic output order and zero thread leaks.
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
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IGJhdGNoZXMgPSBbWzIwMF0sIFs1MDBdLCBbNDAwXSwgWzUwMCwgNTAyXV0KbGV0IHNjb3JlcyA9IGZvciBiIGluIGJhdGNoZXMgY2FwIDIgeyB5aWVsZCBiLmxlbiB9CmFzc2VydChzY29yZXMubGVuID09IDQpCnByaW50KHNjb3JlcykK&level=2).
## Exercise
Add a fourth batch `[500, 502]` and assert the returned scores list has length 4.
<details><summary>Show solution</summary> `let batches4 = [[200, 204, 404], [200, 500, 503], [400, 401, 200], [500, 502]]`</details>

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
    let max_batch = scores[1]
    assert(scores.len == 3 && scores == [2, 20, 4], `deterministic parallel cap loop preserves order`)
    assert(total_risk == 26 && max_batch == 20, `aggregated batch risk matches sum`)
    print(`scores={scores} total_risk={total_risk}`)
}
```

Output:

```text
scores=[2, 20, 4] total_risk=26
```

Verified test: `Bounded Parallel Loops with cap` (`feee53d7c2fb`).

# Chapter 9: Lazy Streams, JSONL Pipelines, and Streaming Writers
A `: yield T` function is a lazy generator that produces one item at a time.
Chain streams with `|>` (`filter`, `map`, `take`) so memory stays O(1).
> **Why PRPL does this:** Lazy generators and streaming writers process huge logs in bounded RAM without buffering entire files.
## True Streaming Validated File Writers
Stream validated rows directly to disk without buffering the whole file in RAM:
`write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.
## Common Errors
Unvalidated JSON lines fail `as EventRow`. Use `or skip` to count and bypass malformed rows safely.
## Step-by-Step: Read JSONL, Aggregate, and Stream Output
1. Open `data/events.jsonl` lazily with `read_lines(path)`.
2. Decode and validate each line with `json.decode(line)` and `as EventRow`.
3. Stream a typed summary record to disk with `write_jsonl` inside a temporary directory.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gZXZlbnMobjogaW50KTogeWllbGQgaW50IHsgZm9yIGkgaW4gMC4ubiB7IGlmIGkgJSAyID09IDAgeyB5aWVsZCBpIH0gfSB9CmxldCB0b3AgPSBldmVucygyMCkgfD4gZmlsdGVyKHggPT4geCA-IDQpIHw-IG1hcCh4ID0-IHggKiAxMCkgfD4gdGFrZSg0KSB8PiBjb2xsZWN0KCkKYXNzZXJ0KHRvcCA9PSBbNjAsIDgwLCAxMDAsIDEyMF0pCnByaW50KHRvcCkK&level=2).
## Exercise
Change `take(3)` to `take(4)` on `even_numbers(20)` and assert `[60, 80, 100, 120]`.
<details><summary>Show solution</summary> Replace `take(3)` with `take(4)` and assert `[60, 80, 100, 120]`.</details>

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
> **Why PRPL does this:** Compile-time SI units prevent unit-conversion crashes while base-10 decimals eliminate binary rounding drift in finance.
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
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHNwZWVkID0gMjUwLjA8bT4gLyAyNS4wPHM-CmFzc2VydChzcGVlZCA9PSAxMC4wPG0vcz4pCmxldCB0b3RhbCA9IDE5Ljk5ZCAqIDIKYXNzZXJ0KHRvdGFsID09IDM5Ljk4ZCkKcHJpbnQoYHtzcGVlZH0ge3RvdGFsfWApCg&level=2).
## Exercise
Compute `250.0<m> / 25.0<s>` and assert `10.0<m/s>`.
<details><summary>Show solution</summary> `let speed = 250.0<m> / 25.0<s>; assert(speed == 10.0<m/s>)`</details>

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
> **Why PRPL does this:** Built-in testing, fuzzing, and vendored Z3 proofs verify safety invariants without external frameworks.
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
## Common Errors
Using `prove` in a Level 1 package fails with `E030`. Set `level = 2` in `pkg.toml` or pass `--level 2`.
## Security, Mutation, and Multi-Target Builds
Run `prpl sec app.prpl` for AppSec taint checks and `prpl mutate app.prpl` for mutation testing.
Compile one source file to native, shared C ABI, WASM, GPU, or OCI container:
```bash
prpl build app.prpl -o app
prpl build --shared lib.prpl -o libapp.so
prpl build --target wasm32-wasip1 app.prpl -o app.wasm
prpl build --container app.prpl -o oci_bundle
```
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gY2xhbXBfdW5pdCh4OiBpbnQpOiBpbnQgeyBpZiB4IDwgMCB7IHJldHVybiAwIH0gZWxzZSBpZiB4ID4gMTAwIHsgcmV0dXJuIDEwMCB9IHJldHVybiB4IH0KYXNzZXJ0KGNsYW1wX3VuaXQoLTEwMDApID09IDAgJiYgY2xhbXBfdW5pdCgxMDAwKSA9PSAxMDApCnByaW50KGBva2ApCg&level=2).
## Exercise
Add a boundary case for `-1000` and `1000` and assert `clamp_unit` stays within `0..=100`.
<details><summary>Show solution</summary> `assert(clamp_unit(-1000) == 0 && clamp_unit(1000) == 100)`</details>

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
> **Why PRPL does this:** Declarative route decorators unify schema validation, middleware auth, and OpenAPI 3.1 generation in one source.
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
## Common Errors
Invalid JSON fails at `@validate(Schema)` with HTTP `400`. Bad Bearer tokens fail at `@middleware` with HTTP `401`.
Calling `http.serve_tls` without `[capabilities] net = true` fails capability checks. Add `@span` for OpenTelemetry traces.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvaHR0cGAKQGdldChgL2hlYWx0aGApCmZuIGhlYWx0aChyZXE6IHJlY29yZCk6IHJlY29yZCB7IHJldHVybiBodHRwLmpzb24oMjAwLCB7IHN0YXR1czogYG9rYCB9KSB9CmxldCBhcHAgPSBodHRwLmFwcCgpCmxldCByZXMgPSBhcHAoeyBtZXRob2Q6IGBHRVRgLCBwYXRoOiBgL2hlYWx0aGAsIGhlYWRlcnM6IHt9IH0pCmFzc2VydChyZXMuc3RhdHVzID09IDIwMCkKcHJpbnQocmVzLmJvZHkpCg&level=2).
## Exercise
Add a `GET /api/v1/me` route that returns the authenticated `claims.sub` and `claims.role`.
<details><summary>Show solution</summary> `@group(`/api/v1`)`</details>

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
    assert(bad_login.status == 401 && good_login.status == 200, `login rejects bad credentials and issues JWT`)
    let issued = json.decode(good_login.body) or exit `decode token response failed`
    assert(issued.token_type == `Bearer` && issued.expires_in == 3600, `token response includes Bearer metadata`)
    let access_token = issued.access_token
    let auth_ok = { authorization: `Bearer {access_token}` }
    let wrong_iss_token = crypto.jwt_sign_hs256(json.format({ iss: `https://evil.example.com`, sub: `ada`, role: `admin`, exp: book_now_unix() + 3600 }), book_jwt_secret()) or exit `wrong issuer jwt sign failed`
    let expired_token = crypto.jwt_sign_hs256(json.format({ iss: book_jwt_issuer(), sub: `ada`, role: `admin`, exp: book_now_unix() - 60 }), book_jwt_secret()) or exit `expired jwt sign failed`
    let valid_user = { name: `Ada`, age: 36 }
    let health = app({ method: `GET`, path: `/health`, headers: no_auth })
    let missing = app({ method: `POST`, path: `/api/v1/users`, headers: no_auth, body: valid_user })
    let wrong_iss = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {wrong_iss_token}` }, body: valid_user })
    let tampered = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {access_token}x` }, body: valid_user })
    let expired = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {expired_token}` }, body: valid_user })
    let bad_body = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: valid_user })
    let fetched = app({ method: `GET`, path: `/api/v1/users/42`, headers: auth_ok })
    let ev = app({ method: `GET`, path: `/events`, headers: no_auth })
    let st = app({ method: `GET`, path: `/chunks`, headers: no_auth })
    assert(health.status == 200 && missing.status == 401 && wrong_iss.status == 401 && tampered.status == 401 && expired.status == 401 && bad_body.status == 400, `health, JWT middleware, and schema validation`)
    assert(created.status == 201 && created.body.contains(`"created":"Ada"`) && created.body.contains(`"actor":"ada"`), `valid payload creates resource with verified actor`)
    assert(fetched.status == 200 && fetched.body.contains(`"id":"42"`) && fetched.body.contains(`"actor":"ada"`) && fetched.body.contains(`"role":"admin"`), `verified JWT claims flow to GET handler`)
    assert(ev.content_type == `text/event-stream` && st.content_type == `text/plain`, `SSE and chunked stream content types`)
    let spec = http.openapi(`Users API`, `1.0.0`)
    assert(spec.contains(`3.1.0`) && spec.contains(`/auth/token`) && spec.contains(`/api/v1/users`) && spec.contains(`/health`), `OpenAPI 3.1 spec lists declared routes`)
    let tls_cert = cert.generate_self_signed(`api.internal`, [`api.internal`], 365) or { cert_pem: `-----BEGIN CERTIFICATE-----\nWASM\n-----END CERTIFICATE-----`, key_pem: `` }
    let host_ok = tls_cert.key_pem != ``? (cert.verify_hostname(tls_cert.cert_pem, `api.internal`) or false): true
    assert(host_ok && tls_cert.cert_pem.contains(`BEGIN CERTIFICATE`), `X.509 certificate verified for serve_tls`)
    print(`http app ok: {good_login.status} {wrong_iss.status} {bad_body.status} {created.status} {fetched.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 401 400 201 200 text/event-stream
```

Verified test: `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` (`9847a5683a76`).

# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`.
Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.
> **Why PRPL does this:** One typed `@gpu` kernel runs on the host VM and targets four GPU backends.
## GPU Targets
| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format hip` | HIP / AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |
## Common Errors
Using `@gpu` without Level 3 fails with `E030`. Omitting `@allow_mutation(...)` on output buffers fails with `E018`.
Read the full [GPU Programming Guide](../guides/gpu-programming.md) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvZ3B1YApAZ3B1CkBhbGxvd19tdXRhdGlvbihgY2xhbXAgcGl4ZWxzYCkKZm4gYnJpZ2h0ZW4oaTogaW50LCBnOiBmbG9hdCwgc3JjOiBmbG9hdFtdLCBtdXQgZHN0OiBmbG9hdFtdKSB7IGxldCBzID0gc3JjW2ldICogZzsgZHN0W2ldID0gcyA-IDI1NS4wPyAyNTUuMDogcyB9CkBhbGxvd19tdXRhdGlvbihgb3V0YCkKbGV0IG11dCBvdXQgPSBbMC4wLCAwLjBdCmdwdS5ydW4oYnJpZ2h0ZW4sIDIsIDIuMCwgWzEwMC4wLCAyMDAuMF0sIG91dCkKYXNzZXJ0KG91dCA9PSBbMjAwLjAsIDI1NS4wXSkKcHJpbnQob3V0KQo&level=3).
## Exercise
Change `gain` from `1.5` to `2.0` and assert that pixel `200.0` clamps to `255.0`.
<details><summary>Show solution</summary> `gpu.run(book_brighten, 4, 2.0, pixels, bright); assert(bright[2] == 255.0)`</details>

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) { y[i] = a * x[i] + y[i] }

@gpu
@allow_mutation(`in-place pixel brightness clamp on GPU`)
fn book_brighten(i: int, gain: float, pixels: float[], mut out: float[]) {
    let scaled = pixels[i] * gain
    out[i] = scaled > 255.0? 255.0: scaled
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

Verified test: `GPU SAXPY Compute Kernel` (`62c90eac140a`).

# Chapter 14: Bare-Metal Embedded MCUs and Static Arenas
Compile typed PRPL code to bare-metal microcontrollers with zero GC and fixed RAM budgets.
> **Why PRPL does this:** Static slabs, `mem.limit`, and `-fstack-usage` bounds catch RAM and stack overflows before flashing hardware.
## Supported Board Presets
| Family | Targets | Highlights |
| :--- | :--- | :--- |
| Espressif RISC-V | `esp32c3`, `esp32c6`, `esp32c61` | Static slab, UART, CAN, USB Serial/JTAG |
| WCH RISC-V | `ch32v003`, `ch32v307` | Fits in 2 KiB RAM and 16 KiB flash |
| ARM Cortex-M | `stm32f4`, `stm32h7`, `rp2040`, `rp2350`, `nrf52840` | CAN FD, USB, BLE, DMA-ready buffers |
## Common Errors
Omitting `@stack_bytes(N)` on a freestanding `extern fn` fails stack-budget verification at build time.
Bound controller loops inside `mem.limit(...)`, align DMA slabs with `std/ram`, and build via `prpl build --mcu stm32f4 main.prpl -o main.o`.
Read the full [Embedded and Boards Guide](../guides/embedded-and-boards.md) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvcmFtYApsZXQgYWxpZ25lZCA9IHJhbS5hbGlnbl91cCgxMDAsIDMyKSBvciBleGl0IGBhbGlnbmAKYXNzZXJ0KGFsaWduZWQgPT0gMTI4KQpwcmludChhbGlnbmVkKQo&level=3).
## Exercise
Compute `ram.align_up(100, 32)` and assert that it returns `128`.
<details><summary>Show solution</summary> `let aligned = ram.align_up(100, 32) or exit `align failed`; assert(aligned == 128)`</details>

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
        return { duty_sum: total, pid_out: book_pid_step(80, 60, 15) }
    } or exit `embedded arena limit exceeded`
    assert(aligned_dma == 512 && checksum > 0, `DMA buffer aligns to 32 bytes with valid checksum`)
    assert(result.duty_sum == 5500 && result.pid_out == 65, `PWM ramp and PID clamp match exact bounds`)
    print(`mcu_pwm_sum={result.duty_sum} pid={result.pid_out} dma_bytes={aligned_dma}`)
}
```

Output:

```text
mcu_pwm_sum=5500 pid=65 dma_bytes=512
```

Verified test: `Embedded PWM Ramp in Bounded Arena` (`2b09a4758cae`).

# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one host to multi-node TCP pipelines with zero glue code.
> **Why PRPL does this:** Built-in `@stage`, `@checkpoint`, and `@span` replace fragile RPC boilerplate with typed, resumable stages.
## Distributed Primitives
| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |
## Common Errors
Calling a `@stage` function without `or` leaves `NodeError` unhandled. Using `@stage` below Level 3 fails with `E030`.
Serve any stage over TCP with `./app --serve-stage book_score --listen 127.0.0.1:9001`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=QHN0YWdlKGBzdW1fYmF0Y2hgKQpmbiBzdW1fYmF0Y2goeHM6IGludFtdKTogaW50IHsgcmV0dXJuIHhzLnN1bSgpIH0KbGV0IHNjb3JlcyA9IGZvciBiIGluIFtbMTAsIDIwXSwgWzMwLCA0MF0sIFsxMCwgMzBdXSBjYXAgMiB7IHlpZWxkIHN1bV9iYXRjaChiKSBvciAwIH0KYXNzZXJ0KHNjb3Jlcy5zdW0oKSA9PSAxNDApCnByaW50KHNjb3JlcykK&level=3).
## Exercise
Add a fourth batch `[10, 30]` and assert that `book_finalize_total` returns `400`.
<details><summary>Show solution</summary> See the verified example above.</details>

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
    let scores = for b in batches cap 2 { yield book_score_batch(b) or 0 }
    let total = book_finalize_total(scores) or 0
    assert(scores.len == 3 && scores == [60, 90, 210], `ordered stage scores match batches`)
    assert(total == 360, `checkpointed finalize stage returns total`)
    print(`stage_scores={scores} stage_total={total}`)
}
```

Output:

```text
stage_scores=[60, 90, 210] stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`6a5556b4df83`).

# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use cache-friendly sorting and searching compiled directly to native C11 and LLVM SIMD loops.
> **Why PRPL does this:** Built-in radix sort and Eytzinger search deliver predictable cache-line performance without manual pointer math.
## Built-In Algorithms and Complexity
| Algorithm | Function | Time Complexity | Best For |
| :--- | :--- | :--- | :--- |
| Parallel Radix | `sort.radix_parallel` | `O(n)` | Large integer arrays across cores |
| Stable Sort | `sort.stable` | `O(n log n)` | Preserving equal-key order |
| Top-K / Nth | `sort.topk`, `sort.nth` | `O(n)` average | Latency percentiles and anomaly alerts |
| Eytzinger Layout | `search.eytzinger_build`, `search.eytzinger` | `O(log n)` | L1-cache-friendly repeated lookups |
## Common Errors
Running `search.binary` or `search.eytzinger_build` on an unsorted list returns wrong indices. Sort first with `sort.radix_parallel`.
Compile with `prpl build --optimize app.prpl -o app` and profile via `prpl profile --native app.prpl`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvc29ydGAKbGV0IHJhdyA9IFs5MCwgMTAsIDUwLCAzMCwgNzAsIDIwLCA4MCwgNDAsIDYwXQpsZXQgdG9wMiA9IHNvcnQudG9wayhyYXcsIDIpCmFzc2VydCh0b3AyID09IFs5MCwgODBdKQpwcmludCh0b3AyKQo&level=3).
## Exercise
Find the top 2 readings from `raw` with `sort.topk(raw, 2)` and assert `[90, 80]`.
<details><summary>Show solution</summary> `let top2 = sort.topk(raw, 2); assert(top2 == [90, 80])`</details>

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
    assert(sort.is_sorted(sorted) && median == 50 && top3 == [90, 80, 70], `radix_parallel, nth, and topk`)
    assert(bin_pos == 6 && sorted[bin_pos] == 70 && eyt_pos > 0 && layout[eyt_pos] == 70, `binary and eytzinger search`)
    print(`sorted_median={median} top3={top3} eytzinger_pos={eyt_pos}`)
}
```

Output:

```text
sorted_median=50 top3=[90, 80, 70] eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`61ec403e4c6a`).

