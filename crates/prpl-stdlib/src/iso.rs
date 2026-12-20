//! Built-in ISO and industry-standard domain validators (`std/iso`):
//! RFC 5322 `email`, ITU-T `e164`, ISO 3166-1 `country_code`, ISO 4217 `currency`,
//! ISO 13616 `iban` (Mod-97 checksum), RFC 9562 `uuid`, RFC 3986 `url`, `ip_addr`, and `semver`.

fn valid_email_part(part: &str, extra: &[u8]) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && !part.ends_with('.')
        && !part.contains("..")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

/// Validate and normalize an RFC 5322 email address.
pub fn email(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_EMAIL;
    let s = raw.trim();
    if s.len() > 254 || s.contains(' ') {
        return Err(err);
    }
    let (local, domain) = s.split_once('@').ok_or(err)?;
    if local.len() > 64 || domain.len() < 3 || !domain.contains('.') || domain.contains('@') {
        return Err(err);
    }
    if !valid_email_part(local, b"._%+-") || !valid_email_part(domain, b".-") {
        return Err(err);
    }
    Ok(format!("{local}@{}", domain.to_ascii_lowercase()))
}

/// Validate an ITU-T E.164 international phone number (`+` followed by 7..15 digits, non-zero start).
pub fn e164(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_E164;
    let s = raw.trim();
    let rest = s.strip_prefix('+').ok_or(err)?;
    if !(7..=15).contains(&rest.len())
        || !rest.bytes().all(|b| b.is_ascii_digit())
        || rest.starts_with('0')
    {
        return Err(err);
    }
    Ok(s.to_owned())
}

/// Validate an ISO 3166-1 alpha-2 country code (uppercase 2 ASCII letters).
pub fn country_code(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_COUNTRY_CODE;
    let s = raw.trim();
    if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(err);
    }
    Ok(s.to_ascii_uppercase())
}

/// Validate an ISO 4217 currency code (uppercase 3 ASCII letters).
pub fn currency(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_CURRENCY;
    let s = raw.trim();
    if s.len() != 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(err);
    }
    Ok(s.to_ascii_uppercase())
}

/// Validate an ISO 13616 IBAN using full Mod-97 checksum verification.
pub fn iban(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_IBAN;
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let bytes = clean.as_bytes();
    if !(15..=34).contains(&bytes.len())
        || !bytes[0].is_ascii_uppercase()
        || !bytes[1].is_ascii_uppercase()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes.iter().all(u8::is_ascii_alphanumeric)
    {
        return Err(err);
    }
    let mut rem: u32 = 0;
    for &b in bytes[4..].iter().chain(&bytes[..4]) {
        if b.is_ascii_digit() {
            rem = (rem * 10 + u32::from(b - b'0')) % 97;
        } else {
            let val = u32::from(b - b'A') + 10;
            rem = (rem * 100 + val) % 97;
        }
    }
    if rem != 1 {
        return Err(err);
    }
    Ok(clean)
}

/// Validate an RFC 9562 UUID (`8-4-4-4-12` lowercase hex).
pub fn uuid(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_UUID;
    let s = raw.trim();
    let b = s.as_bytes();
    if b.len() != 36 || b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return Err(err);
    }
    for (i, &ch) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            continue;
        }
        if !ch.is_ascii_hexdigit() {
            return Err(err);
        }
    }
    Ok(s.to_ascii_lowercase())
}

/// Validate an RFC 3986 HTTP/HTTPS URL with non-empty host.
pub fn url(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_URL;
    let s = raw.trim();
    if s.contains(' ') {
        return Err(err);
    }
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .ok_or(err)?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return Err(err);
    }
    Ok(s.to_owned())
}

/// Validate an IPv4 or IPv6 address.
pub fn ip_addr(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_IP_ADDR;
    let s = raw.trim();
    let parsed: std::net::IpAddr = s.parse().map_err(|_| err)?;
    Ok(parsed.to_string())
}

/// Validate a `SemVer` 2.0.0 version string (`MAJOR.MINOR.PATCH[-pre][+build]`).
pub fn semver(raw: &str) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_SEMVER;
    let s = raw.trim();
    let core = s.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return Err(err);
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err);
        }
        if part.len() > 1 && part.starts_with('0') {
            return Err(err);
        }
    }
    Ok(s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_contact_and_finance_validators() {
        assert_eq!(email("Ops@SNDV.xyz").expect("email"), "Ops@sndv.xyz");
        assert!(email("bad@@example.com").is_err());
        assert_eq!(e164("+4930123456").expect("e164"), "+4930123456");
        assert!(e164("030123456").is_err());
        assert_eq!(country_code("bg").expect("cc"), "BG");
        assert!(country_code("BGR").is_err());
        assert_eq!(currency("eur").expect("cur"), "EUR");
        assert!(currency("EU").is_err());
        assert_eq!(
            iban("DE89 3704 0044 0532 0130 00").expect("iban"),
            "DE89370400440532013000"
        );
        assert!(iban("DE89370400440532013001").is_err());
    }

    #[test]
    fn iso_web_and_identifier_validators() {
        assert_eq!(
            uuid("550E8400-E29B-41D4-A716-446655440000").expect("uuid"),
            "550e8400-e29b-41d4-a716-446655440000"
        );
        assert!(uuid("not-a-uuid").is_err());
        assert_eq!(
            url("https://prpl.sndv.xyz/").expect("url"),
            "https://prpl.sndv.xyz/"
        );
        assert!(url("ftp://example.com").is_err());
        assert_eq!(ip_addr("127.0.0.1").expect("v4"), "127.0.0.1");
        assert_eq!(ip_addr("::1").expect("v6"), "::1");
        assert!(ip_addr("999.1.1.1").is_err());
        assert_eq!(semver("1.0.0-alpha.6").expect("sv"), "1.0.0-alpha.6");
        assert!(semver("01.0.0").is_err());
    }
}
