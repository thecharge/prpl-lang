//! Arbitrary-precision base-10 decimal fallback when operands exceed 128-bit `Decimal` range.

struct BigDec {
    neg: bool,
    digits: Vec<u8>, // big-endian base-10 digits (no leading zeros except single 0)
    scale: usize,
}

fn strip_leading(mut d: Vec<u8>) -> Vec<u8> {
    let first = d.iter().position(|&b| b != 0).unwrap_or(d.len());
    d.drain(..first);
    if d.is_empty() {
        d.push(0);
    }
    d
}

fn parse_big(raw: &str) -> Result<BigDec, &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    let s = raw.trim();
    if s.is_empty() {
        return Err(err);
    }
    let bytes = s.as_bytes();
    let (neg, body) = match bytes[0] {
        b'-' => (true, &bytes[1..]),
        b'+' => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    let mut digits = Vec::with_capacity(body.len());
    let mut scale = 0usize;
    let mut seen_dot = false;
    let mut seen_digit = false;
    for &b in body {
        if b == b'.' && !seen_dot {
            seen_dot = true;
            continue;
        }
        if !b.is_ascii_digit() {
            return Err(err);
        }
        seen_digit = true;
        if seen_dot {
            scale += 1;
        }
        digits.push(b - b'0');
    }
    if !seen_digit {
        return Err(err);
    }
    let digits = strip_leading(digits);
    let neg = neg && !(digits.len() == 1 && digits[0] == 0);
    Ok(BigDec { neg, digits, scale })
}

fn fmt_big(d: &BigDec) -> String {
    let is_zero = d.digits.len() == 1 && d.digits[0] == 0;
    let mut out = String::new();
    if d.neg && !is_zero {
        out.push('-');
    }
    if d.scale == 0 {
        for &b in &d.digits {
            out.push((b'0' + b) as char);
        }
        return out;
    }
    if d.digits.len() <= d.scale {
        out.push_str("0.");
        for _ in 0..(d.scale - d.digits.len()) {
            out.push('0');
        }
        for &b in &d.digits {
            out.push((b'0' + b) as char);
        }
    } else {
        let split = d.digits.len() - d.scale;
        for &b in &d.digits[..split] {
            out.push((b'0' + b) as char);
        }
        out.push('.');
        for &b in &d.digits[split..] {
            out.push((b'0' + b) as char);
        }
    }
    out
}

fn pad_scale(mut d: Vec<u8>, extra: usize) -> Vec<u8> {
    if !(d.len() == 1 && d[0] == 0) {
        d.extend(std::iter::repeat_n(0u8, extra));
    }
    d
}

fn cmp_mag(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn add_mag(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
    let mut carry = 0u8;
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 || j > 0 || carry > 0 {
        let da = if i > 0 {
            i -= 1;
            a[i]
        } else {
            0
        };
        let db = if j > 0 {
            j -= 1;
            b[j]
        } else {
            0
        };
        let sum = da + db + carry;
        out.push(sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    strip_leading(out)
}

fn sub_mag(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i16;
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 {
        i -= 1;
        let da = i16::from(a[i]) - borrow;
        let db = if j > 0 {
            j -= 1;
            i16::from(b[j])
        } else {
            0
        };
        if da < db {
            out.push(u8::try_from(da + 10 - db).unwrap_or(0));
            borrow = 1;
        } else {
            out.push(u8::try_from(da - db).unwrap_or(0));
            borrow = 0;
        }
    }
    out.reverse();
    strip_leading(out)
}

fn signed_add(a: BigDec, b: BigDec) -> BigDec {
    let scale = a.scale.max(b.scale);
    let da = pad_scale(a.digits, scale - a.scale);
    let db = pad_scale(b.digits, scale - b.scale);
    if a.neg == b.neg {
        return BigDec {
            neg: a.neg,
            digits: add_mag(&da, &db),
            scale,
        };
    }
    match cmp_mag(&da, &db) {
        std::cmp::Ordering::Greater => BigDec {
            neg: a.neg,
            digits: sub_mag(&da, &db),
            scale,
        },
        std::cmp::Ordering::Less => BigDec {
            neg: b.neg,
            digits: sub_mag(&db, &da),
            scale,
        },
        std::cmp::Ordering::Equal => BigDec {
            neg: false,
            digits: vec![0],
            scale,
        },
    }
}

pub(super) fn big_add(a: &str, b: &str) -> Result<String, &'static str> {
    Ok(fmt_big(&signed_add(parse_big(a)?, parse_big(b)?)))
}

pub(super) fn big_sub(a: &str, b: &str) -> Result<String, &'static str> {
    let mut db = parse_big(b)?;
    db.neg = !db.neg;
    Ok(fmt_big(&signed_add(parse_big(a)?, db)))
}

pub(super) fn big_mul(a: &str, b: &str) -> Result<String, &'static str> {
    let da = parse_big(a)?;
    let db = parse_big(b)?;
    let mut acc = vec![0u16; da.digits.len() + db.digits.len()];
    for (i, &x) in da.digits.iter().enumerate().rev() {
        for (j, &y) in db.digits.iter().enumerate().rev() {
            let p = u16::from(x) * u16::from(y) + acc[i + j + 1];
            acc[i + j + 1] = p % 10;
            acc[i + j] += p / 10;
        }
    }
    let digits = strip_leading(
        acc.into_iter()
            .map(|v| u8::try_from(v).unwrap_or(0))
            .collect(),
    );
    let neg = (da.neg ^ db.neg) && !(digits.len() == 1 && digits[0] == 0);
    Ok(fmt_big(&BigDec {
        neg,
        digits,
        scale: da.scale + db.scale,
    }))
}

pub(super) fn big_round(raw: &str, target_scale: usize) -> Result<String, &'static str> {
    let mut d = parse_big(raw)?;
    if d.scale <= target_scale {
        let extra = target_scale - d.scale;
        d.digits = pad_scale(d.digits, extra);
        d.scale = target_scale;
        return Ok(fmt_big(&d));
    }
    let drop = d.scale - target_scale;
    if drop >= d.digits.len() {
        let round_up = drop == d.digits.len() && d.digits[0] >= 5;
        let digits = if round_up { vec![1] } else { vec![0] };
        return Ok(fmt_big(&BigDec {
            neg: d.neg && round_up,
            digits,
            scale: target_scale,
        }));
    }
    let keep = d.digits.len() - drop;
    let round_up = d.digits[keep] >= 5;
    let mut kept = d.digits[..keep].to_vec();
    if round_up {
        kept = add_mag(&kept, &[1]);
    }
    Ok(fmt_big(&BigDec {
        neg: d.neg,
        digits: strip_leading(kept),
        scale: target_scale,
    }))
}

pub(super) fn big_cmp(a: &str, b: &str) -> Result<i64, &'static str> {
    let da = parse_big(a)?;
    let db = parse_big(b)?;
    let scale = da.scale.max(db.scale);
    let ma = pad_scale(da.digits, scale - da.scale);
    let mb = pad_scale(db.digits, scale - db.scale);
    Ok(match (da.neg, db.neg) {
        (true, false) => -1,
        (false, true) => 1,
        (false, false) => match cmp_mag(&ma, &mb) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        },
        (true, true) => match cmp_mag(&ma, &mb) {
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => -1,
        },
    })
}
