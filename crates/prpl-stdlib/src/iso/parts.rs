//! Components exposed by strict std/iso parsers. Keep the legacy normalizers independent.
use super::registry;
use prpl_diag::native;

type Result<T> = std::result::Result<T, &'static str>;

/// Geographic calling codes only. Shared numbering plans cannot identify a unique country.
pub const PREFIXES: &[(u16, u16)] = &[
    (1, 1),
    (7, 7),
    (20, 20),
    (27, 27),
    (30, 34),
    (36, 36),
    (39, 41),
    (43, 49),
    (51, 58),
    (60, 66),
    (81, 82),
    (84, 84),
    (86, 86),
    (90, 95),
    (98, 98),
    (211, 213),
    (216, 216),
    (218, 218),
    (220, 258),
    (260, 269),
    (290, 291),
    (297, 299),
    (350, 359),
    (370, 378),
    (380, 383),
    (385, 387),
    (389, 389),
    (420, 421),
    (423, 423),
    (500, 509),
    (590, 599),
    (670, 670),
    (672, 683),
    (685, 692),
    (850, 850),
    (852, 853),
    (855, 856),
    (880, 880),
    (886, 886),
    (960, 968),
    (970, 977),
    (992, 996),
    (998, 998),
];

/// Size of the assigned calling code in a validated international number, excluding the plus.
pub fn calling_code_len(digits: &str) -> Result<usize> {
    let mut prefix = 0u16;
    for (i, digit) in digits.bytes().take(3).enumerate() {
        if !digit.is_ascii_digit() || (i == 0 && digit == b'0') {
            break;
        }
        prefix = prefix * 10 + u16::from(digit - b'0');
        let index = PREFIXES.partition_point(|&(_, end)| end < prefix);
        if PREFIXES
            .get(index)
            .is_some_and(|&(start, _)| start <= prefix)
        {
            return Ok(i + 1);
        }
    }
    Err(native::UNKNOWN_CALLING_CODE)
}

/// Check the BIC layout and country assignment without querying a bank directory.
pub fn bic(raw: &str) -> Result<String> {
    let code = raw.trim_matches([' ', '\t', '\n', '\r']);
    if !matches!(code.len(), 8 | 11)
        || !code.bytes().all(|b| b.is_ascii_alphanumeric())
        || registry::country(&code[4..6]).is_err()
    {
        return Err(native::INVALID_BIC);
    }
    Ok(code.to_ascii_uppercase())
}

/// Return the normalized IBAN when the checksum and country assignment pass.
pub fn assigned_iban(raw: &str) -> Result<String> {
    let code = super::iban(raw)?;
    registry::country(&code[..2])?;
    Ok(code)
}

/// Return the normalized UUID and version for the RFC variant.
pub fn versioned_uuid(raw: &str) -> Result<(String, u8)> {
    let code = super::uuid(raw)?;
    let bytes = code.as_bytes();
    if !matches!(bytes[19], b'8' | b'9' | b'a' | b'b') || !matches!(bytes[14], b'1'..=b'8') {
        return Err(native::INVALID_UUID_FIELDS);
    }
    let version = bytes[14] - b'0';
    Ok((code, version))
}

/// Return the scheme, authority, path, optional query and optional fragment without decoding escapes.
pub fn url_parts(raw: &str) -> Result<UrlParts<'_>> {
    let raw = raw.trim_matches([' ', '\t', '\n', '\r']);
    if raw.trim() != raw {
        return Err(native::INVALID_URL);
    }
    super::url(raw)?;
    let (scheme, tail) = raw.trim().split_once("://").ok_or(native::INVALID_URL)?;
    let (before_fragment, fragment) = split_optional(tail, '#');
    let (before_query, query) = split_optional(before_fragment, '?');
    let at = before_query.find('/').unwrap_or(before_query.len());
    let (authority, path) = before_query.split_at(at);
    Ok(UrlParts {
        scheme,
        authority,
        path,
        query,
        fragment,
    })
}

pub(super) fn split_optional(s: &str, delimiter: char) -> (&str, Option<&str>) {
    s.split_once(delimiter)
        .map_or((s, None), |(head, tail)| (head, Some(tail)))
}

/// Raw components of a basic HTTP or HTTPS address.
pub struct UrlParts<'a> {
    /// Lowercase protocol.
    pub scheme: &'a str,
    /// Host with any user information and port intact.
    pub authority: &'a str,
    /// Path including its initial slash, or empty.
    pub path: &'a str,
    /// None when the question mark is absent.
    pub query: Option<&'a str>,
    /// None when no hash delimiter is present.
    pub fragment: Option<&'a str>,
}
