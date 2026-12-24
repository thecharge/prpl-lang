//! Small, explicit syntax profiles independent of network access or external registries.
use prpl_diag::native;

fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\n', '\t', '\r'])
}

fn letters(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Language, optional script and optional alphabetic or numeric region.
pub fn language_tag(raw: &str) -> Result<String, &'static str> {
    let invalid = native::INVALID_LANGUAGE_TAG;
    let mut parts = trim(raw).split('-');
    let language = parts.next().ok_or(invalid)?;
    if !(2..=3).contains(&language.len()) || !letters(language) {
        return Err(invalid);
    }
    let mut result = language.to_ascii_lowercase();
    let mut next = parts.next();
    if let Some(script) = next.filter(|s| s.len() == 4 && letters(s)) {
        result.push('-');
        result.push_str(&script[..1].to_ascii_uppercase());
        result.push_str(&script[1..].to_ascii_lowercase());
        next = parts.next();
    }
    if let Some(region) = next {
        let valid = region.len() == 2 && letters(region)
            || region.len() == 3 && region.bytes().all(|b| b.is_ascii_digit());
        if !valid || parts.next().is_some() {
            return Err(invalid);
        }
        result.push('-');
        result.push_str(&region.to_ascii_uppercase());
    }
    Ok(result)
}

/// Check the 128-bit ULID textual representation.
pub fn ulid(raw: &str) -> Result<String, &'static str> {
    let s = trim(raw);
    if s.len() != 26
        || s.as_bytes()[0] > b'7'
        || !s
            .bytes()
            .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b.to_ascii_uppercase()))
    {
        return Err(native::INVALID_ULID);
    }
    Ok(s.to_ascii_uppercase())
}

/// Validate the prefix without changing the address or clearing host bits.
pub fn cidr(raw: &str) -> Result<String, &'static str> {
    let invalid = native::INVALID_CIDR;
    let s = trim(raw);
    let (address, prefix) = s.split_once('/').ok_or(invalid)?;
    let ip = address.parse::<std::net::IpAddr>().map_err(|_| invalid)?;
    if prefix.len() > 1 && prefix.starts_with('0') || !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid);
    }
    let bits = prefix.parse::<u8>().map_err(|_| invalid)?;
    if bits > if ip.is_ipv4() { 32 } else { 128 } {
        return Err(invalid);
    }
    Ok(s.to_owned())
}

/// Normalize a six-octet hardware address to lowercase with colon separators.
pub fn mac_addr(raw: &str) -> Result<String, &'static str> {
    let s = trim(raw);
    let b = s.as_bytes();
    if b.len() != 17 || !matches!(b[2], b':' | b'-') {
        return Err(native::INVALID_MAC_ADDR);
    }
    for (i, &v) in b.iter().enumerate() {
        let ok = if i % 3 == 2 {
            v == b[2]
        } else {
            v.is_ascii_hexdigit()
        };
        if !ok {
            return Err(native::INVALID_MAC_ADDR);
        }
    }
    Ok(s.to_ascii_lowercase().replace('-', ":"))
}

/// ASCII host labels without a terminal root dot.
pub fn hostname(raw: &str) -> Result<String, &'static str> {
    let s = trim(raw);
    if s.len() > 253
        || !s.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(native::INVALID_HOSTNAME);
    }
    Ok(s.to_ascii_lowercase())
}

fn media_token(s: &str) -> bool {
    (1..=127).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
}

/// Type and subtype only, without media parameters or wildcards.
pub fn mime_type(raw: &str) -> Result<String, &'static str> {
    let s = trim(raw);
    let (kind, subtype) = s.split_once('/').ok_or(native::INVALID_MIME_TYPE)?;
    if !media_token(kind) || !media_token(subtype) {
        return Err(native::INVALID_MIME_TYPE);
    }
    Ok(s.to_ascii_lowercase())
}
