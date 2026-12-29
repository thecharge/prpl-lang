# `std/time`

RFC 3339 timestamps, calendar dates, time zones, durations, and monotonic clocks.

## When to use

Use `std/time` for timestamps, calendar arithmetic, and latency measurements.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `instant` | `time.instant(value: int, unit: text): Instant or ValidationError` | Convert ns, us, ms, s, min, h or d to exact epoch_ms. Reject fractional milliseconds and overflow. |
| `duration` | `time.duration(value: int, unit: text): Duration or ValidationError` | Store an exact elapsed_ms interval. One d always means 24 hours. |
| `plain_date` | `time.plain_date(raw: text): PlainDate or ValidationError` | Read YYYY-MM-DD into year, month and day without a time zone. |
| `plain_time` | `time.plain_time(raw: text): PlainTime or ValidationError` | Read HH:MM:SS with optional one to three fractional digits into hour, minute, second and millis. |
| `plain_datetime` | `time.plain_datetime(raw: text): PlainDateTime or ValidationError` | Join a date and time with T. The local_ms field counts wall-clock milliseconds from local 1970-01-01. |
| `zoned` | `time.zoned(ms: int, zone: text): ZonedDateTime or ValidationError` | Read epoch_ms, zone, offset_seconds, local_ms and civil fields for UTC years 1970 through 2100. |
| `resolve` | `time.resolve(local_ms: int, zone: text, policy: text): int or ValidationError` | Resolve local clock fields with reject, earlier or later when a clock skips or repeats. |
| `add_calendar_days` | `time.add_calendar_days(ms: int, days: int, zone: text, policy: text): int or ValidationError` | Advance a local date and resolve its original clock reading using reject, earlier or later. |
| `format` | `time.format(ms: int, zone: text, pattern: text): text or ValidationError` | Render local %Y-%m-%d %H:%M:%S.%L %z fields. Use %% for a literal percent. |
| `parse` | `time.parse(raw: text, zone: text, pattern: text, policy: text): int or ValidationError` | Parse local fields with midnight defaults. An explicit offset must match the zone. Error positions count UTF-8. |
| `parse_rfc3339` | `time.parse_rfc3339(raw: text): int or ValidationError` | Parse an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SSZ` or offset) into UTC Unix milliseconds. |
| `parse_date` | `time.parse_date(raw: text): int or ValidationError` | Parse an ISO 8601 calendar date (`YYYY-MM-DD`) into UTC midnight Unix milliseconds. |
| `format_rfc3339` | `time.format_rfc3339(ms: int): text` | Format UTC Unix milliseconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`). |
| `format_date` | `time.format_date(ms: int): text` | Format UTC Unix milliseconds as ISO 8601 date (`YYYY-MM-DD`). |
| `sample` | `time.sample(): ClockSample` | Read host time first. With an NTP endpoint, inspect source, synchronized, reason and uncertainty_us before using epoch_ms. |
| `utc_now_ms` | `time.utc_now_ms(): int` | Return current UTC wall-clock Unix epoch milliseconds. |
| `utc_now_ns` | `time.utc_now_ns(): int` | Return current UTC wall-clock Unix epoch nanoseconds. |
| `monotonic_ns` | `time.monotonic_ns(): int` | Return monotonic clock nanoseconds for elapsed timing (never jumps backward). |
| `from_ms` | `time.from_ms(ms: int): int` | Keep a millisecond value unchanged. |
| `from_mins` | `time.from_mins(minutes: int): int` | Convert minutes to milliseconds, saturating on overflow. |
| `add_days` | `time.add_days(ms: int, days: int): int or ValidationError` | Shift a UTC timestamp by whole days. Reject an unrepresentable result. |
| `from_secs` | `time.from_secs(secs: int): int` | Convert seconds to milliseconds. |
| `from_hours` | `time.from_hours(hours: int): int` | Convert hours to milliseconds. |
| `from_days` | `time.from_days(days: int): int` | Convert days to milliseconds. |
| `add_ms` | `time.add_ms(ts_ms: int, delta_ms: int): int` | Add a millisecond duration to a UTC Unix millisecond timestamp. |
| `diff_ms` | `time.diff_ms(a_ms: int, b_ms: int): int` | Compute signed millisecond difference `a_ms - b_ms`. |
| `from_unix_secs` | `time.from_unix_secs(secs: int): int` | Convert Unix epoch seconds to Unix epoch milliseconds. |
| `to_unix_secs` | `time.to_unix_secs(ms: int): int` | Convert Unix epoch milliseconds to floor Unix epoch seconds. |
| `year` | `time.year(ms: int): int` | Extract proleptic Gregorian UTC year from Unix milliseconds. |
| `month` | `time.month(ms: int): int` | Extract UTC month (`1..12`) from Unix milliseconds. |
| `day` | `time.day(ms: int): int` | Extract UTC day of month (`1..31`) from Unix milliseconds. |
| `hour` | `time.hour(ms: int): int` | Extract UTC hour (`0..23`) from Unix milliseconds. |
| `minute` | `time.minute(ms: int): int` | Extract UTC minute (`0..59`) from Unix milliseconds. |
| `second` | `time.second(ms: int): int` | Extract UTC second (`0..59`) from Unix milliseconds. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid date strings or unknown time zones return `ValidationError`.
- **Complexity:** All clock and calendar operations run in `O(1)` time.

## Runnable example

```prpl
use `std/time`
let ms = time.parse_date(`2026-12-29`) or exit `invalid date`
let next = time.add_days(ms, 1) or exit `add_days failed`
assert(time.format_date(next) == `2026-12-30`, `adds one calendar day`)
print(time.format_date(next))
```

Back to [Standard Library Index](index.md).
