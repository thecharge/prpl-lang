//! Canonical `std/time` catalog member specifications.

use crate::catalog::{StdMemberSpec, std_m};

pub(crate) const TIME_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "instant",
        "time.instant(value: int, unit: text): Instant or ValidationError",
        "Convert ns, us, ms, s, min, h or d to exact epoch_ms. Reject fractional milliseconds and overflow.",
    ),
    std_m(
        "duration",
        "time.duration(value: int, unit: text): Duration or ValidationError",
        "Store an exact elapsed_ms interval. One d always means 24 hours.",
    ),
    std_m(
        "plain_date",
        "time.plain_date(raw: text): PlainDate or ValidationError",
        "Read YYYY-MM-DD into year, month and day without a time zone.",
    ),
    std_m(
        "plain_time",
        "time.plain_time(raw: text): PlainTime or ValidationError",
        "Read HH:MM:SS with optional one to three fractional digits into hour, minute, second and millis.",
    ),
    std_m(
        "plain_datetime",
        "time.plain_datetime(raw: text): PlainDateTime or ValidationError",
        "Join a date and time with T. The local_ms field counts wall-clock milliseconds from local 1970-01-01.",
    ),
    std_m(
        "zoned",
        "time.zoned(ms: int, zone: text): ZonedDateTime or ValidationError",
        "Read epoch_ms, zone, offset_seconds, local_ms and civil fields for UTC years 1970 through 2100.",
    ),
    std_m(
        "resolve",
        "time.resolve(local_ms: int, zone: text, policy: text): int or ValidationError",
        "Resolve local clock fields with reject, earlier or later when a clock skips or repeats.",
    ),
    std_m(
        "add_calendar_days",
        "time.add_calendar_days(ms: int, days: int, zone: text, policy: text): int or ValidationError",
        "Advance a local date and resolve its original clock reading using reject, earlier or later.",
    ),
    std_m(
        "format",
        "time.format(ms: int, zone: text, pattern: text): text or ValidationError",
        "Render local %Y-%m-%d %H:%M:%S.%L %z fields. Use %% for a literal percent.",
    ),
    std_m(
        "parse",
        "time.parse(raw: text, zone: text, pattern: text, policy: text): int or ValidationError",
        "Parse local fields with midnight defaults. An explicit offset must match the zone. Error positions count UTF-8 bytes from zero.",
    ),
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
        "sample",
        "time.sample(): ClockSample",
        "Read host time first. With an NTP endpoint, inspect source, synchronized, reason and uncertainty_us before using epoch_ms.",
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
        "from_ms",
        "time.from_ms(ms: int): int",
        "Keep a millisecond value unchanged.",
    ),
    std_m(
        "from_mins",
        "time.from_mins(minutes: int): int",
        "Convert minutes to milliseconds, saturating on overflow.",
    ),
    std_m(
        "add_days",
        "time.add_days(ms: int, days: int): int or ValidationError",
        "Shift a UTC timestamp by whole days. Reject an unrepresentable result.",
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
    std_m(
        "weekday",
        "time.weekday(ms: int): int",
        "Return ISO-8601 weekday (`1` = Monday .. `7` = Sunday) for UTC Unix milliseconds.",
    ),
    std_m(
        "day_of_year",
        "time.day_of_year(ms: int): int",
        "Return 1-based ordinal day of year (`1..366`) for UTC Unix milliseconds.",
    ),
    std_m(
        "is_leap_year",
        "time.is_leap_year(year: int): bool",
        "Return true when year is a Gregorian leap year.",
    ),
    std_m(
        "days_in_month",
        "time.days_in_month(year: int, month: int): int",
        "Return number of days in (year, month), or 0 if month is outside 1..12.",
    ),
    std_m(
        "add_months",
        "time.add_months(ms: int, months: int): int or ValidationError",
        "Add calendar months to UTC Unix milliseconds, clamping day to month length.",
    ),
    std_m(
        "add_years",
        "time.add_years(ms: int, years: int): int or ValidationError",
        "Add calendar years to UTC Unix milliseconds, clamping Feb 29 on non-leap years.",
    ),
    std_m(
        "sleep_ms",
        "time.sleep_ms(ms: int): void",
        "Sleep for ms milliseconds (yields cooperatively when running inside an async fiber).",
    ),
];
