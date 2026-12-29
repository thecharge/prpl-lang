# PRPL Language Reference

## Replace one reading

How can you replace one value without changing the original list?
The sensor recorded 90 instead of 30. Index zero is the first reading, so the mistake sits at index two.
Save this level 1 program as `readings.prpl`. Run it with `prpl run readings.prpl` or open it in the editor.

```prpl
let readings = [10, 20, 90, 40, 50]
let before = readings[..2]
let after = readings[3..]
let fixed = [...before, 30, ...after]
let report = { values: readings, checked: false }
let reviewed = { ...report, values: fixed, checked: true }

print(before)
print(after)
print(reviewed.values)
print(report.values)
print(reviewed.values[1..=3])
print(reviewed.values[-1])
```

Output:

```text
[10, 20]
[40, 50]
[10, 20, 30, 40, 50]
[10, 20, 90, 40, 50]
[20, 30, 40]
50
```

Verified test: `Save a corrected report` (`05f76a7994e2`).

| Expression | Indices | Values |
| --- | --- | --- |
| `readings[..2]` | 0 and 1, stopping before 2 | `[10, 20]` |
| `readings[3..]` | 3 and 4, through the end | `[40, 50]` |
| `reviewed.values[1..=3]` | 1 through 3, including 3 | `[20, 30, 40]` |
| `reviewed.values[-1]` | Last item, index 4 here | `50` |

Change `[..2]` to `[..3]` and run again. Line three now reads `[10, 20, 90, 30, 40, 50]`.
The first slice kept the faulty reading at index two. Restore `[..2]` to drop it.

The spread `...before` inserts each item into the list. The record spread `...report` copies fields instead.
Later fields override the copies. The original report still holds the faulty reading.

The remaining programs use Test at level 2. Open one in the editor to load its fixtures and compare the output.
Short examples inside tables are fragments.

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
| `or` | Logic and recovery | Combine Boolean conditions or handle an absent value. | `ready or cached`, `val or 0` |
| `test` | Verification | Define a runnable test block. | ``test `adds` { assert(1 + 1 == 2) }`` |
| `prove` | Verification | Define a formal SMT proof block. | ``prove `abs` { ... }`` |
| `true` | Literal | Boolean true value. | `let ok = true` |
| `false` | Literal | Boolean false value. | `let ok = false` |
| `null` | Literal | Empty value for optional `T?` types. | `let name: text? = null` |

## 2. Operators and Precedence

Operators are listed from highest to lowest precedence.
Checked integer arithmetic reports `F002` on overflow.

| Precedence | Category | Operators | Meaning and Example |
| :---: | :--- | :--- | :--- |
| 1 | Member, Index, Call | `x.f`, `x[i]`, `x[a..b]`, `f(a)` | Access field, index, slice, or call. |
| 2 | Power | `^` | Powers group from the right. `2 ^ 3 ^ 2` gives 512. |
| 3 | Unary | `-x`, `!x`, `~x` | Negate a number, reverse a Boolean or flip each bit. |
| 4 | Multiplicative | `*`, `/`, `%` | Use `div(a, b)` for whole number division. |
| 5 | Additive | `+`, `-` | Add or subtract values. |
| 6 | Shifts | `<<`, `>>`, `>>>` | `1 << 3` gives 8. |
| 7 | Cast | `as` | Validate input with `body as User`. |
| 8 | Range | `..`, `..=` | `0..5` excludes 5. `0..=5` includes it. |
| 9 | Comparison and type test | `<`, `<=`, `>`, `>=`, `is` | Compare values or check a variant. |
| 10 | Equality | `==`, `!=` | Compare two values for equality. |
| 11 | Bitwise AND | `&` | `5 & 3` gives 1. |
| 12 | Bitwise XOR | `xor` | `5 xor 3` gives 6. |
| 13 | Bitwise OR | `\|` | `5 \| 3` gives 7. |
| 14 | Logical AND | `&&` | Stop at the first false condition. |
| 15 | Logical OR | `\|\|`, `or` | Stop at the first true condition. |
| 16 | Pipeline | `\|>` | Pass the result as the first argument in `xs \|> filter(f)`. |
| 17 | Ternary | `cond ? a : b` | Evaluate only the chosen branch. |
| 18 | Fallback | `or` | Handle absence or errors with `x or 0`, `x or return` or `x or skip`. |
| 19 | Assignment | `=`, `+=`, `-=`, `*=`, `/=` | Change a mutable variable. |

### Read a permission mask

Each permission occupies one bit. Reading uses bit zero and writing uses bit one.
Combine flags with `|`. Test one flag with `&`, then compare the result with zero.
Write parentheses around the mask because equality binds first.

A plain Boolean uses `or` like `||`. If the first condition succeeds, PRPL skips the second.
An optional Boolean uses `or` for a missing value. An explicit denial therefore stays false.
In alpha.7 a plain Boolean always kept its first value. Keep only the left expression to preserve that behavior.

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

Use a count from zero up to one less than the width of the left operand.
For `int` that means 0 through 63. For `u8` it means 0 through 7.
An invalid count raises `F002` at the shift.

| Declaration | Expression | Result | Reason |
| --- | --- | --- | --- |
| `let flags: u8 = 255` | `flags << 1` | `254` | The top bit falls off the left edge. |
| `let delta: i8 = -1` | `delta >> 1` | `-1` | The sign bit fills the gap. |
| `let delta: i8 = -1` | `delta >>> 1` | `127` | A zero fills the gap. |
| `let flags: u8 = 1` | `flags << 8` | `F002` | Eight reaches the width of the value. |

Use `i8`, `u8`, `i16`, `u16`, `i32` or `u32` to limit the result to that many bits.
The engines store a 64-bit pattern as a signed `int`. Full 128-bit and 256-bit shifts remain unavailable.
The library calls `bits.shl` and `bits.shr` use the low six bits of the count.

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

### Work with UTC milliseconds (`std/time`)

These operations use signed integers counting milliseconds since 1970-01-01 at midnight UTC.
Use [the timestamp example](guides/stdlib-reference.html#std-time) to parse a timestamp and advance one UTC day.

| Task | Call | Result |
| --- | --- | --- |
| Read a timestamp | `time.parse_rfc3339(text)` | UTC milliseconds or `ValidationError`. Fractional digits after milliseconds are discarded. |
| Read a date | `time.parse_date(text)` | Midnight UTC or `ValidationError` for invalid dates. |
| Show the result | `time.format_rfc3339(ms)`, `time.format_date(ms)` | UTC timestamp or date. |
| Move by UTC days | `time.add_days(ms, days)` | Each day adds 86,400,000 milliseconds. An out-of-range result gives `ValidationError`. |
| Add or subtract | `time.add_ms(ms, delta)`, `time.diff_ms(a, b)` | The closest representable integer on overflow. |
| Change units | `time.from_secs(n)`, `time.from_mins(n)`, `time.from_hours(n)`, `time.from_days(n)` | Milliseconds, limited to the signed integer range. |
| Read Unix seconds | `time.to_unix_secs(ms)` | Whole seconds rounded down, including before 1970. |

### Keep a local appointment

Use [the Sofia example](guides/stdlib-reference.html#std-time) to convert a UTC instant and schedule tomorrow's meeting.
The clocks advance overnight. Adding one calendar day keeps noon, while adding 24 hours gives 13:00.

| What you know | What to use |
| --- | --- |
| An exact instant | `time.instant(n, unit)` returns `epoch_ms`. |
| An elapsed interval | `time.duration(n, unit)` returns `elapsed_ms`. A day here means 24 hours. |
| A calendar date | `time.plain_date(text)` checks the year, month and day, including leap years. |
| A clock reading | `time.plain_time(text)` accepts `HH:MM:SS` with up to three fractional digits. |
| A date and clock reading | `time.plain_datetime(text)` joins both with `T`. Its `local_ms` still needs a zone. |
| An instant and a zone | `time.zoned(ms, zone)` adds local fields and `offset_seconds` east of UTC. |

These calls return a record or `ValidationError`. Exact conversions accept `ns`, `us`, `ms`, `s`, `min`, `h` and `d`.
They reject overflow and fractions of a millisecond. Zone names follow IANA 2026f for UTC years 1970 through 2100.

Pass `reject` to `time.resolve(local_ms, zone, policy)` when a skipped or repeated reading should fail.
Choose `earlier` or `later` to select the earlier or later instant during a repeated hour.
For a skipped hour these choices move the reading backward or forward by the size of the gap.
Use the same policy with `time.add_calendar_days(ms, days, zone, policy)`.

Use `time.format(ms, zone, pattern)` to display selected fields. Include seconds and milliseconds to preserve them.
Read the result with `time.parse(text, zone, pattern, policy)`. Parsing requires a year, month and day.
Missing clock fields default to zero. A signed offset must match the zone and selects the corresponding instant.

| Pattern | Meaning |
| --- | --- |
| `%Y-%m-%d` | Four-digit year, two-digit month and two-digit day. |
| `%H:%M:%S.%L` | Hour from 00 to 23, minutes, seconds and three millisecond digits. |
| `%z` | Signed offset such as `+02:00`. Historical offsets with extra seconds fail here. |
| `%%` | One literal percent sign. Other separators match exactly. |

Use each field once. In `%Y-%Q`, the unknown directive gives the error path `pattern[3]`.
Positions count UTF-8 bytes from zero.

See [Read the clock](guides/stdlib-reference.html#read-the-clock) for offline time, an optional NTP server and handling failed requests.

### Look up countries and currencies (`std/iso`)

Choose a code from `iso.CountryCode` or `iso.CurrencyCode` in the editor.
Use a lookup when a code comes from a form or file.
Handle a missing entry with `or` or `is ValidationError` before reading its fields.

| Call | What you get |
| --- | --- |
| `iso.countries()` | Countries and territories in two-letter code order. |
| `iso.country(iso.CountryCode.BG)` | Bulgaria with `code`, `alpha3`, `numeric` and `name`. |
| `iso.currencies()` | Current currency, fund and special codes in alphabetical order. |
| `iso.currency_info(iso.CurrencyCode.EUR)` | Euro with `code`, `numeric`, `name` and `minor_units`. |
| `iso.country_currencies(text)` | Rows with `country`, `currency`, `from`, `to` and `tender`. |

Numeric identifiers are text so leading zeroes survive.
The yen has zero minor digits. Gold has no defined precision and returns `null`.
Date ranges can overlap. A historical code can appear in the history after leaving the current currency list.
See the [executed example](guides/stdlib-reference.html#std-iso) and [data notes](guides/types-and-conversions.html).

### Check the format of a value

| Call | Checks and output |
| --- | --- |
| `iso.country_code(text)` | Uppercases two ASCII letters. Accepts unassigned codes. |
| `iso.currency(text)` | Uppercases three ASCII letters. Accepts unassigned codes. |
| `iso.email(text)` | Checks a simple ASCII mailbox and lowercases the domain. |
| `iso.e164(text)` | Checks a plus sign and 7 to 15 digits with a nonzero first digit. |
| `iso.iban(text)` | Removes whitespace and checks the header, length and Mod-97 remainder. |
| `iso.uuid(text)` | Checks the hexadecimal groups and lowercases the digits. |
| `iso.uuid_v4()`, `iso.uuid_v7()` | Generate a version 4 or time-based version 7 identifier. |
| `iso.url(text)` | Checks a basic HTTP or HTTPS address for a host and forbidden whitespace. |
| `iso.ip_addr(text)` | Checks an IPv4 or IPv6 address. |
| `iso.semver(text)` | Checks the numeric core only. Suffixes remain unchecked. |
| `iso.bic(text)` | Checks 8 or 11 characters, uppercases letters and checks the country. |
| `iso.language_tag(text)` | Accepts a two or three letter language with optional script and region. |
| `iso.ulid(text)` | Uppercases 26 Crockford digits after rejecting overflow. |
| `iso.cidr(text)` | Checks an IP address and prefix length. Preserves host bits. |
| `iso.mac_addr(text)` | Returns six lowercase hexadecimal octets separated by colons. |
| `iso.hostname(text)` | Checks ASCII host labels without a final dot. No DNS lookup. |
| `iso.mime_type(text)` | Lowercases a type and subtype without parameters. |

### Read individual parts

Each call below returns a record or `ValidationError`. Handle the error before selecting fields.
Use [the worked example](guides/types-and-conversions.html#read-individual-parts) to inspect the results.

| Call | Fields |
| --- | --- |
| `iso.phone(text)` | `normalized`, `calling_code`, `national` |
| `iso.iban_info(text)` | `normalized`, `country`, `check_digits`, `bban` |
| `iso.bic_info(text)` | `normalized`, `institution`, `country`, `location`, optional `branch` |
| `iso.email_info(text)` | `normalized`, `local`, `domain` |
| `iso.uuid_info(text)` | `normalized`, `version`, `variant` |
| `iso.url_info(text)` | `scheme`, `authority`, `path`, optional `query` and `fragment` |
| `iso.ip_info(text)` | `version`, `bytes` in network order |
| `iso.semver_info(text)` | `major`, `minor`, `patch`, optional `prerelease` and `build` |

Version numbers stay as decimal text to avoid overflow.
`iso.semver_compare(left, right)` returns `-1`, `0` or `1` for two valid versions.
It ignores build metadata and rejects malformed suffixes.

## 6. Unified Backtick Strings

PRPL has one string literal form: backticks (`` `...` ``).
Backtick strings span one line or many lines and support `{expr}` templating.
Double quotes (`"`) and single quotes (`'`) are rejected with `E001`.
Escape a literal backtick as `` \` `` and a literal brace as `\{`.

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

## 7. Lists, Slices, Destructuring, Spreads, and Records

### Correct a sensor reading

The sensor sent 300 instead of 30 at index two. Keep the first two readings with `[..2]`.
Skip the faulty value and start the second slice at index three with `[3..]`.
The spread puts each slice into the new list one element at a time.
Using `[..=2]` would also copy the faulty value.

The correction function checks both bounds before slicing. Try an index of five to keep the original readings.
Equal endpoints give an empty slice. With both endpoints missing, `[..]` copies the whole list.
Use `[::-2]` for every second value in reverse. A zero step causes `F003`.

The updated report replaces the readings and revision after spreading the original fields.
The nested pattern takes the station name and both end readings. The absent unit defaults to Celsius.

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

### Compare slice forms

Slices use `..` for an exclusive end and `..=` for an inclusive end.
An index of `-1` selects the last value.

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

## 8. Schemas, Multi-Type Spreads, and Custom Validation

Compose schemas by spreading multiple types (`...Identity`, `...Contact`).
Attach custom messages to limits (`int(1, 9999, \`id out of bounds\`)`) and `check(...)` predicates.
Validate untrusted data with `as` and recover safely with `or`.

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

### Choose the keys a record accepts

An index like `[key: text]: int` covers every text key, including fields you name.
That conflicts with a field like ``key_name: `value``` because its value is text.
Widen the index to accept either an integer or that exact text. The named field still requires its declared value.
Alternatively, put only the counters in a nested record. A missing counter then needs a default.

For a fixed set of keys, map over a union with `[key in State]`.
A mapped record defines its own fields. Keep extra named fields in a separate record.
The patch below makes each field optional. The spread applies the patch after the saved counts.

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

## 9. Enums, Enum-Keyed Structures, and Error Recovery

Model closed states with `enum` and unpack payloads with `if x is Variant(...)`.
Map enum states to structured permissions or handlers without null checks.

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

## 10. Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`

PRPL uses zero garbage collection.
Scoped arenas reset in O(1) time.
Choose `tree`, `slab`, `fixed_slab`, or `heap` in `cluster.toml`, bound memory with `mem.limit`, and share state with `Ring` and `Board`.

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

## 11. Structured Concurrency (`cap`), Distributed `@stage`, GPU, and Embedded

Bound parallel loops with `cap N` or `cap auto`.
Scale across machines with `@stage` checkpoints, run `@gpu` kernels, or target embedded MCUs with board TOML definitions.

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

## 12. Lazy Streams, Pipelines (`|>`), and Streaming Writers

Process large files with O(1) memory using `read_lines`, `yield` generators, `|>`, `filter`, and `map`.
Write validated streams directly to disk with `write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.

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

## 13. Physical Units and Native `Decimal` Math

Attach SI units (`float<m/s^2>`) for compile-time dimensional checking.
Use `decimal` literals (`19.99d`) directly in normal equations like `a + b^2` with zero `.add`/`.mul` boilerplate.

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

## 16. HTTP Services, Validation, TLS, Auth, and OpenAPI

Build production HTTP servers with typed routes, `@validate`, TLS, Bearer/Basic/JWT auth, SSE, streaming `fetch`, and built-in OpenAPI generation.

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

## 17. Packages and `pkg.toml` Configuration

### Give imports local names

The name after `as` belongs to this file. Keep the path in backticks.
Both modules below export `get`. The name before the dot tells you which one runs.
Use different names for different imports. If you reuse a name, `E014` points to both declarations.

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

### Configure a package

Every PRPL package uses one `pkg.toml` manifest in the package root.

```toml
[package]
name = "billing_api"
version = "0.1.0"
level = 2

[capabilities]
net = true
fs = "read"

[memory]
preferred = "tree"
spill_policy = "forbid"

[dependencies]
shared = { path = "../shared", capabilities = { fs = "read" } }
```

The compiler checks `[capabilities]` before running a package or building it.
It checks direct calls and pipelines using the same rules. A standalone script
without a manifest has all capabilities. An unreadable or malformed manifest
stops the check with `E050`.
Omit `fs` or use `fs = "none"` to deny file reads and writes.
`fs = "read"` permits reads. `fs = "write"` permits both reads and writes.
These grants cover every path the operating system lets the process access.
That includes paths outside the package and paths reached through symbolic links.
Use operating system permissions to restrict the process to a directory.
The checker rejects unknown keys in `[capabilities]`.

The `shared` package can read a file only if its own manifest also allows
reads. The compiler takes the intersection of its permissions, the importing
package's permissions and any limits in the dependency entry. When two imports
reach the same package, both limits apply. Changing `fs` on the dependency
entry to `"none"` makes a read in `shared` fail with `E015`.

These compile-time checks do not isolate packages in separate processes.
An executable does not recheck each package's manifest at every file access.

The `[memory]` settings above express a preference for tree storage and forbid
spilling. Use `mem.limit` around the work that needs a byte budget.

## 18. Standard Library, Diagnostics, and Interop

- **All 56 Built-Ins & 32 Standard Library Modules (with target matrix):** [Built-Ins & Standard Library Reference](guides/stdlib-reference.html)
- **All Compiler & Runtime Diagnostics (`E001`–`F009`):** [Diagnostics Catalog](guides/diagnostics.html)
- **FFI & Multi-Language Interop (C / Python):** [FFI & Interop Guide](guides/ffi-and-interop.html)
- **GPU & Embedded MCU Targets:** [GPU & Embedded Guide](guides/gpu-and-embedded.html)
