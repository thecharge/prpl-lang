//! Pure-PRPL temporal primitives (`std/time`): RFC 3339 / ISO 8601 parsing & formatting,
//! O(1) civil calendar arithmetic (Howard Hinnant algorithm), duration helpers, and
//! separated monotonic vs UTC wall-clock accessors.

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::sync::OnceLock;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub mod temporal;
pub mod zones;

const MS_PER_SEC: i64 = 1_000;
const MS_PER_MIN: i64 = 60 * MS_PER_SEC;
const MS_PER_HOUR: i64 = 60 * MS_PER_MIN;
const MS_PER_DAY: i64 = 24 * MS_PER_HOUR;

/// Add whole UTC days. Only the final timestamp must fit a signed millisecond count.
pub fn add_days(ms: i64, days: i64) -> Result<i64, &'static str> {
    let result = i128::from(ms) + i128::from(days) * i128::from(MS_PER_DAY);
    i64::try_from(result).map_err(|_| prpl_diag::native::TIME_OVERFLOW)
}

/// Civil UTC calendar date-time components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivilParts {
    /// Proleptic Gregorian year.
    pub year: i64,
    /// Month `1..=12`.
    pub month: u8,
    /// Day of month `1..=31`.
    pub day: u8,
    /// Hour `0..=23`.
    pub hour: u8,
    /// Minute `0..=59`.
    pub minute: u8,
    /// Second `0..=59`.
    pub second: u8,
    /// Millisecond `0..=999`.
    pub millis: u16,
}

/// True when `year` is a proleptic Gregorian leap year.
#[must_use]
pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Number of days in `(year, month)` (`month` in `1..=12`).
#[must_use]
pub fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// ISO-8601 weekday for UTC Unix milliseconds (`1` = Monday .. `7` = Sunday).
#[must_use]
pub fn weekday(ms: i64) -> u8 {
    let days = ms.div_euclid(MS_PER_DAY);
    u8::try_from((days + 3).rem_euclid(7) + 1).unwrap_or(1)
}

/// 1-based ordinal day of year (`1..=366`) for UTC Unix milliseconds.
#[must_use]
pub fn day_of_year(ms: i64) -> u16 {
    let p = parts_from_unix_ms(ms);
    let diff = days_from_civil(p.year, p.month, p.day) - days_from_civil(p.year, 1, 1) + 1;
    u16::try_from(diff).unwrap_or(1)
}

/// Add calendar months to UTC Unix milliseconds, clamping the day to month length.
pub fn add_months(ms: i64, months: i64) -> Result<i64, &'static str> {
    let p = parts_from_unix_ms(ms);
    let rem_ms = ms.rem_euclid(MS_PER_DAY);
    let total = i128::from(p.year) * 12 + i128::from(p.month - 1) + i128::from(months);
    let ny = i64::try_from(total.div_euclid(12)).map_err(|_| prpl_diag::native::TIME_OVERFLOW)?;
    let nm = u8::try_from(total.rem_euclid(12) + 1).unwrap_or(1);
    let nd = p.day.min(days_in_month(ny, nm));
    let out = i128::from(days_from_civil(ny, nm, nd)) * i128::from(MS_PER_DAY) + i128::from(rem_ms);
    i64::try_from(out).map_err(|_| prpl_diag::native::TIME_OVERFLOW)
}

/// Add calendar years to UTC Unix milliseconds, clamping Feb 29 to Feb 28 on non-leap years.
pub fn add_years(ms: i64, years: i64) -> Result<i64, &'static str> {
    let months = years
        .checked_mul(12)
        .ok_or(prpl_diag::native::TIME_OVERFLOW)?;
    add_months(ms, months)
}

/// Convert proleptic Gregorian `(year, month, day)` to days since `1970-01-01`.
#[must_use]
pub fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert days since `1970-01-01` to proleptic Gregorian `(year, month, day)`.
#[must_use]
pub fn civil_from_days(z: i64) -> (i64, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (
        year,
        u8::try_from(m).unwrap_or(1),
        u8::try_from(d).unwrap_or(1),
    )
}

/// Decompose UTC Unix milliseconds into `CivilParts`.
#[must_use]
pub fn parts_from_unix_ms(ms: i64) -> CivilParts {
    let days = ms.div_euclid(MS_PER_DAY);
    let rem_ms = ms.rem_euclid(MS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = u8::try_from(rem_ms / MS_PER_HOUR).unwrap_or(0);
    let rem_ms = rem_ms % MS_PER_HOUR;
    let minute = u8::try_from(rem_ms / MS_PER_MIN).unwrap_or(0);
    let rem_ms = rem_ms % MS_PER_MIN;
    let second = u8::try_from(rem_ms / MS_PER_SEC).unwrap_or(0);
    let millis = u16::try_from(rem_ms % MS_PER_SEC).unwrap_or(0);
    CivilParts {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis,
    }
}

fn parse_digits(bytes: &[u8], start: usize, len: usize) -> Option<i64> {
    if start + len > bytes.len() {
        return None;
    }
    let mut acc: i64 = 0;
    for &b in &bytes[start..start + len] {
        if !b.is_ascii_digit() {
            return None;
        }
        acc = acc * 10 + i64::from(b - b'0');
    }
    Some(acc)
}

fn validate_ymd(year: i64, month: i64, day: i64) -> Option<(i64, u8, u8)> {
    let m = u8::try_from(month).ok()?;
    let d = u8::try_from(day).ok()?;
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(year, m) {
        return None;
    }
    Some((year, m, d))
}

/// Parse an ISO 8601 calendar date (`YYYY-MM-DD`) into UTC midnight Unix milliseconds.
pub fn parse_date(raw: &str) -> Result<i64, &'static str> {
    let err = prpl_diag::native::INVALID_ISO8601_DATE;
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(err);
    }
    let year = parse_digits(bytes, 0, 4).ok_or(err)?;
    let month = parse_digits(bytes, 5, 2).ok_or(err)?;
    let day = parse_digits(bytes, 8, 2).ok_or(err)?;
    let (y, m, d) = validate_ymd(year, month, day).ok_or(err)?;
    Ok(days_from_civil(y, m, d) * MS_PER_DAY)
}

fn parse_frac_ms(bytes: &[u8], pos: &mut usize) -> Result<i64, &'static str> {
    let err = prpl_diag::native::INVALID_RFC3339_TIMESTAMP;
    if *pos >= bytes.len() || bytes[*pos] != b'.' {
        return Ok(0);
    }
    *pos += 1;
    let start = *pos;
    let mut ms: i64 = 0;
    let mut scale: i64 = 100;
    while *pos < bytes.len() && bytes[*pos].is_ascii_digit() {
        if scale > 0 {
            ms += i64::from(bytes[*pos] - b'0') * scale;
            scale /= 10;
        }
        *pos += 1;
    }
    if *pos == start {
        return Err(err);
    }
    Ok(ms)
}

fn parse_tz_offset_ms(bytes: &[u8], pos: usize) -> Result<i64, &'static str> {
    let err = prpl_diag::native::INVALID_RFC3339_TIMESTAMP;
    if pos == bytes.len() - 1 && (bytes[pos] == b'Z' || bytes[pos] == b'z') {
        return Ok(0);
    }
    if pos + 6 != bytes.len() || bytes[pos + 3] != b':' {
        return Err(err);
    }
    let sign = match bytes[pos] {
        b'+' => 1_i64,
        b'-' => -1_i64,
        _ => return Err(err),
    };
    let oh = parse_digits(bytes, pos + 1, 2).ok_or(err)?;
    let om = parse_digits(bytes, pos + 4, 2).ok_or(err)?;
    if oh > 23 || om > 59 {
        return Err(err);
    }
    Ok(sign * (oh * MS_PER_HOUR + om * MS_PER_MIN))
}

fn parse_hms_ms(bytes: &[u8]) -> Result<i64, &'static str> {
    let err = prpl_diag::native::INVALID_RFC3339_TIMESTAMP;
    if bytes[13] != b':' || bytes[16] != b':' {
        return Err(err);
    }
    let hour = parse_digits(bytes, 11, 2).ok_or(err)?;
    let minute = parse_digits(bytes, 14, 2).ok_or(err)?;
    let second = parse_digits(bytes, 17, 2).ok_or(err)?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(err);
    }
    Ok(hour * MS_PER_HOUR + minute * MS_PER_MIN + second * MS_PER_SEC)
}

/// Parse an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.fff](Z|+HH:MM|-HH:MM)`) into UTC Unix ms.
pub fn parse_rfc3339(raw: &str) -> Result<i64, &'static str> {
    let err = prpl_diag::native::INVALID_RFC3339_TIMESTAMP;
    let bytes = raw.as_bytes();
    if bytes.len() < 20 || !matches!(bytes[10], b'T' | b't' | b' ') {
        return Err(err);
    }
    let date_ms = parse_date(&raw[..10]).map_err(|_| err)?;
    let hms_ms = parse_hms_ms(bytes)?;
    let mut pos = 19;
    let frac_ms = parse_frac_ms(bytes, &mut pos)?;
    let offset_ms = parse_tz_offset_ms(bytes, pos)?;
    Ok(date_ms + hms_ms + frac_ms - offset_ms)
}

/// Format UTC Unix milliseconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ` or `.fffZ`).
#[must_use]
pub fn format_rfc3339(ms: i64) -> String {
    let p = parts_from_unix_ms(ms);
    if p.millis == 0 {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            p.year, p.month, p.day, p.hour, p.minute, p.second
        )
    } else {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            p.year, p.month, p.day, p.hour, p.minute, p.second, p.millis
        )
    }
}

/// Format UTC Unix milliseconds as an ISO 8601 date (`YYYY-MM-DD`).
#[must_use]
pub fn format_date(ms: i64) -> String {
    let p = parts_from_unix_ms(ms);
    format!("{:04}-{:02}-{:02}", p.year, p.month, p.day)
}

/// Current UTC Unix epoch wall-clock time in milliseconds.
#[must_use]
pub fn utc_now_ms() -> i64 {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        use std::sync::atomic::{AtomicI64, Ordering};
        static WASM_MS: AtomicI64 = AtomicI64::new(1_766_300_000_000);
        WASM_MS.fetch_add(1, Ordering::Relaxed)
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
    }
}

/// Current UTC Unix epoch wall-clock time in nanoseconds.
#[must_use]
pub fn utc_now_ns() -> i64 {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        utc_now_ms().saturating_mul(1_000_000)
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        i64::try_from(dur.as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Monotonic elapsed nanoseconds since process start (never jumps backward).
#[must_use]
pub fn monotonic_ns() -> i64 {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        use std::sync::atomic::{AtomicI64, Ordering};
        static WASM_MONO: AtomicI64 = AtomicI64::new(1_000);
        WASM_MONO.fetch_add(1_000, Ordering::Relaxed)
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        static START: OnceLock<Instant> = OnceLock::new();
        let origin = START.get_or_init(Instant::now);
        i64::try_from(origin.elapsed().as_nanos()).unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_and_date_round_trip_boundaries_and_errors() {
        let ts = parse_rfc3339("2026-12-20T07:30:00Z").expect("valid utc");
        assert_eq!(format_rfc3339(ts), "2026-12-20T07:30:00Z");
        assert_eq!(format_date(ts), "2026-12-20");

        let offset = parse_rfc3339("2026-12-20T09:30:00+02:00").expect("valid offset");
        assert_eq!(offset, ts);

        let leap = parse_date("2024-02-29").expect("leap day");
        assert_eq!(format_date(leap), "2024-02-29");
        assert_eq!(parse_date("1970-01-01").expect("epoch"), 0);
        assert_eq!(format_date(-MS_PER_DAY), "1969-12-31");

        assert!(parse_date("2023-02-29").is_err());
        assert!(parse_date("1900-02-29").is_err());
        assert!(parse_date("2026-13-01").is_err());
        assert!(parse_rfc3339("2026-12-20T25:00:00Z").is_err());
        assert!(parse_rfc3339("not-a-timestamp").is_err());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wall_clock_units_and_monotonic_progress() {
    let before = utc_now_ms();
    let now = utc_now_ns();
    let after = utc_now_ms();
    assert!(now > 0 && (before..=after).contains(&(now / 1_000_000)));
    let first = monotonic_ns();
    std::thread::sleep(std::time::Duration::from_millis(1));
    assert!(first >= 0 && monotonic_ns() > first);
}
