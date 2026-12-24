//! Checked conversions and reversible civil time patterns.
use super::{MS_PER_DAY, MS_PER_HOUR, MS_PER_MIN, MS_PER_SEC, zones};
use prpl_diag::native;
use std::fmt::Write as _;

/// Validation path and catalog message.
pub type Failure = (String, &'static str);

/// Convert a signed instant or fixed duration to exact milliseconds.
pub fn exact_ms(value: i64, unit: &str) -> Result<i64, &'static str> {
    let factor = match unit {
        "ns" => -1_000_000,
        "us" => -1000,
        "ms" => 1,
        "s" => MS_PER_SEC,
        "min" => MS_PER_MIN,
        "h" => MS_PER_HOUR,
        "d" => MS_PER_DAY,
        _ => return Err(native::TIME_UNIT),
    };
    if factor < 0 {
        if value % factor != 0 {
            return Err(native::LOSSY_TIME_CONVERSION);
        }
        return Ok(value / -factor);
    }
    value.checked_mul(factor).ok_or(native::TIME_OVERFLOW)
}

fn clock(h: i64, m: i64, s: i64, ms: i64) -> Result<i64, &'static str> {
    if h > 23 || m > 59 || s > 59 {
        return Err(native::TIME_CLOCK);
    }
    Ok(h * MS_PER_HOUR + m * MS_PER_MIN + s * MS_PER_SEC + ms)
}

/// Read an ISO clock without a time zone. Reject precision beyond milliseconds.
pub fn plain_time(raw: &str) -> Result<i64, &'static str> {
    let b = raw.as_bytes();
    if !matches!(b.len(), 8 | 10..=12) || b[2] != b':' || b[5] != b':' {
        return Err(native::TIME_CLOCK);
    }
    let digits = |i, n| super::parse_digits(b, i, n).ok_or(native::TIME_CLOCK);
    let ms = match b.get(8) {
        None => 0,
        Some(b'.') => digits(9, b.len() - 9)? * [100, 10, 1][b.len() - 10],
        _ => return Err(native::TIME_CLOCK),
    };
    clock(digits(0, 2)?, digits(3, 2)?, digits(6, 2)?, ms)
}

/// Read a date and a clock without interpreting either as a UTC instant.
pub fn plain_datetime(raw: &str) -> Result<i64, &'static str> {
    let (date, time) = raw.split_once('T').ok_or(native::TIME_INPUT)?;
    Ok(super::parse_date(date)? + plain_time(time)?)
}

const KEYS: &[u8] = b"YmdHMSLz";
const WIDTH: [usize; 8] = [4, 2, 2, 2, 2, 2, 3, 6];

fn pattern(
    pattern: &str,
    mut consume: impl FnMut(Option<usize>, char) -> Result<(), Failure>,
) -> Result<u16, Failure> {
    let mut chars = pattern.char_indices();
    let mut mask = 0;
    while let Some((pos, ch)) = chars.next() {
        if ch != '%' {
            consume(None, ch)?;
            continue;
        }
        let invalid = || (format!("pattern[{pos}]"), native::TIME_PATTERN);
        let (_, key) = chars.next().ok_or_else(invalid)?;
        if key == '%' {
            consume(None, key)?;
            continue;
        }
        let index = KEYS
            .iter()
            .position(|&b| char::from(b) == key)
            .ok_or_else(invalid)?;
        if mask & (1 << index) != 0 {
            return Err(invalid());
        }
        mask |= 1 << index;
        consume(Some(index), key)?;
    }
    if mask == 0 {
        return Err(("pattern[0]".to_owned(), native::TIME_PATTERN));
    }
    Ok(mask)
}

/// Format using local fields. Numeric offsets preserve the sign and exact minutes.
pub fn format(ms: i64, rows: zones::Timeline, fmt: &str) -> Result<String, Failure> {
    let east = zones::offset(ms, rows).map_err(|msg| ("epoch_ms".to_owned(), msg))?;
    let p = super::parts_from_unix_ms(ms + i64::from(east) * 1000);
    let values = [
        p.year,
        i64::from(p.month),
        i64::from(p.day),
        i64::from(p.hour),
        i64::from(p.minute),
        i64::from(p.second),
        i64::from(p.millis),
    ];
    let mut out = String::new();
    pattern(fmt, |index, ch| {
        match index {
            None => out.push(ch),
            Some(7) => {
                if east % 60 != 0 {
                    return Err(("offset".to_owned(), native::LOSSY_TIME_CONVERSION));
                }
                let sign = if east < 0 { '-' } else { '+' };
                write!(
                    out,
                    "{sign}{:02}:{:02}",
                    east.abs() / 3600,
                    east.abs() / 60 % 60
                )
                .unwrap();
            }
            Some(i) => write!(out, "{:0w$}", values[i], w = WIDTH[i]).unwrap(),
        }
        Ok(())
    })?;
    Ok(out)
}

fn fields(raw: &str, fmt: &str) -> Result<([i64; 8], u16), Failure> {
    let mut values = [0; 8];
    let mut pos = 0;
    let mask = pattern(fmt, |index, ch| {
        let invalid = || (format!("input[{pos}]"), native::TIME_INPUT);
        if let Some(i) = index {
            let bytes = raw
                .as_bytes()
                .get(pos..pos + WIDTH[i])
                .ok_or_else(invalid)?;
            values[i] = if i == 7 {
                super::parse_tz_offset_ms(bytes, 0)
                    .map_err(|_| ("offset".to_owned(), native::TIME_OFFSET))?
            } else {
                super::parse_digits(bytes, 0, WIDTH[i]).ok_or_else(invalid)?
            };
            pos += WIDTH[i];
        } else {
            if !raw.get(pos..).is_some_and(|s| s.starts_with(ch)) {
                return Err(invalid());
            }
            pos += ch.len_utf8();
        }
        Ok(())
    })?;
    if pos != raw.len() {
        return Err((format!("input[{pos}]"), native::TIME_INPUT));
    }
    if mask & 7 != 7 {
        return Err(("pattern".to_owned(), native::TIME_FIELDS));
    }
    Ok((values, mask))
}

/// Parse a local time with midnight defaults. An explicit offset selects one valid instant.
pub fn parse(raw: &str, rows: zones::Timeline, fmt: &str, policy: &str) -> Result<i64, Failure> {
    if !matches!(policy, "earlier" | "later" | "reject") {
        return Err(("policy".to_owned(), native::ZONE_POLICY));
    }
    let ([year, month, day, hour, minute, second, ms, east], mask) = fields(raw, fmt)?;
    let date = super::validate_ymd(year, month, day)
        .ok_or_else(|| ("date".to_owned(), native::INVALID_ISO8601_DATE))?;
    let wall = super::days_from_civil(date.0, date.1, date.2) * MS_PER_DAY
        + clock(hour, minute, second, ms).map_err(|e| ("time".to_owned(), e))?;
    if mask & 128 == 0 {
        return zones::resolve(wall, rows, policy).map_err(|e| ("local_ms".to_owned(), e));
    }
    let instant = wall - east;
    let back = zones::local(instant, rows).map_err(|e| ("epoch_ms".to_owned(), e))?;
    if back != wall {
        return Err(("offset".to_owned(), native::TIME_OFFSET));
    }
    Ok(instant)
}
