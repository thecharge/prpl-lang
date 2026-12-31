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

pub(crate) fn decode_escape_seq(ch: char, chars: &mut std::str::CharIndices<'_>) -> char {
    match ch {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '0' => '\0',
        'u' => decode_hex_escape(chars, 4).unwrap_or('u'),
        'x' => decode_hex_escape(chars, 2).unwrap_or('x'),
        other => other,
    }
}

fn decode_hex_escape(chars: &mut std::str::CharIndices<'_>, digits: usize) -> Option<char> {
    let mut probe = chars.clone();
    let mut code = 0u32;
    for _ in 0..digits {
        let (_, c) = probe.next()?;
        let val = c.to_digit(16)?;
        code = (code << 4) | val;
    }
    let decoded = char::from_u32(code)?;
    *chars = probe;
    Some(decoded)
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
