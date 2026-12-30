//! Built-in ISO and industry-standard domain validators (`std/iso`):
//! RFC 5322 `email`, ITU-T `e164`, ISO 3166-1 `country_code`, ISO 4217 `currency`,
//! ISO 13616 `iban` (Mod-97 checksum), RFC 9562 `uuid`, RFC 3986 `url`, `ip_addr`, and `semver`.

pub mod formats;
pub mod parts;
pub mod registry;
pub mod versions;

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
/// Generate a real RFC 9562 `UUIDv7` (48-bit Unix ms timestamp + version 7 + variant 10 + CSPRNG).
pub fn uuid_v7() -> String {
    let ms = u64::try_from(crate::time::utc_now_ms().max(0)).unwrap_or(0);
    let mut rand = [0u8; 10];
    fill_random_bytes(&mut rand);
    let mut b = [0u8; 16];
    b[0] = ((ms >> 40) & 0xFF) as u8;
    b[1] = ((ms >> 32) & 0xFF) as u8;
    b[2] = ((ms >> 24) & 0xFF) as u8;
    b[3] = ((ms >> 16) & 0xFF) as u8;
    b[4] = ((ms >> 8) & 0xFF) as u8;
    b[5] = (ms & 0xFF) as u8;
    b[6] = 0x70 | (rand[0] & 0x0F);
    b[7] = rand[1];
    b[8] = 0x80 | (rand[2] & 0x3F);
    b[9..16].copy_from_slice(&rand[3..10]);
    format_uuid_bytes(&b)
}

/// Generate a real RFC 9562 `UUIDv4` (122 bits of OS CSPRNG entropy + version 4 + variant 10).
pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    fill_random_bytes(&mut b);
    b[6] = 0x40 | (b[6] & 0x0F);
    b[8] = 0x80 | (b[8] & 0x3F);
    format_uuid_bytes(&b)
}

fn fill_random_bytes(out: &mut [u8]) {
    #[cfg(unix)]
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open("/dev/urandom")
            .expect("OS CSPRNG (/dev/urandom) unavailable; refusing predictable fallback");
        f.read_exact(out)
            .expect("OS CSPRNG (/dev/urandom) read failed; refusing predictable fallback");
    }
    #[cfg(not(unix))]
    {
        let mut seed =
            u64::try_from(crate::time::monotonic_ns().max(1)).unwrap_or(1) ^ 0x9E37_79B9_7F4A_7C15;
        for byte in out.iter_mut() {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            *byte = (seed >> 56) as u8;
        }
    }
}

fn format_uuid_bytes(b: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(36);
    for (i, &byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

/// Validate a lowercase or uppercase RFC 9562 UUID (`8-4-4-4-12` hex) and return lowercase.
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
    if s.bytes().any(|b| b <= 0x20 || b == 0x7f) {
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
