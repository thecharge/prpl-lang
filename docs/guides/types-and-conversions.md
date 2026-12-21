# Types, Conversions, and Validation Guide

PRPL separates exact base-10 decimals, physical SI units, UTC timestamps, and ISO identifiers.
Every example below is a real runnable package tested on the VM, C11, and LLVM backends.

## 1. Exact 12-Decimal Financial Ledger (`examples/finance_ledger/`)

IEEE-754 binary floats cannot represent base-10 fractions exactly and drift across multi-currency ledgers.
PRPL's `std/decimal` uses 128-bit scaled integers with up to 28 fractional digits and zero drift.

The full package in `examples/finance_ledger/` settles multi-currency B2B invoices using real ECB FX reference rates (`EUR`, `USD`, `GBP`, `CHF`, `JPY`).
Each invoice is validated with `std/iso` (IBAN mod-97, ISO-4217, email) and `std/time` (RFC 3339).
Every settled record receives a sortable `iso.uuid_v7()` and reconciles to 12 decimal places.

```prpl
use `std/decimal`
use `std/iso`
use `std/map`
use `std/time`

export fn validate_invoice(inv: record): bool {
    let iban = `{map.get(inv, `iban`) or ``}`
    let ccy = `{map.get(inv, `currency`) or ``}`
    let email = `{map.get(inv, `counterparty_email`) or ``}`
    let ts = `{map.get(inv, `issued_at`) or ``}`
    if !iso.iban(iban) || !iso.currency(ccy) || !iso.email(email) {
        return false
    }
    let parsed_ts = time.parse_rfc3339(ts) or return false
    return parsed_ts > 0
}

export fn settle_invoice_12dp(inv: record, rates: record): record {
    let ccy = `{map.get(inv, `currency`) or `EUR`}`
    let rate = `{map.get(rates, ccy) or `1.000000000000`}`
    let vat_rate = `{map.get(inv, `vat_rate`) or `0`}`
    let disc_rate = `{map.get(inv, `discount_rate`) or `0`}`
    let subtotal = sum_lines_12dp(map.get(inv, `lines`) or [])
    let discount = decimal.round(decimal.mul(subtotal, disc_rate) or `0`, 12) or `0`
    let net = decimal.sub(subtotal, discount) or `0`
    let vat = decimal.round(decimal.mul(net, vat_rate) or `0`, 12) or `0`
    let total = decimal.add(net, vat) or `0`
    let eur_total = decimal.div(total, rate, 12) or `0`
    return {
        invoice_no: `{map.get(inv, `invoice_no`) or ``}`,
        tx_id: iso.uuid_v7(),
        currency: ccy,
        total: decimal.round(total, 12) or `0`,
        eur_total: eur_total,
    }
}
```

### Verified 12-Decimal Benchmark (`benchmarks/finance_ledger_receipt.json`)

Reconciling 10,000 multi-currency ECB invoices with full IBAN/ISO/RFC3339 validation and double-entry trial balance:

| Engine | Reconciled Debits (EUR, 12 dp) | Drift vs Exact | Time (10k invoices) | Throughput |
| --- | --- | --- | --- | --- |
| **PRPL `std/decimal` (125 KB native)** | `73453296.335611382500` | **`0.000000000000`** | **`61.09 ms`** | **`163,689 inv/s` (`2.35×`)** |
| Python `decimal.Decimal` (`libmpdec`) | `73453296.335611382500` | `0.000000000000` | `143.63 ms` | `69,621 inv/s` (`1.00×`) |
| IEEE-754 `f64` binary float | `73453296.335604697466` | `0.000006685034` (FAIL) | — | Rejected for billing |

Run it yourself:

```bash
prpl test examples/finance_ledger/finance_test.prpl
python3 examples/finance_ledger/bench_finance.py
```

## 2. Classical Mechanics & Physical Unit Conversions (`examples/classical_mechanics/`)

PRPL checks physical SI dimensions at compile time (`E012`).
Adding `<m>` to `<s>` or passing `<kg>` into a `<m/s>` parameter fails before compilation finishes.

### Explicit Unit Conversion Matrix

| Conversion | PRPL Function | Exact Factor / Formula |
| --- | --- | --- |
| Kilometers to meters | `km_to_m(km: float<km>): float<m>` | `km * 1000.0<m/km>` |
| `km/h` to `m/s` | `kmh_to_ms(v: float<km/h>): float<m/s>` | `v * (1000.0<m/km> / 3600.0<s/h>)` |
| Newtons to `kgf` | `newtons_to_kgf(f: float<kg*m/s^2>): float<kg>` | `f / 9.80665<m/s^2>` |
| Celsius to Fahrenheit | `celsius_to_fahrenheit(c: float): float` | `c * 9.0 / 5.0 + 32.0` |
| Celsius to Kelvin | `celsius_to_kelvin(c: float): float` | `c + 273.15` |
| Pascals to `atm` / `bar` | `pa_to_atm(p: float<kg/m/s^2>): float` | `p / 101325.0<kg/m/s^2>` |
| Joules to Watt-hours | `joules_to_wh(j: float<kg*m^2/s^2>): float` | `j / 3600.0<kg*m^2/s^2>` |

### Kinematics, Energy, and Orbital Mechanics Calculators

```prpl
// Projectile motion: range = v0^2 * sin(2*theta) / g
export fn projectile_range(v0: float<m/s>, angle_deg: float, g: float<m/s^2>): float<m> {
    let rad = angle_deg * 3.141592653589793 / 180.0
    return v0 * v0 * sin_rad(2.0 * rad) / g
}

// Newtonian dynamics: F = m*a, W = F*d, E_k = 0.5*m*v^2, P = W/dt
export fn newton_force(mass: float<kg>, accel: float<m/s^2>): float<kg*m/s^2> {
    return mass * accel
}

export fn kinetic_energy(mass: float<kg>, velocity: float<m/s>): float<kg*m^2/s^2> {
    return 0.5 * mass * velocity * velocity
}

export fn mechanical_power(work: float<kg*m^2/s^2>, dt: float<s>): float<kg*m^2/s^3> {
    return work / dt
}

// Orbital mechanics: v_orb = sqrt(GM / r), F_c = m * v^2 / r
export fn circular_orbital_velocity_ms(mu_m3_s2: float, radius_m: float): float<m/s> {
    return sqrt(mu_m3_s2 / radius_m) * 1.0<m/s>
}

export fn centripetal_force(mass: float<kg>, v: float<m/s>, r: float<m>): float<kg*m/s^2> {
    return mass * v * v / r
}
```

### Verified Physics Benchmark (`benchmarks/classical_mechanics_receipt.json`)

250,000 sweeps combining projectile range, vehicle kinetic energy (`km/h -> m/s`), and ISS-class LEO orbital velocity & centripetal force:

| Engine | Time (250k sweeps) | Throughput | Max Relative Error | Binary Size |
| --- | --- | --- | --- | --- |
| **PRPL LLVM (`--backend llvm --optimize`)** | **`4.69 ms`** | **`53.3M sweeps/s` (`22.18×`)** | **`4.51e-13`** | **`118 KB`** |
| Python `math` reference | `103.95 ms` | `2.40M sweeps/s` (`1.00×`) | baseline | CPython runtime |

Run it yourself:

```bash
prpl test examples/classical_mechanics/mechanics_test.prpl
python3 examples/classical_mechanics/bench_mechanics.py
```

## 3. Temporal Conversions and Validation (`std/time`)

`std/time` separates monotonic clocks (`monotonic_ns`) from UTC wall clocks (`utc_now_ms`).
Invalid calendar dates such as `` `2023-02-29` `` return `ValidationError` and recover cleanly with `or`.

```prpl
use `std/time`

let ts_ms   = time.parse_rfc3339(`2026-12-20T09:30:00+02:00`) or exit `bad timestamp`
let unix_s  = time.to_unix_secs(ts_ms)
let utc     = time.format_rfc3339(time.from_unix_secs(unix_s))
let iso_day = time.format_date(ts_ms)
// utc = `2026-12-20T07:30:00Z`, iso_day = `2026-12-20`
```

## 4. Built-in ISO Domain Validation (`std/iso`)

Use `std/iso` instead of hand-written regexes for everyday business identifiers.

```prpl
use `std/iso`

let email = iso.email(`Billing@SNDV.xyz`) or exit `bad email`
let phone = iso.e164(`+4930123456`) or exit `bad phone`
let iban  = iso.iban(`DE89 3704 0044 0532 0130 00`) or exit `bad iban`
let bad   = iso.iban(`DE89370400440532013001`) or `REJECTED`
let id    = iso.uuid_v7()
// email=`Billing@sndv.xyz`, iban=`DE89370400440532013000`, bad=`REJECTED`
```

## 5. Type-to-Type Conversions & Collections (`std/set`, `std/map`, `std/json`)

Primitive conversions are always explicit and recoverable with `or` defaults.

```prpl
use `std/json`
use `std/map`
use `std/set`

let parsed_int   = int(`4096`) or 0
let parsed_float = float(`3.14159`) or 0.0
let formatted    = `{parsed_int}:{parsed_float}`
let tags         = set.from_list([`eu`, `sepa`, `eu`, `fast`])
let summary      = map.set(map.set(map.new(), `currency`, `EUR`), `tags`, tags)
print(json.format(summary))
```
