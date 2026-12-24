//! Offline IANA 2026f transitions. UTC instants from 1970 through 2100 inclusive.
use prpl_diag::native;

mod data {
    include!("zones_generated.rs");
}

/// Sorted names pointing to shared, immutable transition tables.
pub use data::NAMES;
/// Each timeline contains UTC start seconds and offsets east of UTC in seconds.
pub use data::TABLES;

/// Exclusive end of the pinned transition snapshot.
pub const END_MS: i64 = 4_133_980_800_000;

/// Seconds and their corresponding UTC offsets.
pub type Timeline = &'static [(i64, i32)];

/// Locate a canonical name or link without consulting the local operating system.
pub fn timeline(name: &str) -> Result<Timeline, &'static str> {
    let i = NAMES
        .binary_search_by_key(&name, |row| row.0)
        .map_err(|_| native::UNKNOWN_TIME_ZONE)?;
    Ok(TABLES[NAMES[i].1])
}

/// Resolve a UTC instant to its signed offset east of Greenwich.
pub fn offset(ms: i64, rows: Timeline) -> Result<i32, &'static str> {
    if !(0..END_MS).contains(&ms) {
        return Err(native::ZONE_TIME_RANGE);
    }
    let i = rows.partition_point(|&(start, _)| start <= ms / 1000);
    rows.get(i.saturating_sub(1))
        .map(|row| row.1)
        .ok_or(native::ZONE_TIME_RANGE)
}

/// Convert UTC to a local civil reading, represented as milliseconds on the naive timeline.
pub fn local(ms: i64, rows: Timeline) -> Result<i64, &'static str> {
    Ok(ms + i64::from(offset(ms, rows)?) * 1000)
}

fn choose(
    earlier: i64,
    later: i64,
    policy: &str,
    error: &'static str,
) -> Result<i64, &'static str> {
    match policy {
        "earlier" => Ok(earlier),
        "later" => Ok(later),
        _ => Err(error),
    }
}

/// Map a civil reading to an instant. Earlier and later select in UTC order.
pub fn resolve(wall: i64, rows: Timeline, policy: &str) -> Result<i64, &'static str> {
    if !matches!(policy, "reject" | "earlier" | "later") {
        return Err(native::ZONE_POLICY);
    }
    if !(-super::MS_PER_DAY..END_MS + super::MS_PER_DAY).contains(&wall) {
        return Err(native::ZONE_TIME_RANGE);
    }
    let earliest = wall - super::MS_PER_DAY;
    let first = rows
        .partition_point(|&(t, _)| t * 1000 <= earliest)
        .saturating_sub(1);
    let mut found = None;
    for (i, &(t, seconds)) in rows.iter().enumerate().skip(first) {
        let start = t * 1000;
        if start > wall + super::MS_PER_DAY {
            break;
        }
        let end = rows.get(i + 1).map_or(END_MS, |next| next.0 * 1000);
        let candidate = wall - i64::from(seconds) * 1000;
        if (start..end).contains(&candidate) {
            if let Some(prior) = found {
                return choose(prior, candidate, policy, native::AMBIGUOUS_LOCAL_TIME);
            }
            found = Some(candidate);
        } else if candidate < start && i > 0 {
            let alternative = wall - i64::from(rows[i - 1].1) * 1000;
            if alternative >= start {
                return choose(candidate, alternative, policy, native::MISSING_LOCAL_TIME);
            }
        }
    }
    found.ok_or(native::ZONE_TIME_RANGE)
}

/// Add local calendar days, retaining the clock reading whenever it exists.
pub fn add_calendar_days(
    ms: i64,
    days: i64,
    rows: Timeline,
    policy: &str,
) -> Result<i64, &'static str> {
    let shifted = super::add_days(local(ms, rows)?, days)?;
    resolve(shifted, rows, policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::temporal;

    #[test]
    fn every_transition_and_its_previous_millisecond() {
        assert_eq!(NAMES.len(), 598);
        assert!(NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for &(name, index) in NAMES {
            assert_eq!(timeline(name), Ok(TABLES[index]));
        }
        for &rows in TABLES {
            assert_eq!(rows[0].0, 0);
            for pair in rows.windows(2) {
                let ms = pair[1].0 * 1000;
                let old = pair[0].1;
                let new = pair[1].1;
                assert_eq!(offset(ms - 1, rows), Ok(old));
                assert_eq!(offset(ms, rows), Ok(new));
                let wall = ms + i64::from(old.min(new)) * 1000;
                let error = if new > old {
                    native::MISSING_LOCAL_TIME
                } else {
                    native::AMBIGUOUS_LOCAL_TIME
                };
                assert_eq!(resolve(wall, rows, "reject"), Err(error));
                assert_eq!(
                    resolve(wall, rows, "earlier"),
                    Ok(ms - i64::from(new.abs_diff(old)) * 1000)
                );
                assert_eq!(resolve(wall, rows, "later"), Ok(ms));
            }
        }
    }

    #[test]
    fn round_trip_including_millisecond_boundaries_and_negative_offsets() {
        let fmt = "%Y/%m/%d %H:%M:%S.%L %z";
        for &rows in TABLES {
            for ms in [0, 1, 1_777_777_777_777, END_MS - 1] {
                let text = temporal::format(ms, rows, fmt);
                if offset(ms, rows).unwrap() % 60 != 0 {
                    assert_eq!(
                        text,
                        Err(("offset".to_owned(), native::LOSSY_TIME_CONVERSION))
                    );
                } else {
                    assert_eq!(temporal::parse(&text.unwrap(), rows, fmt, "reject"), Ok(ms));
                }
            }
        }
    }
}
