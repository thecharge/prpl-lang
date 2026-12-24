//! Summarize unquoted key and amount rows without a floating-point round trip.
use super::{Control, V, Vm, frame_error, record};
use indexmap::IndexMap;
use prpl_diag::native::{FRAME_FIXED, WHOLE_NUMBER_OVERFLOW};

struct Totals {
    low: i64,
    high: i64,
    total: i128,
    count: i64,
}

fn amount(text: &str, places: usize) -> Option<i64> {
    let magnitude = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = if places == 0 {
        (magnitude, "")
    } else {
        magnitude.split_once('.')?
    };
    if whole.is_empty() || fraction.len() != places {
        return None;
    }
    let negative = text.starts_with('-');
    whole
        .bytes()
        .chain(fraction.bytes())
        .try_fold(0i64, |sum, byte| {
            if !byte.is_ascii_digit() {
                return None;
            }
            let digit = i64::from(byte - b'0');
            sum.checked_mul(10)?
                .checked_add(if negative { -digit } else { digit })
        })
}

fn result(row: i64, groups: Vec<V>) -> V {
    record([("error_row", V::Int(row)), ("groups", V::List(groups))])
}

fn settings(args: &[V]) -> Option<(&str, char, usize)> {
    let [
        V::Text(input) | V::JsonText(input),
        V::Text(delimiter) | V::JsonText(delimiter),
        V::Int(places),
    ] = args
    else {
        return None;
    };
    let [separator] = *delimiter.as_bytes() else {
        return None;
    };
    if !(0..=18).contains(places)
        || !separator.is_ascii()
        || matches!(separator, 0 | b'0'..=b'9' | b'-' | b'.' | b'\n' | b'\r')
    {
        return None;
    }
    Some((input, char::from(separator), usize::try_from(*places).ok()?))
}

pub(super) fn group(vm: &mut Vm<'_>, args: &[V], line: usize) -> Result<V, Control> {
    let (input, separator, places) =
        settings(args).ok_or_else(|| frame_error(line, FRAME_FIXED))?;
    let mut groups = IndexMap::<&str, Totals>::new();
    for (index, row) in input.lines().enumerate() {
        let parsed = row
            .split_once(separator)
            .filter(|(key, _)| !key.is_empty())
            .and_then(|(key, raw)| Some((key, amount(raw, places)?)));
        let Some((key, value)) = parsed else {
            return Ok(result(
                i64::try_from(index).unwrap_or(i64::MAX - 1) + 1,
                vec![],
            ));
        };
        if !groups.contains_key(key) {
            vm.charge_alloc(256 + key.len() as u64, line)?;
        }
        let entry = groups.entry(key).or_insert(Totals {
            low: value,
            high: value,
            total: 0,
            count: 0,
        });
        entry.low = entry.low.min(value);
        entry.high = entry.high.max(value);
        entry.total += i128::from(value);
        entry.count += 1;
    }
    let mut rows = Vec::with_capacity(groups.len());
    for (key, group) in groups {
        let total =
            i64::try_from(group.total).map_err(|_| frame_error(line, WHOLE_NUMBER_OVERFLOW))?;
        rows.push(record([
            ("key", V::Text(key.to_owned())),
            ("low", V::Int(group.low)),
            ("high", V::Int(group.high)),
            ("total", V::Int(total)),
            ("count", V::Int(group.count)),
        ]));
    }
    Ok(result(0, rows))
}
