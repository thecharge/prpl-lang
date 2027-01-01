//! String interpolation scanning and optional format-specifier splitting (`{x:.2}`, `{n:04x}`).

pub(crate) fn interpolation_end(
    chars: &mut std::str::CharIndices<'_>,
    line: &mut usize,
) -> Option<usize> {
    let mut depth = 1usize;
    let mut in_backtick = false;
    while let Some((offset, ch)) = chars.next() {
        if in_backtick {
            if ch == '\\' {
                if let Some((_, esc)) = chars.next()
                    && esc == '\n'
                {
                    *line += 1;
                }
            } else if ch == '`' {
                in_backtick = false;
            } else if ch == '\n' {
                *line += 1;
            }
            continue;
        }
        match ch {
            '`' => in_backtick = true,
            '{' => depth += 1,
            '}' if depth == 1 => return Some(offset),
            '}' => depth -= 1,
            '\n' => *line += 1,
            _ => {}
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EscapeError {
    InvalidHex { digits: usize, end: usize },
    Surrogate { end: usize },
}

impl EscapeError {
    pub(crate) fn diagnostic_parts(self) -> (usize, &'static str, &'static str) {
        match self {
            Self::Surrogate { end } => (
                end,
                "invalid Unicode surrogate escape",
                "Replace the UTF-16 surrogate with a valid Unicode scalar value.",
            ),
            Self::InvalidHex { digits: 2, end } => (
                end,
                "invalid hex escape sequence",
                "Write two hexadecimal digits after \\x, such as \\x41.",
            ),
            Self::InvalidHex { end, .. } => (
                end,
                "invalid Unicode escape sequence",
                "Write four hexadecimal digits after \\u, such as \\u0041.",
            ),
        }
    }
}

pub(crate) fn decode_escape_seq(
    ch: char,
    esc_end: usize,
    chars: &mut std::str::CharIndices<'_>,
) -> Result<char, EscapeError> {
    match ch {
        'n' => Ok('\n'),
        'r' => Ok('\r'),
        't' => Ok('\t'),
        '0' => Ok('\0'),
        'u' => decode_hex_escape(chars, 4, esc_end),
        'x' => decode_hex_escape(chars, 2, esc_end),
        other => Ok(other),
    }
}

fn decode_hex_escape(
    chars: &mut std::str::CharIndices<'_>,
    digits: usize,
    esc_end: usize,
) -> Result<char, EscapeError> {
    let mut probe = chars.clone();
    let mut code = 0u32;
    let mut end = esc_end;
    for _ in 0..digits {
        let Some((idx, c)) = probe.next() else {
            *chars = probe;
            return Err(EscapeError::InvalidHex { digits, end });
        };
        let Some(val) = c.to_digit(16) else {
            let err_end = consume_malformed_hex(chars, digits, esc_end);
            return Err(EscapeError::InvalidHex {
                digits,
                end: err_end,
            });
        };
        end = idx + c.len_utf8();
        code = (code << 4) | val;
    }
    *chars = probe;
    char::from_u32(code).ok_or(EscapeError::Surrogate { end })
}

fn consume_malformed_hex(
    chars: &mut std::str::CharIndices<'_>,
    digits: usize,
    mut end: usize,
) -> usize {
    for _ in 0..digits {
        let mut peek = chars.clone();
        let Some((idx, c)) = peek.next() else {
            break;
        };
        if matches!(c, '\n' | '{' | '}' | '\\' | ' ') {
            break;
        }
        *chars = peek;
        end = idx + c.len_utf8();
    }
    end
}

fn is_valid_format_spec(spec: &str) -> bool {
    let bytes = spec.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    if bytes.len() >= 2 && matches!(bytes[1], b'<' | b'>' | b'^') {
        i = 2;
    } else if matches!(bytes[0], b'<' | b'>' | b'^') {
        i = 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if i < bytes.len() && matches!(bytes[i], b'f' | b'F' | b'x' | b'X' | b'b' | b'o' | b'd') {
        i += 1;
    }
    i == bytes.len()
}

fn find_top_level_colon(source: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escape = false;
    let mut split_at = None;
    for (idx, ch) in source.char_indices() {
        if in_str {
            escape = !escape && ch == '\\';
            in_str = escape || ch != '"';
            continue;
        }
        match ch {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => split_at = Some(idx),
            _ => {}
        }
    }
    split_at
}

/// Split `"expr:spec"` at a top-level `:` when the suffix is a valid PRPL format specifier.
pub(crate) fn split_interp_format_spec(source: &str) -> (&str, Option<&str>) {
    let Some(idx) = find_top_level_colon(source) else {
        return (source, None);
    };
    let lhs = source[..idx].trim_end();
    let rhs = &source[idx + 1..];
    if !lhs.is_empty() && is_valid_format_spec(rhs) {
        (lhs, Some(rhs))
    } else {
        (source, None)
    }
}

/// Byte ranges of embedded expressions in a PRPL interpolated string token.
pub fn interpolation_ranges(token: &str) -> Vec<std::ops::Range<usize>> {
    let mut chars = token.char_indices();
    let mut ranges = Vec::new();
    let mut line = 1;
    while let Some((offset, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => {
                let Some(end) = interpolation_end(&mut chars, &mut line) else {
                    break;
                };
                ranges.push(offset + 1..end);
            }
            _ => {}
        }
    }
    ranges
}

#[test]
fn interpolation_skips_literal_braces_and_counts_multiline_escapes() {
    let prefix = "f(`a}\\`\\\nb\nc`, { key: 1 })\n";
    let source = format!("{prefix}}}tail");
    let mut chars = source.char_indices();
    let mut line = 5;
    assert_eq!(interpolation_end(&mut chars, &mut line), Some(prefix.len()));
    assert_eq!(line, 8);
    assert_eq!(chars.as_str(), "tail");
    let text = "`α{a} \\{escaped} {f(`}`)} {unfinished`";
    let values = interpolation_ranges(text)
        .into_iter()
        .map(|r| &text[r])
        .collect::<Vec<_>>();
    assert_eq!(values, ["a", "f(`}`)"]);
}

#[test]
fn escaped_backticks_keep_the_interpolation_on_one_line() {
    let mut chars = r"`a\`b`}".char_indices();
    let mut line = 1;
    assert_eq!(interpolation_end(&mut chars, &mut line), Some(6));
    assert_eq!(line, 1);
}
