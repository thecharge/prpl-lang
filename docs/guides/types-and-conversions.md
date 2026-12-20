# Types, Conversions, and Validation Guide

PRPL separates exact numbers, physical units, dates, and ISO strings so bugs fail early.
All examples below run identically on the VM, native C11, LLVM, and embedded backends.
See the full runnable source in `examples/types_and_conversions/main.prpl`.

## 1. Exact Base-10 Money Calculations (`std/decimal`)

Binary floats lose precision on base-10 decimals (`0.1 + 0.2 != 0.3`).
Use `std/decimal` for invoices, taxes, and penny-exact splits.

```prpl
use "std/decimal"

let unit_price = decimal.parse("19.99") or exit
let subtotal   = decimal.mul(unit_price, decimal.from_int(3)) or exit
let vat        = decimal.round(decimal.mul(subtotal, "0.20") or exit, 2) or exit
let total      = decimal.add(subtotal, vat) or exit

// Split $100.00 three ways with zero lost cents.
let share      = decimal.div("100.00", "3", 2) or exit
let two_shares = decimal.mul(share, "2") or exit
let last_share = decimal.sub("100.00", two_shares) or exit
// subtotal=59.97, vat=11.99, total=71.96, split=33.33 + 33.33 + 33.34 = 100.00
```

## 2. Physical Unit Conversions (`N` to `kg`, `°C` to `°F`, `km` to `m`)

PRPL checks physical units at compile time (`E012`) and erases them to native floats at runtime.
Write explicit conversion functions so every scale factor is visible and checked.

```prpl
// Convert Celsius to Fahrenheit and Kelvin.
fn celsius_to_fahrenheit(c: float): float { return c * 9.0 / 5.0 + 32.0 }
fn celsius_to_kelvin(c: float): float     { return c + 273.15 }

// Convert Newtons (kg*m/s^2) to mass in kg under standard gravity.
fn newtons_to_kg(force: float<kg*m/s^2>): float<kg> {
    let g = 9.80665<m/s^2>
    return force / g
}

// Convert kilometers to meters explicitly.
fn km_to_m(km: float<km>): float<m> {
    return km * 1000.0<m/km>
}
```

## 3. Temporal Conversions and Validation (`std/time`)

`std/time` separates monotonic clocks (`monotonic_ns`) from UTC wall clocks (`utc_now_ms`).
Invalid calendar dates such as `"2023-02-29"` return `ValidationError` and recover with `or`.

```prpl
use "std/time"

let ts_ms   = time.parse_rfc3339("2026-12-20T09:30:00+02:00") or exit
let unix_s  = time.to_unix_secs(ts_ms)
let utc     = time.format_rfc3339(time.from_unix_secs(unix_s))
let iso_day = time.format_date(ts_ms)
// utc = "2026-12-20T07:30:00Z", iso_day = "2026-12-20"
```

## 4. Built-in ISO Domain Validation (`std/iso`)

Use `std/iso` instead of hand-written regexes for everyday business identifiers.

```prpl
use "std/iso"

let email = iso.email("Billing@SNDV.xyz") or exit
let phone = iso.e164("+4930123456") or exit
let iban  = iso.iban("DE89 3704 0044 0532 0130 00") or exit
let bad   = iso.iban("DE89370400440532013001") or "REJECTED"
// email="Billing@sndv.xyz", iban="DE89370400440532013000", bad="REJECTED"
```

## 5. Collection and JSON Conversions (`std/set`, `std/map`, `std/json`)

Convert lists to deduplicated sets, build ordered maps, and serialize directly to JSON.

```prpl
use "std/set"
use "std/map"
use "std/json"

let tags    = set.from_list(["eu", "sepa", "eu", "fast"])
let summary = map.set(map.set(map.new(), "currency", "EUR"), "tags", tags)
print(json.format(summary))
// {"currency":"EUR","tags":["eu","sepa","fast"]}
```
