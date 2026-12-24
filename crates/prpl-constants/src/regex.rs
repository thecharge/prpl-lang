//! Syntax and character predicates for the PRPL Thompson machine.
//! C11 embeds these tables when the program requires regex support.

/// ASCII decimal digit.
pub const DIGIT: u8 = 1;
/// Word character, shared by `\w` and `\b`.
pub const WORD: u8 = 2;
/// ASCII whitespace, including vertical tab.
pub const SPACE: u8 = 4;
/// Literal syntax must be compiled when one of these bytes occurs.
pub const META: u8 = 8;
/// A suffix operator that requires an atom.
pub const REPEAT: u8 = 16;
/// An ASCII byte with a case equivalent outside the ASCII alphabet.
pub const WIDE_ALIAS: u8 = 32;

/// Additional characters sharing a fold, beyond the canonical lower and
/// upper forms. Verified against every Rust scalar when the toolchain changes.
pub const ALTERNATES: &[(char, char)] = &[
    ('k', '\u{212a}'),
    ('s', 'ſ'),
    ('ß', 'ẞ'),
    ('å', '\u{212b}'),
    ('ǆ', 'ǅ'),
    ('ǉ', 'ǈ'),
    ('ǌ', 'ǋ'),
    ('ǳ', 'ǲ'),
    ('β', 'ϐ'),
    ('ε', 'ϵ'),
    ('θ', 'ϑ'),
    ('θ', 'ϴ'),
    ('ι', 'ͅ'),
    ('ι', '\u{1fbe}'),
    ('κ', 'ϰ'),
    ('μ', 'µ'),
    ('π', 'ϖ'),
    ('ρ', 'ϱ'),
    ('σ', 'ς'),
    ('φ', 'ϕ'),
    ('ω', '\u{2126}'),
    ('в', 'ᲀ'),
    ('д', 'ᲁ'),
    ('о', 'ᲂ'),
    ('с', 'ᲃ'),
    ('т', 'ᲄ'),
    ('т', 'ᲅ'),
    ('ъ', 'ᲆ'),
    ('ѣ', 'ᲇ'),
    ('ṡ', 'ẛ'),
    ('ᾀ', 'ᾈ'),
    ('ᾁ', 'ᾉ'),
    ('ᾂ', 'ᾊ'),
    ('ᾃ', 'ᾋ'),
    ('ᾄ', 'ᾌ'),
    ('ᾅ', 'ᾍ'),
    ('ᾆ', 'ᾎ'),
    ('ᾇ', 'ᾏ'),
    ('ᾐ', 'ᾘ'),
    ('ᾑ', 'ᾙ'),
    ('ᾒ', 'ᾚ'),
    ('ᾓ', 'ᾛ'),
    ('ᾔ', 'ᾜ'),
    ('ᾕ', 'ᾝ'),
    ('ᾖ', 'ᾞ'),
    ('ᾗ', 'ᾟ'),
    ('ᾠ', 'ᾨ'),
    ('ᾡ', 'ᾩ'),
    ('ᾢ', 'ᾪ'),
    ('ᾣ', 'ᾫ'),
    ('ᾤ', 'ᾬ'),
    ('ᾥ', 'ᾭ'),
    ('ᾦ', 'ᾮ'),
    ('ᾧ', 'ᾯ'),
    ('ᾳ', 'ᾼ'),
    ('ῃ', 'ῌ'),
    ('ῳ', 'ῼ'),
    ('ꙋ', 'ᲈ'),
];

/// Classify a byte without depending on the host locale. Non-ASCII
/// scalar values never count as ASCII digits, spaces or word characters.
pub const fn flags(c: u8) -> u8 {
    let mut bits = 0;
    if matches!(c.to_ascii_lowercase(), b'k' | b's') {
        bits |= WIDE_ALIAS;
    }
    if c.is_ascii_digit() {
        bits |= DIGIT;
    }
    if c.is_ascii_alphanumeric() || c == b'_' {
        bits |= WORD;
    }
    if matches!(c, b' ' | b'\t'..=b'\r') {
        bits |= SPACE;
    }
    if matches!(c, b'*' | b'+' | b'?') {
        bits |= REPEAT;
    }
    if bits & REPEAT != 0
        || matches!(
            c,
            b'.' | b'^' | b'$' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'|' | b'\\'
        )
    {
        bits |= META;
    }
    bits
}

/// An uppercase shorthand complements the corresponding ASCII class.
pub const fn shorthand(c: u8) -> u8 {
    match c.to_ascii_lowercase() {
        b'd' => DIGIT,
        b'w' => WORD,
        b's' => SPACE,
        _ => 0,
    }
}

/// A backslash followed by a control-letter escape is a single atom.
pub const fn escaped(c: u8) -> u8 {
    match c {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'f' => 12,
        b'v' => 11,
        other => other,
    }
}

fn single(mut chars: impl Iterator<Item = char>, fallback: char) -> char {
    match (chars.next(), chars.next()) {
        (Some(c), None) => c,
        _ => fallback,
    }
}

/// Case-insensitive matching consumes one scalar. Do not expand an input
/// into multiple letters or conflate the Turkish dotless i with ASCII I.
pub fn case_pair(c: char) -> (char, char) {
    if c.is_ascii() {
        return (c.to_ascii_lowercase(), c.to_ascii_uppercase());
    }
    if c == '\u{131}' {
        return (c, c);
    }
    let upper = single(c.to_uppercase(), c);
    (single(upper.to_lowercase(), c), upper)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_single_scalar_folds_and_fast_path_exceptions_are_covered() {
        let mut aliases = Vec::new();
        for c in '\u{80}'..=char::MAX {
            let key = case_pair(c).0;
            let (stable, upper) = case_pair(key);
            assert_eq!(key, stable);
            if key != c && upper != c {
                aliases.push((key, c));
            }
        }
        aliases.sort_unstable();
        assert_eq!(aliases, ALTERNATES);
        for b in 0u8..128 {
            let has = aliases
                .iter()
                .any(|&(key, _)| key == char::from(b.to_ascii_lowercase()));
            assert_eq!(flags(b) & WIDE_ALIAS != 0, has);
        }
    }
}
