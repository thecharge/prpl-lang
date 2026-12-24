# Types, conversions, and validation

## 1. Check an invoice before settlement

Run the four sample invoices from the repository root.
The fixture uses fixed exchange rates for repeatable results.

```bash
prpl test examples/finance_ledger/finance_test.prpl
prpl run examples/finance_ledger/main.prpl
```

The example totals `29381.318534244553` euros. The tests compare the result with a separate Python Decimal calculation.
Both ledger columns use the same settlement amount. Their agreement alone cannot verify the calculation.

The validator checks the IBAN checksum, BIC format, a simple email address, currency membership and a positive timestamp.
It requires uppercase currency codes because those codes also select exchange rates.
A missing or nonpositive rate stops settlement.

```prpl
use `std/iso`
use `std/map`
use `std/time`

export fn validate_invoice(inv: record): bool {
    let iban = `{map.get(inv, `iban`) or ``}`
    let ccy = `{map.get(inv, `currency`) or ``}`
    let email = `{map.get(inv, `counterparty_email`) or ``}`
    let ts = `{map.get(inv, `issued_at`) or ``}`
    let bic = `{map.get(inv, `bic`) or ``}`
    if iso.iban_info(iban) is ValidationError {
        return false
    }
    if iso.bic_info(bic) is ValidationError {
        return false
    }
    if iso.email(email) is ValidationError {
        return false
    }
    let unit = iso.currency_info(ccy) or return false
    if unit.code != ccy {
        return false
    }
    let parsed_ts = time.parse_rfc3339(ts) or return false
    return parsed_ts > 0
}
```

To compare native PRPL and Python on 10,000 settlements, run `python3 examples/finance_ledger/bench_finance.py`.
This repeats four invoices 2,500 times. The benchmark records a local timing and checks the total to twelve decimal places.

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

## 4. Select a country and inspect its currency history

Use `iso.country_code` to normalize spelling and `iso.country` to check assignment.
For example, the normalizer accepts `ZZ` and the lookup returns a `ValidationError`.
The same distinction applies to `iso.currency` and `iso.currency_info`.

```prpl
use `std/iso`
let bg = iso.country(iso.CountryCode.BG) or exit
let euro = iso.currency_info(iso.CurrencyCode.EUR) or exit
let history = iso.country_currencies(bg.code) or exit
let yen = iso.currency_info(`JPY`) or exit
let gold = iso.currency_info(`XAU`) or exit
print(bg.name, bg.alpha3, bg.numeric)
print(euro.name, euro.minor_units)
for period in history {
    if period.currency == `BGN` {
        print(period.currency, period.to)
    }
}
print(yen.minor_units, gold.minor_units)
print(iso.countries().len, iso.currencies().len)
print(iso.country(`ZZ`) is ValidationError)
```

Bulgaria's history includes both the euro and the lev in January 2026.
Panama has two open intervals for PAB and USD.
Keep all matching rows when working with historical dates. Check `tender` before treating a row as legal tender.
An absent start or end date means the snapshot supplies no date for that boundary.

The offline tables use English names and currency histories from [Unicode CLDR 49](https://cldr.unicode.org/downloads/cldr-49).
See the [Unicode notice](../UNICODE-LICENSE) and the [complete running example](stdlib-reference.html#std-iso).

### Read individual parts

The following example keeps identifiers as text so the original digits survive.
The phone prefix identifies a numbering plan. Several countries can share one prefix.
The IBAN check verifies an assigned country and a checksum. The basic account number starts after the check digits.
The BIC check verifies its layout and country. Neither operation checks that a bank account exists.

```prpl
use `std/iso`
let phone = iso.phone(`+359888001234`) or exit
let iban = iso.iban_info(`DE89 3704 0044 0532 0130 00`) or exit
let bic = iso.bic_info(`cobadeffxxx`) or exit
let mail = iso.email_info(`Billing@EXAMPLE.COM`) or exit
let id = iso.uuid_info(`550e8400-e29b-41d4-a716-446655440000`) or exit
let url = iso.url_info(`https://example.test/one/two?currency=EUR#details`) or exit
let addr = iso.ip_info(`::ffff:192.0.2.1`) or exit
let release = iso.semver_info(`1.0.0-alpha.8+linux`) or exit
print(phone.calling_code, phone.national)
print(iban.country, iban.check_digits, iban.bban)
print(bic.institution, bic.country, bic.location, bic.branch)
print(mail.local, mail.domain)
print(id.version, id.variant)
print(url.scheme, url.authority, url.path, url.query, url.fragment)
print(addr.version, addr.bytes)
print(release.major, release.minor, release.patch, release.prerelease, release.build)
print(iso.semver_compare(`1.0.0-alpha.8`, `1.0.0-alpha.10`) or exit)
```

The email result keeps `Billing` and lowercases the domain.
The UUID parser accepts versions 1 through 8 with variant bits `10`.
The URL parser preserves escapes. It returns an empty query for a trailing question mark and `null` for no question mark.
The address has 16 bytes because the IPv4 suffix belongs to an IPv6 address.
The last line prints `-1` because prerelease number 8 comes before 10.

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
