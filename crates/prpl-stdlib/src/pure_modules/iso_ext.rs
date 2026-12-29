//! Extended ISO & RFC standard primitives (`std/iso`, `Task 18.10`):
//! ISO 8601 durations/week-dates/ordinal-dates, ISO 3166-2 subdivisions,
//! ISO 639-1/2 languages, ISO 7064 Mod 97-10, RFC 9562 UUID v5, ULID,
//! RFC 5952 canonical IP, CIDR containment, and `SemVer` range matching.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

/// Parsed ISO 8601 duration (`[-]P[nY][nM][nW][nD][T[nH][nM][nS]]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IsoDuration {
    /// Whether the duration has a leading `-` sign.
    pub negative: bool,
    /// Calendar years (`Y`).
    pub years: u64,
    /// Calendar months (`M` in date section).
    pub months: u64,
    /// Calendar weeks (`W`).
    pub weeks: u64,
    /// Calendar days (`D`).
    pub days: u64,
    /// Hours (`H`).
    pub hours: u64,
    /// Minutes (`M` in time section).
    pub minutes: u64,
    /// Seconds (`S`).
    pub seconds: u64,
}

fn apply_duration_unit(
    dur: &mut IsoDuration,
    in_time: bool,
    ch: char,
    val: u64,
) -> Result<(), &'static str> {
    match (in_time, ch) {
        (false, 'Y') => dur.years = val,
        (false, 'M') => dur.months = val,
        (false, 'W') => dur.weeks = val,
        (false, 'D') => dur.days = val,
        (true, 'H') => dur.hours = val,
        (true, 'M') => dur.minutes = val,
        (true, 'S') => dur.seconds = val,
        _ => return Err(prpl_diag::stdlib::ISO_DURATION_UNIT),
    }
    Ok(())
}

/// Parse an ISO 8601 duration string.
pub fn iso8601_duration_parse(raw: &str) -> Result<IsoDuration, &'static str> {
    let s = raw.trim();
    let (negative, rest) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let rest = rest
        .strip_prefix('P')
        .ok_or(prpl_diag::stdlib::ISO_DURATION_INVALID)?;
    let mut dur = IsoDuration {
        negative,
        ..IsoDuration::default()
    };
    let mut in_time = false;
    let mut num_buf = String::new();
    let mut any_part = false;
    for ch in rest.chars() {
        if ch == 'T' {
            if in_time || !num_buf.is_empty() {
                return Err(prpl_diag::stdlib::ISO_DURATION_TIME_SEP);
            }
            in_time = true;
            continue;
        }
        if ch.is_ascii_digit() {
            num_buf.push(ch);
            continue;
        }
        let val: u64 = num_buf
            .parse()
            .map_err(|_| prpl_diag::stdlib::ISO_DURATION_NUMBER)?;
        num_buf.clear();
        apply_duration_unit(&mut dur, in_time, ch, val)?;
        any_part = true;
    }
    if !num_buf.is_empty() || !any_part {
        return Err(prpl_diag::stdlib::ISO_DURATION_INCOMPLETE);
    }
    Ok(dur)
}

/// Format an [`IsoDuration`] in canonical ISO 8601 form.
pub fn iso8601_duration_format(d: &IsoDuration) -> String {
    let mut out = String::new();
    if d.negative {
        out.push('-');
    }
    out.push('P');
    if d.years > 0 {
        let _ = write!(out, "{}Y", d.years);
    }
    if d.months > 0 {
        let _ = write!(out, "{}M", d.months);
    }
    if d.weeks > 0 {
        let _ = write!(out, "{}W", d.weeks);
    }
    if d.days > 0 {
        let _ = write!(out, "{}D", d.days);
    }
    if d.hours > 0 || d.minutes > 0 || d.seconds > 0 {
        out.push('T');
        if d.hours > 0 {
            let _ = write!(out, "{}H", d.hours);
        }
        if d.minutes > 0 {
            let _ = write!(out, "{}M", d.minutes);
        }
        if d.seconds > 0 {
            let _ = write!(out, "{}S", d.seconds);
        }
    }
    if out == "P" || out == "-P" {
        return "PT0S".to_owned();
    }
    out
}

const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn day_of_year(year: i32, month: u32, day: u32) -> Result<u32, &'static str> {
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return Err(prpl_diag::stdlib::ISO_INVALID_DATE);
    }
    let mut doy = day;
    for m in 1..month {
        doy += days_in_month(year, m);
    }
    Ok(doy)
}

/// Sakamoto weekday algorithm: returns ISO weekday 1 (Monday) ..= 7 (Sunday).
fn iso_weekday(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    #[allow(clippy::cast_possible_wrap)]
    let w = (y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day as i32).rem_euclid(7);
    if w == 0 { 7 } else { w.cast_unsigned() }
}

const fn iso_weeks_in_year(year: i32) -> u32 {
    let jan1 = {
        let y = year - 1;
        let w = (y + y / 4 - y / 100 + y / 400 + 1).rem_euclid(7);
        if w == 0 { 7 } else { w.cast_unsigned() }
    };
    if jan1 == 4 || (jan1 == 3 && is_leap_year(year)) {
        53
    } else {
        52
    }
}

/// Format a calendar date as an ISO 8601 ordinal date (`YYYY-DDD`).
pub fn iso8601_ordinal_date(year: i32, month: u32, day: u32) -> Result<String, &'static str> {
    let doy = day_of_year(year, month, day)?;
    Ok(format!("{year:04}-{doy:03}"))
}

/// Format a calendar date as an ISO 8601 week date (`YYYY-Www-D`).
pub fn iso8601_week_date(year: i32, month: u32, day: u32) -> Result<String, &'static str> {
    let doy = day_of_year(year, month, day)?;
    let dow = iso_weekday(year, month, day);
    #[allow(clippy::cast_possible_wrap)]
    let raw_week = (doy as i32 - dow as i32 + 10) / 7;
    let (iso_year, iso_week) = if raw_week < 1 {
        (year - 1, iso_weeks_in_year(year - 1))
    } else if raw_week.cast_unsigned() > iso_weeks_in_year(year) {
        (year + 1, 1)
    } else {
        (year, raw_week.cast_unsigned())
    };
    Ok(format!("{iso_year:04}-W{iso_week:02}-{dow}"))
}

const SUBDIVISIONS: &[(&str, &str)] = &[
    ("BG-22", "Sofia (stolitsa)"),
    ("CA-BC", "British Columbia"),
    ("CA-ON", "Ontario"),
    ("CA-QC", "Quebec"),
    ("DE-BE", "Berlin"),
    ("DE-BY", "Bayern"),
    ("DE-HH", "Hamburg"),
    ("FR-75", "Paris"),
    ("GB-ENG", "England"),
    ("GB-SCT", "Scotland"),
    ("GB-WLS", "Wales"),
    ("JP-13", "Tokyo"),
    ("US-CA", "California"),
    ("US-NY", "New York"),
    ("US-TX", "Texas"),
    ("US-WA", "Washington"),
];

/// Validate and normalize an ISO 3166-2 subdivision code (`CC-XXX`).
pub fn subdivision(raw: &str) -> Result<String, &'static str> {
    let s = raw.trim().to_ascii_uppercase();
    let (cc, sub) = s
        .split_once('-')
        .ok_or(prpl_diag::stdlib::ISO_INVALID_SUBDIVISION)?;
    if cc.len() != 2
        || !cc.bytes().all(|b| b.is_ascii_uppercase())
        || !(1..=3).contains(&sub.len())
        || !sub.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(prpl_diag::stdlib::ISO_INVALID_SUBDIVISION);
    }
    Ok(s)
}

/// List built-in ISO 3166-2 subdivisions for a given ISO 3166-1 alpha-2 country code.
pub fn subdivisions(country: &str) -> Vec<(&'static str, &'static str)> {
    let prefix = format!("{}-", country.trim().to_ascii_uppercase());
    SUBDIVISIONS
        .iter()
        .copied()
        .filter(|(code, _)| code.starts_with(&prefix))
        .collect()
}

const LANGUAGES: &[(&str, &str, &str)] = &[
    ("ar", "ara", "Arabic"),
    ("bg", "bul", "Bulgarian"),
    ("de", "deu", "German"),
    ("en", "eng", "English"),
    ("es", "spa", "Spanish"),
    ("fr", "fra", "French"),
    ("hi", "hin", "Hindi"),
    ("it", "ita", "Italian"),
    ("ja", "jpn", "Japanese"),
    ("ko", "kor", "Korean"),
    ("nl", "nld", "Dutch"),
    ("pl", "pol", "Polish"),
    ("pt", "por", "Portuguese"),
    ("ru", "rus", "Russian"),
    ("tr", "tur", "Turkish"),
    ("uk", "ukr", "Ukrainian"),
    ("zh", "zho", "Chinese"),
];

/// Look up an ISO 639-1 (2-letter) or ISO 639-2/T (3-letter) language entry.
pub fn language(raw: &str) -> Result<(&'static str, &'static str, &'static str), &'static str> {
    let q = raw.trim().to_ascii_lowercase();
    LANGUAGES
        .iter()
        .copied()
        .find(|(a2, a3, _)| *a2 == q || *a3 == q)
        .ok_or(prpl_diag::stdlib::ISO_UNKNOWN_LANGUAGE)
}

/// Return all registered ISO 639-1/639-2 language tuples `(alpha2, alpha3, english_name)`.
pub const fn languages() -> &'static [(&'static str, &'static str, &'static str)] {
    LANGUAGES
}

fn mod97_remainder(input: &str) -> Result<u32, &'static str> {
    let mut rem = 0u32;
    let mut count = 0usize;
    for ch in input.chars() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        let up = ch.to_ascii_uppercase();
        if up.is_ascii_digit() {
            rem = (rem * 10 + u32::from(up as u8 - b'0')) % 97;
            count += 1;
        } else if up.is_ascii_uppercase() {
            let val = u32::from(up as u8 - b'A') + 10;
            rem = (rem * 100 + val) % 97;
            count += 1;
        } else {
            return Err(prpl_diag::stdlib::ISO_MOD97_CHAR);
        }
    }
    if count == 0 {
        return Err(prpl_diag::stdlib::ISO_MOD97_EMPTY);
    }
    Ok(rem)
}

/// Compute ISO 7064 Mod 97-10 two-digit check value (`98 - (input * 100 mod 97)`).
pub fn mod97_compute(input: &str) -> Result<u8, &'static str> {
    let rem = mod97_remainder(&format!("{input}00"))?;
    #[allow(clippy::cast_possible_truncation)]
    Ok((98 - rem) as u8)
}

/// Verify an ISO 7064 Mod 97-10 payload whose remainder must equal `1`.
pub fn mod97_check(input: &str) -> bool {
    mod97_remainder(input).is_ok_and(|rem| rem == 1)
}

#[allow(clippy::many_single_char_names)]
fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut padded = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn parse_uuid_bytes(raw: &str) -> Result<[u8; 16], &'static str> {
    let hex: String = raw.chars().filter(|&c| c != '-').collect();
    if hex.len() != 32 {
        return Err(prpl_diag::stdlib::ISO_INVALID_UUID_NS);
    }
    let decoded = crate::crypto::from_hex(&hex).ok_or(prpl_diag::stdlib::ISO_INVALID_UUID_NS)?;
    let mut out = [0u8; 16];
    out.copy_from_slice(&decoded);
    Ok(out)
}

/// Generate an RFC 9562 / RFC 4122 Version 5 (SHA-1 namespace) UUID.
pub fn uuid_v5(namespace_uuid: &str, name: &str) -> Result<String, &'static str> {
    let ns = parse_uuid_bytes(namespace_uuid)?;
    let mut buf = Vec::with_capacity(16 + name.len());
    buf.extend_from_slice(&ns);
    buf.extend_from_slice(name.as_bytes());
    let digest = sha1_bytes(&buf);
    let mut u = [0u8; 16];
    u.copy_from_slice(&digest[..16]);
    u[6] = (u[6] & 0x0f) | 0x50; // version 5
    u[8] = (u[8] & 0x3f) | 0x80; // RFC 4122 variant
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        u[0],
        u[1],
        u[2],
        u[3],
        u[4],
        u[5],
        u[6],
        u[7],
        u[8],
        u[9],
        u[10],
        u[11],
        u[12],
        u[13],
        u[14],
        u[15]
    ))
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Encode a 26-character Crockford Base32 ULID from a 48-bit millisecond timestamp and 80-bit entropy.
pub fn ulid_from_parts(timestamp_ms: u64, entropy: [u8; 10]) -> String {
    let mut raw = [0u8; 16];
    raw[0..6].copy_from_slice(&timestamp_ms.to_be_bytes()[2..8]);
    raw[6..16].copy_from_slice(&entropy);
    let val = u128::from_be_bytes(raw);
    let mut out = [0u8; 26];
    for (i, slot) in out.iter_mut().enumerate() {
        let shift = (25 - i) * 5;
        let idx = ((val >> shift) & 0x1f) as usize;
        *slot = CROCKFORD[idx];
    }
    String::from_utf8(out.to_vec()).unwrap_or_default()
}

/// Generate a fresh ULID using the current system time and OS CSPRNG entropy.
pub fn ulid_new() -> Result<String, &'static str> {
    #[cfg(not(target_arch = "wasm32"))]
    let (ms, rand_hex) = {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| prpl_diag::stdlib::SYSTEM_CLOCK_BEFORE_EPOCH)?;
        #[allow(clippy::cast_possible_truncation)]
        let ms = dur.as_millis() as u64;
        (ms, crate::crypto::random_hex(10)?)
    };
    #[cfg(target_arch = "wasm32")]
    let (ms, rand_hex) = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static WASM_ULID_MS: AtomicU64 = AtomicU64::new(1_700_000_000_000);
        let ms = WASM_ULID_MS.fetch_add(1, Ordering::Relaxed);
        (
            ms,
            crate::crypto::sha256_hex(format!("prpl-ulid:{ms}").as_bytes()),
        )
    };
    let bytes = crate::crypto::from_hex(&rand_hex).ok_or(prpl_diag::stdlib::ISO_ENTROPY_DECODE)?;
    let mut entropy = [0u8; 10];
    entropy.copy_from_slice(&bytes[..10]);
    Ok(ulid_from_parts(ms, entropy))
}

/// Canonicalize an IPv4 or IPv6 address per RFC 5952.
pub fn ip_canonical(raw: &str) -> Result<String, &'static str> {
    let addr: IpAddr = raw
        .trim()
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_IP)?;
    Ok(addr.to_string())
}

/// Return `true` if `ip` belongs to the IPv4 or IPv6 `cidr` network (`addr/prefix`).
pub fn cidr_contains(cidr: &str, ip: &str) -> Result<bool, &'static str> {
    let (net_str, prefix_str) = cidr
        .trim()
        .split_once('/')
        .ok_or(prpl_diag::stdlib::ISO_INVALID_CIDR)?;
    let net: IpAddr = net_str
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_CIDR_NET)?;
    let target: IpAddr = ip
        .trim()
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_IP)?;
    let prefix: u32 = prefix_str
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_CIDR_PREFIX)?;
    match (net, target) {
        (IpAddr::V4(n), IpAddr::V4(t)) => {
            if prefix > 32 {
                return Err(prpl_diag::stdlib::ISO_IPV4_PREFIX_OOB);
            }
            let mask = if prefix == 0 {
                0u32
            } else {
                u32::MAX << (32 - prefix)
            };
            Ok((u32::from(n) & mask) == (u32::from(t) & mask))
        }
        (IpAddr::V6(n), IpAddr::V6(t)) => {
            if prefix > 128 {
                return Err(prpl_diag::stdlib::ISO_IPV6_PREFIX_OOB);
            }
            let mask = if prefix == 0 {
                0u128
            } else {
                u128::MAX << (128 - prefix)
            };
            Ok((u128::from(n) & mask) == (u128::from(t) & mask))
        }
        _ => Ok(false),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SemVerCore(u64, u64, u64);

fn parse_semver_core(raw: &str) -> Result<SemVerCore, &'static str> {
    let base = raw
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    let mut parts = base.split('.');
    let major: u64 = parts
        .next()
        .ok_or(prpl_diag::stdlib::ISO_INVALID_SEMVER)?
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_SEMVER_MAJOR)?;
    let minor: u64 = parts
        .next()
        .unwrap_or("0")
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_SEMVER_MINOR)?;
    let patch: u64 = parts
        .next()
        .unwrap_or("0")
        .parse()
        .map_err(|_| prpl_diag::stdlib::ISO_INVALID_SEMVER_PATCH)?;
    if parts.next().is_some() {
        return Err(prpl_diag::stdlib::ISO_INVALID_SEMVER);
    }
    Ok(SemVerCore(major, minor, patch))
}

fn match_caret(v: SemVerCore, rest: &str) -> Result<bool, &'static str> {
    let base = parse_semver_core(rest)?;
    let upper = if base.0 > 0 {
        SemVerCore(base.0 + 1, 0, 0)
    } else if base.1 > 0 {
        SemVerCore(0, base.1 + 1, 0)
    } else {
        SemVerCore(0, 0, base.2 + 1)
    };
    Ok(v >= base && v < upper)
}

fn match_comparator(v: SemVerCore, comp: &str) -> Result<bool, &'static str> {
    let c = comp.trim();
    if matches!(c, "" | "*" | "x" | "X") {
        return Ok(true);
    }
    if let Some(rest) = c.strip_prefix(">=") {
        return Ok(v >= parse_semver_core(rest)?);
    }
    if let Some(rest) = c.strip_prefix("<=") {
        return Ok(v <= parse_semver_core(rest)?);
    }
    if let Some(rest) = c.strip_prefix('>') {
        return Ok(v > parse_semver_core(rest)?);
    }
    if let Some(rest) = c.strip_prefix('<') {
        return Ok(v < parse_semver_core(rest)?);
    }
    if let Some(rest) = c.strip_prefix('^') {
        return match_caret(v, rest);
    }
    if let Some(rest) = c.strip_prefix('~') {
        let base = parse_semver_core(rest)?;
        return Ok(v >= base && v < SemVerCore(base.0, base.1 + 1, 0));
    }
    Ok(v == parse_semver_core(c.strip_prefix('=').unwrap_or(c))?)
}

/// Evaluate whether `version` satisfies a `SemVer` range (`^`, `~`, `>=`, `<=`, `>`, `<`, `=`, `*`, space-AND, `||`-OR).
pub fn semver_satisfies(version: &str, range: &str) -> Result<bool, &'static str> {
    let v = parse_semver_core(version)?;
    for or_clause in range.split("||") {
        let mut clause_ok = true;
        for part in or_clause.split_whitespace() {
            if !match_comparator(v, part)? {
                clause_ok = false;
                break;
            }
        }
        if clause_ok {
            return Ok(true);
        }
    }
    Ok(false)
}

#[allow(dead_code)]
fn _assert_ip_types(_a: Ipv4Addr, _b: Ipv6Addr) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_iso8601_dates() {
        let d = iso8601_duration_parse("P1Y2M3DT4H5M6S").unwrap();
        assert_eq!(iso8601_duration_format(&d), "P1Y2M3DT4H5M6S");
        assert_eq!(iso8601_ordinal_date(2024, 3, 1).unwrap(), "2024-061");
        assert_eq!(iso8601_week_date(2020, 12, 31).unwrap(), "2020-W53-4");
        assert_eq!(iso8601_week_date(2021, 1, 1).unwrap(), "2020-W53-5");
        assert_eq!(iso8601_week_date(2026, 1, 1).unwrap(), "2026-W01-4");
    }

    #[test]
    fn subdivisions_languages_and_mod97() {
        assert_eq!(subdivision("us-ca").unwrap(), "US-CA");
        assert!(!subdivisions("US").is_empty());
        assert_eq!(language("bg").unwrap(), ("bg", "bul", "Bulgarian"));
        assert_eq!(language("eng").unwrap(), ("en", "eng", "English"));
        assert!(languages().len() >= 15);
        let check = mod97_compute("123456").unwrap();
        let full = format!("123456{check:02}");
        assert!(mod97_check(&full));
        assert!(!mod97_check("12345600"));
    }

    #[test]
    fn uuid_v5_ulid_ip_cidr_and_semver() {
        // RFC 9562 Appendix A.4 DNS namespace + "www.example.com"
        let u = uuid_v5("6ba7b810-9dad-11d1-80b4-00c04fd430c8", "www.example.com").unwrap();
        assert_eq!(u, "2ed6657d-e927-568b-95e1-2665a8aea6a2");
        let ulid = ulid_new().unwrap();
        assert_eq!(ulid.len(), 26);
        assert_eq!(
            ip_canonical("2001:0db8:0000:0000:0000:0000:0000:0001").unwrap(),
            "2001:db8::1"
        );
        assert!(cidr_contains("10.0.0.0/8", "10.42.1.9").unwrap());
        assert!(!cidr_contains("10.0.0.0/8", "192.168.1.1").unwrap());
        assert!(cidr_contains("2001:db8::/32", "2001:db8::cafe").unwrap());
        assert!(semver_satisfies("1.4.2", "^1.2.0").unwrap());
        assert!(!semver_satisfies("2.0.0", "^1.2.0").unwrap());
        assert!(semver_satisfies("1.2.9", "~1.2.3").unwrap());
        assert!(semver_satisfies("3.1.0", ">=1.0.0 <2.0.0 || >=3.0.0").unwrap());
    }
}
