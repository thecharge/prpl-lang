//! Format-specifier rendering (`{x:.2}`, `{n:04x}`, `{n:08b}`, `{s:>10}`) and
//! escaping helpers (`url_encode`, `shell_escape`, `regex_escape`) shared by VM and stdlib.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FmtSpec {
    fill: char,
    align: char,
    zero_pad: bool,
    width: usize,
    prec: Option<usize>,
    kind: char,
}

fn parse_spec(raw: &str) -> FmtSpec {
    let bytes = raw.as_bytes();
    let mut i = 0;
    let mut fill = ' ';
    let mut align = '\0';
    if bytes.len() >= 2 && matches!(bytes[1], b'<' | b'>' | b'^') {
        fill = bytes[0] as char;
        align = bytes[1] as char;
        i = 2;
    } else if !bytes.is_empty() && matches!(bytes[0], b'<' | b'>' | b'^') {
        align = bytes[0] as char;
        i = 1;
    }
    let mut zero_pad = false;
    if i < bytes.len() && bytes[i] == b'0' && align == '\0' {
        zero_pad = true;
        fill = '0';
        align = '>';
        i += 1;
    }
    let mut width: usize = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        width = width
            .saturating_mul(10)
            .saturating_add(usize::from(bytes[i] - b'0'));
        i += 1;
    }
    let mut prec = None;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut p: usize = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            p = p
                .saturating_mul(10)
                .saturating_add(usize::from(bytes[i] - b'0'));
            i += 1;
        }
        prec = Some(p.min(18));
    }
    let kind = if i < bytes.len() {
        bytes[i] as char
    } else {
        '\0'
    };
    FmtSpec {
        fill,
        align,
        zero_pad,
        width: width.min(128),
        prec,
        kind,
    }
}

fn format_int_radix(n: i64, radix: u32, upper: bool) -> String {
    let neg = n < 0;
    let mut mag = n.unsigned_abs();
    let digits = if upper {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    let mut rev = Vec::new();
    if mag == 0 {
        rev.push(b'0');
    } else {
        while mag > 0 {
            let idx = usize::try_from(mag % u64::from(radix)).unwrap_or(0);
            rev.push(digits[idx]);
            mag /= u64::from(radix);
        }
    }
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    for &b in rev.iter().rev() {
        out.push(b as char);
    }
    out
}

fn format_fixed_f64(val: f64, prec: usize) -> String {
    if !val.is_finite() {
        return if val.is_nan() {
            "NaN".to_owned()
        } else if val.is_sign_negative() {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        };
    }
    let neg = val < 0.0;
    let abs = val.abs();
    let scale = 10_f64.powi(i32::try_from(prec).unwrap_or(6));
    let rounded = (abs * scale + 0.5).floor();
    let int_part = (rounded / scale).floor();
    let frac_part = (rounded - int_part * scale).round();
    let mut out = String::new();
    if neg && rounded > 0.0 {
        out.push('-');
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = int_part as u64;
    out.push_str(&whole.to_string());
    if prec > 0 {
        out.push('.');
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frac = frac_part as u64;
        let s = frac.to_string();
        for _ in s.len()..prec {
            out.push('0');
        }
        out.push_str(&s);
    }
    out
}

fn apply_padding(core: String, spec: FmtSpec, is_numeric: bool) -> String {
    let char_len = core.chars().count();
    if char_len >= spec.width {
        return core;
    }
    let pad = spec.width - char_len;
    let align = if spec.align != '\0' {
        spec.align
    } else if is_numeric {
        '>'
    } else {
        '<'
    };
    if spec.zero_pad && core.starts_with('-') {
        let mut out = String::with_capacity(core.len() + pad);
        out.push('-');
        for _ in 0..pad {
            out.push('0');
        }
        out.push_str(&core[1..]);
        return out;
    }
    let mut out = String::with_capacity(core.len() + pad);
    match align {
        '>' => {
            for _ in 0..pad {
                out.push(spec.fill);
            }
            out.push_str(&core);
        }
        '^' => {
            let left = pad / 2;
            let right = pad - left;
            for _ in 0..left {
                out.push(spec.fill);
            }
            out.push_str(&core);
            for _ in 0..right {
                out.push(spec.fill);
            }
        }
        _ => {
            out.push_str(&core);
            for _ in 0..pad {
                out.push(spec.fill);
            }
        }
    }
    out
}

/// Format an integer, float, or text value according to a PRPL format specifier.
pub fn format_value(
    int_val: Option<i64>,
    float_val: Option<f64>,
    text_fallback: &str,
    raw_spec: &str,
) -> String {
    let spec = parse_spec(raw_spec);
    if let Some(n) = int_val {
        let core = match spec.kind {
            'x' => format_int_radix(n, 16, false),
            'X' => format_int_radix(n, 16, true),
            'b' => format_int_radix(n, 2, false),
            'o' => format_int_radix(n, 8, false),
            #[allow(clippy::cast_precision_loss)]
            'f' | 'F' => format_fixed_f64(n as f64, spec.prec.unwrap_or(6)),
            #[allow(clippy::cast_precision_loss)]
            _ if spec.prec.is_some() => format_fixed_f64(n as f64, spec.prec.unwrap_or(0)),
            _ => n.to_string(),
        };
        return apply_padding(core, spec, true);
    }
    if let Some(f) = float_val {
        let core = if spec.kind == 'f' || spec.kind == 'F' || spec.prec.is_some() {
            format_fixed_f64(f, spec.prec.unwrap_or(6))
        } else {
            text_fallback.to_owned()
        };
        return apply_padding(core, spec, true);
    }
    apply_padding(text_fallback.to_owned(), spec, false)
}

/// RFC 3986 percent-encoding for URL query/path segments.
pub fn url_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// POSIX single-quote safe shell argument escaping.
pub fn shell_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('\'');
    for ch in input.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Escape regex metacharacters so `input` matches literally.
pub fn regex_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}
