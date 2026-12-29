# Types, Conversions, and Validation

PRPL checks types, numeric ranges, text lengths, and physical units before execution.
Every binding is immutable by default.
Every fallible conversion returns a value or an error that you handle with `or`.

## 1. Primitive and Fixed-Width Types

PRPL provides unbounded-intent `int` (`i64` in native code), fixed-width integers, floating-point numbers, exact decimals, booleans, text, and bytes.

| Category | Types | Notes |
| --- | --- | --- |
| Default scalars | `int`, `float`, `decimal`, `bool`, `text`, `bytes` | Use `19.95d` for exact base-10 decimals |
| Signed fixed-width | `i8`, `i16`, `i32`, `i64`, `i128`, `i256` | Checked width bounds |
| Unsigned fixed-width | `u8`, `u16`, `u32`, `u64`, `u128`, `u256` | Non-negative fixed-width integers |
| Physical units | `float<m>`, `float<s>`, `float<m/s>`, `float<kg>`, `int<ms>`, `int<MB>` | Checked at compile time (`E012`) |

Use `div(a, b)` for integer division. The `/` operator returns a `float`.
Use backticks (`` `...` ``) for all text literals and `{expr}` for interpolation.

```prpl
let count: int = 42
let byte_val: u8 = 255
let delta: i16 = -120
let price: decimal = 19.95d
let ratio: float = 7.0 / 2.0
let whole: int = div(7, 2)
let active: bool = true
let label: text = `count={count}, whole={whole}, ratio={ratio}`

assert(byte_val == 255 && delta == -120, `fixed-width integers`)
assert(price == 19.95d && active, `decimal and bool`)
assert(whole == 3 && ratio == 3.5, `div vs slash`)
print(label)
```

### Physical Units at Compile Time (`E012`)

Attach SI or data units to numeric literals and parameters.
Adding `<m>` to `<s>` fails during type checking with `E012`.

```prpl
fn speed_ms(distance: float<m>, elapsed: float<s>): float<m/s> {
    return distance / elapsed
}

fn kinetic_energy(mass: float<kg>, velocity: float<m/s>): float<kg*m^2/s^2> {
    return 0.5 * mass * velocity * velocity
}

let v = speed_ms(100.0<m>, 10.0<s>)
let energy = kinetic_energy(2.0<kg>, v)
let timeout = 250<ms>
let budget = 16<MB>

assert(v == 10.0<m/s>, `100m / 10s = 10 m/s`)
assert(energy == 100.0<kg*m^2/s^2>, `0.5 * 2 * 100 = 100 J`)
assert(timeout == 250 && budget == 16 * 1024 * 1024, `ms and MB unit literals`)
print(`v={v}, energy={energy}, timeout={timeout}, budget={budget}`)
```

## 2. Refined and Bounded Types

Constrain `int`, `float`, and `text` types directly in their type definitions.
Provide a minimum, a maximum, and an optional validation message.
Use `check(...)` for custom predicates.

```prpl
type Port = int(1, 65535, `port must stay between 1 and 65535`)
type Name = text(2, 64, `name must have 2 to 64 characters`)
type Even = int check(n => n % 2 == 0, `number must be even`)

type Service = {
    name: Name,
    port: Port,
    workers: Even,
}

let raw_ok = { name: `api-edge`, port: 8080, workers: 4 }
let svc = raw_ok as Service or exit `invalid service`
assert(svc.name == `api-edge` && svc.port == 8080 && svc.workers == 4, `valid service`)

let raw_bad = { name: `x`, port: 70000, workers: 3 }
let fallback = raw_bad as Service or { name: `default`, port: 80, workers: 2 }
assert(fallback.port == 80 && fallback.workers == 2, `rejected bad bounds`)
print(`service={svc.name}:{svc.port}, fallback={fallback.name}:{fallback.port}`)
```

## 3. Record Types and Structural Spread (`...`)

Records are immutable by default.
Create updated copies with structural spread (`{ ...base, field: next_value }`).
Compose larger schemas by spreading reusable record types inside a `type` block.

```prpl
type Identity = {
    id: int(1, 1000000),
    handle: text(2, 32),
}

type Contact = {
    email: text(5, 120),
}

type Account = {
    ...Identity,
    ...Contact,
    role: text(2, 16),
}

let user: Account = {
    id: 7,
    handle: `ada`,
    email: `ada@example.test`,
    role: `viewer`,
}

let promoted = { ...user, role: `admin` }
assert(user.role == `viewer`, `original stays unchanged`)
assert(promoted.role == `admin` && promoted.handle == `ada`, `spread copies fields`)

let { handle, role } = promoted
let readings = [10, 20, 300, 40]
let fixed = [...readings[..2], 30, ...readings[3..]]
let [first, ...rest] = fixed

assert(handle == `ada` && role == `admin`, `record destructuring`)
assert(first == 10 && rest == [20, 30, 40], `list spread and rest pattern`)
print(`promoted={handle}:{role}, fixed={fixed}`)
```

## 4. Compound Types, `enum` Narrowing, and `or` Recovery

Model closed states with `enum`.
Narrow variants safely with `if value is Variant(payload)`.
Represent optional values with `T?` and recover from missing values or errors with `or`.

```prpl
enum ParseOutcome {
    Valid(int),
    Rejected(text),
}

fn parse_port(raw: text): ParseOutcome {
    let n = raw as int or return ParseOutcome.Rejected(`not an integer`)
    if n < 1 || n > 65535 {
        return ParseOutcome.Rejected(`out of range`)
    }
    return ParseOutcome.Valid(n)
}

fn describe(outcome: ParseOutcome): text {
    if outcome is ParseOutcome.Valid(port) {
        return `port:{port}`
    }
    if outcome is ParseOutcome.Rejected(reason) {
        return `err:{reason}`
    }
    return `unknown`
}

fn find_label(flag: bool): text? {
    if flag {
        return `ready`
    }
    return null
}

let ok = parse_port(`443`)
let bad = parse_port(`99999`)
let label = find_label(false) or `fallback`

assert(describe(ok) == `port:443`, `valid enum branch`)
assert(describe(bad) == `err:out of range`, `rejected enum branch`)
assert(label == `fallback`, `optional fallback with or`)
print(describe(ok), describe(bad), label)
```

### Explicit Primitive Conversions and Collections

Primitive conversions never fail silently. Supply a default with `or` or return early.

```prpl
use `std/json`
use `std/map`
use `std/set`

let parsed_int = `4096` as int or 0
let bad_int = `not-a-number` as int or -1
let parsed_float = float(parsed_int) / 1000.0
let tags = set.from_list([`eu`, `sepa`, `eu`, `fast`])
let summary = map.set(map.set(map.new(), `limit`, parsed_int), `tags`, tags)

assert(parsed_int == 4096 && bad_int == -1, `safe fallible int conversion`)
assert(parsed_float > 4.0, `explicit int-to-float conversion`)
print(json.format(summary))
```

## 5. Pipes (`|>`) and Comprehensions (`for ... yield`)

Build mutation-free data pipelines by combining `yield` generators with the pipe operator `|>`.
Wrap allocations in `mem.limit(...) { ... } or fallback` when bounding memory.

```prpl
use `std/mem`

fn numbers(limit: int): yield int {
    for i in 1..=limit {
        yield i
    }
}

let top_squares = numbers(12)
    |> filter(x => x % 2 == 0)
    |> map(x => x * x)
    |> take(4)
    |> collect()

let doubled = mem.limit(14<MB>) {
    return for n in top_squares {
        yield n * 2
    }
} or []

assert(top_squares == [4, 16, 36, 64], `lazy pipe pipeline`)
assert(doubled == [8, 32, 72, 128], `bounded comprehension`)
print(top_squares, doubled)
```

## 6. ISO Standards and Temporal Validation (`std/iso`, `std/time`)

Validate timestamps, countries, currencies, IBANs, BICs, emails, UUIDs, and SemVer strings without external services.
Invalid inputs return `ValidationError` so callers recover cleanly with `or`.

```prpl
use `std/iso`
use `std/time`

let ts_ms = time.parse_rfc3339(`2026-12-20T09:30:00+02:00`) or exit `bad timestamp`
let utc = time.format_rfc3339(time.from_unix_secs(time.to_unix_secs(ts_ms)))
let iso_day = time.format_date(ts_ms)
let bad_day = time.parse_rfc3339(`2023-02-29T00:00:00Z`)

let euro = iso.currency_info(`EUR`) or exit `missing currency`
let iban = iso.iban_info(`DE89 3704 0044 0532 0130 00`) or exit `bad iban`
let mail = iso.email_info(`Billing@EXAMPLE.COM`) or exit `bad email`
let cmp = iso.semver_compare(`1.0.0-alpha.8`, `1.0.0-alpha.10`) or exit `bad semver`

assert(utc == `2026-12-20T07:30:00Z` && iso_day == `2026-12-20`, `RFC 3339 UTC`)
assert(bad_day is ValidationError, `invalid leap day rejected`)
assert((euro.minor_units or -1) == 2 && iban.country == `DE`, `ISO currency and IBAN`)
assert(mail.domain == `example.com` && cmp == -1, `email normalization and SemVer`)
print(utc, euro.code, iban.country, mail.domain, cmp)
```

For full financial ledger and physics benchmarks, run these repository examples:

```bash
prpl test examples/finance_ledger/finance_test.prpl
prpl test examples/classical_mechanics/mechanics_test.prpl
```
