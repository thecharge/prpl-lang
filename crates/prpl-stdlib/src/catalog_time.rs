//! Canonical `std/time` catalog member specifications.

use crate::catalog::{StdMemberSpec, std_m};

pub(crate) const TIME_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse_rfc3339",
        "time.parse_rfc3339(raw: text): int or ValidationError",
        "Parse an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SSZ` or offset) into UTC Unix milliseconds.",
    ),
    std_m(
        "parse_date",
        "time.parse_date(raw: text): int or ValidationError",
        "Parse an ISO 8601 calendar date (`YYYY-MM-DD`) into UTC midnight Unix milliseconds.",
    ),
    std_m(
        "format_rfc3339",
        "time.format_rfc3339(ms: int): text",
        "Format UTC Unix milliseconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).",
    ),
    std_m(
        "format_date",
        "time.format_date(ms: int): text",
        "Format UTC Unix milliseconds as ISO 8601 date (`YYYY-MM-DD`).",
    ),
    std_m(
        "utc_now_ms",
        "time.utc_now_ms(): int",
        "Return current UTC wall-clock Unix epoch milliseconds.",
    ),
    std_m(
        "utc_now_ns",
        "time.utc_now_ns(): int",
        "Return current UTC wall-clock Unix epoch nanoseconds.",
    ),
    std_m(
        "monotonic_ns",
        "time.monotonic_ns(): int",
        "Return monotonic clock nanoseconds for elapsed timing (never jumps backward).",
    ),
    std_m(
        "from_secs",
        "time.from_secs(secs: int): int",
        "Convert seconds to milliseconds.",
    ),
    std_m(
        "from_hours",
        "time.from_hours(hours: int): int",
        "Convert hours to milliseconds.",
    ),
    std_m(
        "from_days",
        "time.from_days(days: int): int",
        "Convert days to milliseconds.",
    ),
    std_m(
        "add_ms",
        "time.add_ms(ts_ms: int, delta_ms: int): int",
        "Add a millisecond duration to a UTC Unix millisecond timestamp.",
    ),
    std_m(
        "diff_ms",
        "time.diff_ms(a_ms: int, b_ms: int): int",
        "Compute signed millisecond difference `a_ms - b_ms`.",
    ),
    std_m(
        "from_unix_secs",
        "time.from_unix_secs(secs: int): int",
        "Convert Unix epoch seconds to Unix epoch milliseconds.",
    ),
    std_m(
        "to_unix_secs",
        "time.to_unix_secs(ms: int): int",
        "Convert Unix epoch milliseconds to floor Unix epoch seconds.",
    ),
    std_m(
        "year",
        "time.year(ms: int): int",
        "Extract proleptic Gregorian UTC year from Unix milliseconds.",
    ),
    std_m(
        "month",
        "time.month(ms: int): int",
        "Extract UTC month (`1..12`) from Unix milliseconds.",
    ),
    std_m(
        "day",
        "time.day(ms: int): int",
        "Extract UTC day of month (`1..31`) from Unix milliseconds.",
    ),
    std_m(
        "hour",
        "time.hour(ms: int): int",
        "Extract UTC hour (`0..23`) from Unix milliseconds.",
    ),
    std_m(
        "minute",
        "time.minute(ms: int): int",
        "Extract UTC minute (`0..59`) from Unix milliseconds.",
    ),
    std_m(
        "second",
        "time.second(ms: int): int",
        "Extract UTC second (`0..59`) from Unix milliseconds.",
    ),
];
