//! Pure-Rust X.509 certificate management (`std/cert`, `Task 18.8`):
//! PEM/DER parsing, inspection, SHA-256 fingerprinting, validity checks,
//! RFC 6125 hostname verification, fail-closed chain verification,
//! self-signed certificate generation, PKCS#10 CSR creation, and CA CSR signing.

use super::asn1_der::{
    TAG_BIT_STRING, TAG_BOOLEAN, TAG_GENERALIZED_TIME, TAG_INTEGER, TAG_OCTET_STRING, TAG_OID,
    TAG_PRINTABLE_STRING, TAG_SEQUENCE, TAG_SET, TAG_UTC_TIME, TAG_UTF8_STRING, encode_bit_string,
    encode_integer, encode_sequence, encode_tlv, expect_tag, pem_decode, pem_encode, read_tlv,
};
use super::crypto_ext::{
    ed25519_keygen, ed25519_public_from_seed, ed25519_sign, ed25519_verify, random_bytes,
};
use crate::crypto::{sha256_hex, to_hex};
use std::net::IpAddr;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::{SystemTime, UNIX_EPOCH};

const OID_CN: &[u8] = &[0x55, 0x04, 0x03];
const OID_O: &[u8] = &[0x55, 0x04, 0x0a];
const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70];
const OID_RSA_ENC: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const OID_EC_PUB: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_SAN: &[u8] = &[0x55, 0x1d, 0x11];
const OID_BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1d, 0x13];
const OID_EXT_REQ: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x0e];

/// Parsed X.509 certificate representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X509Cert {
    /// Subject Common Name (`CN`).
    pub subject_cn: String,
    /// Subject Organization (`O`).
    pub subject_o: String,
    /// Issuer Common Name (`CN`).
    pub issuer_cn: String,
    /// Issuer Organization (`O`).
    pub issuer_o: String,
    /// Hex-encoded serial number.
    pub serial_hex: String,
    /// Validity start timestamp (UNIX epoch seconds).
    pub not_before: i64,
    /// Validity end timestamp (UNIX epoch seconds).
    pub not_after: i64,
    /// Subject Alternative Names (DNS names and IP literals).
    pub sans: Vec<String>,
    /// Basic Constraints `cA` boolean.
    pub is_ca: bool,
    /// Subject public key algorithm (`"Ed25519"`, `"RSA"`, `"EC"`, or `"Unknown"`).
    pub key_algorithm: String,
    /// Raw subject public key bit-string bytes.
    pub public_key_bytes: Vec<u8>,
    /// Raw TBS certificate DER bytes (for signature verification).
    pub tbs_der: Vec<u8>,
    /// Signature algorithm OID bytes.
    pub sig_alg_oid: Vec<u8>,
    /// Raw signature bytes.
    pub signature_bytes: Vec<u8>,
    /// Original DER bytes of the full certificate.
    pub raw_der: Vec<u8>,
}

/// Summary view returned by [`inspect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertInfo {
    /// Subject Common Name.
    pub subject_cn: String,
    /// Subject Organization.
    pub subject_o: String,
    /// Issuer Common Name.
    pub issuer_cn: String,
    /// Issuer Organization.
    pub issuer_o: String,
    /// Hex serial number.
    pub serial_hex: String,
    /// Validity start (UNIX epoch seconds).
    pub not_before: i64,
    /// Validity end (UNIX epoch seconds).
    pub not_after: i64,
    /// Subject Alternative Names.
    pub sans: Vec<String>,
    /// Whether this certificate is a Certificate Authority.
    pub is_ca: bool,
    /// Public key algorithm name.
    pub key_algorithm: String,
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn parse_asn1_time(tag: u8, bytes: &[u8]) -> Result<i64, &'static str> {
    let s = std::str::from_utf8(bytes).map_err(|_| prpl_diag::stdlib::CERT_INVALID_TIME)?;
    let s = s
        .strip_suffix('Z')
        .ok_or(prpl_diag::stdlib::CERT_TIME_NOT_UTC)?;
    let (year, rest) = if tag == TAG_UTC_TIME && s.len() == 12 {
        let yy: i64 = s[0..2]
            .parse()
            .map_err(|_| prpl_diag::stdlib::CERT_INVALID_UTC_YEAR)?;
        let y = if yy >= 50 { 1900 + yy } else { 2000 + yy };
        (y, &s[2..])
    } else if tag == TAG_GENERALIZED_TIME && s.len() == 14 {
        let y: i64 = s[0..4]
            .parse()
            .map_err(|_| prpl_diag::stdlib::CERT_INVALID_GEN_YEAR)?;
        (y, &s[4..])
    } else {
        return Err(prpl_diag::stdlib::CERT_UNSUPPORTED_TIME);
    };
    let month: i64 = rest[0..2]
        .parse()
        .map_err(|_| prpl_diag::stdlib::CERT_INVALID_MONTH)?;
    let day: i64 = rest[2..4]
        .parse()
        .map_err(|_| prpl_diag::stdlib::CERT_INVALID_DAY)?;
    let hour: i64 = rest[4..6]
        .parse()
        .map_err(|_| prpl_diag::stdlib::CERT_INVALID_HOUR)?;
    let min: i64 = rest[6..8]
        .parse()
        .map_err(|_| prpl_diag::stdlib::CERT_INVALID_MINUTE)?;
    let sec: i64 = rest[8..10]
        .parse()
        .map_err(|_| prpl_diag::stdlib::CERT_INVALID_SECOND)?;
    let days = days_from_civil(year, month, day);
    Ok(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

fn encode_generalized_time(epoch_secs: i64) -> Vec<u8> {
    let days = epoch_secs.div_euclid(86_400);
    let rem = epoch_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let text = format!("{year:04}{month:02}{day:02}{hour:02}{min:02}{sec:02}Z");
    encode_tlv(TAG_GENERALIZED_TIME, text.as_bytes())
}

fn parse_name(der: &[u8]) -> Result<(String, String), &'static str> {
    let mut cn = String::new();
    let mut org = String::new();
    let mut cursor = der;
    while !cursor.is_empty() {
        let (rdn_set, rest) = expect_tag(cursor, TAG_SET)?;
        cursor = rest;
        let mut set_cur = rdn_set.value;
        while !set_cur.is_empty() {
            let (atv, srest) = expect_tag(set_cur, TAG_SEQUENCE)?;
            set_cur = srest;
            let (oid, arest) = expect_tag(atv.value, TAG_OID)?;
            let (val, _) = read_tlv(arest)?;
            let text = std::str::from_utf8(val.value).unwrap_or("").to_owned();
            if oid.value == OID_CN {
                cn = text;
            } else if oid.value == OID_O {
                org = text;
            }
        }
    }
    Ok((cn, org))
}

fn parse_san_extension(ext_bytes: &[u8]) -> Result<Vec<String>, &'static str> {
    let (seq, _) = expect_tag(ext_bytes, TAG_SEQUENCE)?;
    let mut sans = Vec::new();
    let mut cur = seq.value;
    while !cur.is_empty() {
        let (item, rest) = read_tlv(cur)?;
        cur = rest;
        if item.tag == 0x82 {
            if let Ok(dns) = std::str::from_utf8(item.value) {
                sans.push(dns.to_owned());
            }
        } else if item.tag == 0x87 {
            if item.value.len() == 4 {
                let ip = std::net::Ipv4Addr::new(
                    item.value[0],
                    item.value[1],
                    item.value[2],
                    item.value[3],
                );
                sans.push(ip.to_string());
            } else if item.value.len() == 16 {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(item.value);
                sans.push(std::net::Ipv6Addr::from(octets).to_string());
            }
        }
    }
    Ok(sans)
}

fn parse_basic_constraints(ext_bytes: &[u8]) -> Result<bool, &'static str> {
    let (seq, _) = expect_tag(ext_bytes, TAG_SEQUENCE)?;
    if seq.value.is_empty() {
        return Ok(false);
    }
    let (first, _) = read_tlv(seq.value)?;
    Ok(first.tag == TAG_BOOLEAN && first.value.first().copied().unwrap_or(0) != 0)
}

fn parse_extensions(ext_seq_bytes: &[u8]) -> Result<(Vec<String>, bool), &'static str> {
    let (seq, _) = expect_tag(ext_seq_bytes, TAG_SEQUENCE)?;
    let mut sans = Vec::new();
    let mut is_ca = false;
    let mut cur = seq.value;
    while !cur.is_empty() {
        let (ext, rest) = expect_tag(cur, TAG_SEQUENCE)?;
        cur = rest;
        let (oid, erest) = expect_tag(ext.value, TAG_OID)?;
        let (next, erest2) = read_tlv(erest)?;
        let octets = if next.tag == TAG_BOOLEAN {
            expect_tag(erest2, TAG_OCTET_STRING)?.0
        } else if next.tag == TAG_OCTET_STRING {
            next
        } else {
            return Err(prpl_diag::stdlib::CERT_INVALID_EXTENSION);
        };
        if oid.value == OID_SAN {
            sans = parse_san_extension(octets.value)?;
        } else if oid.value == OID_BASIC_CONSTRAINTS {
            is_ca = parse_basic_constraints(octets.value)?;
        }
    }
    Ok((sans, is_ca))
}

fn key_alg_name(oid: &[u8]) -> String {
    if oid == OID_ED25519 {
        "Ed25519".to_owned()
    } else if oid == OID_RSA_ENC {
        "RSA".to_owned()
    } else if oid == OID_EC_PUB {
        "EC".to_owned()
    } else {
        "Unknown".to_owned()
    }
}

fn parse_spki(spki_bytes: &[u8]) -> Result<(String, Vec<u8>), &'static str> {
    let (spki_alg, spki_rest) = expect_tag(spki_bytes, TAG_SEQUENCE)?;
    let (spki_oid, _) = expect_tag(spki_alg.value, TAG_OID)?;
    let (spki_bits, _) = expect_tag(spki_rest, TAG_BIT_STRING)?;
    if spki_bits.value.is_empty() {
        return Err(prpl_diag::stdlib::CERT_EMPTY_PUBKEY);
    }
    Ok((key_alg_name(spki_oid.value), spki_bits.value[1..].to_vec()))
}

fn parse_tbs_extensions(mut cur: &[u8]) -> Result<(Vec<String>, bool), &'static str> {
    let mut sans = Vec::new();
    let mut is_ca = false;
    while !cur.is_empty() {
        let (opt, rest_opt) = read_tlv(cur)?;
        cur = rest_opt;
        if opt.tag == 0xa3 {
            (sans, is_ca) = parse_extensions(opt.value)?;
        }
    }
    Ok((sans, is_ca))
}

fn parse_validity(val_bytes: &[u8]) -> Result<(i64, i64), &'static str> {
    let (start_elem, vrest) = read_tlv(val_bytes)?;
    let (end_elem, _) = read_tlv(vrest)?;
    Ok((
        parse_asn1_time(start_elem.tag, start_elem.value)?,
        parse_asn1_time(end_elem.tag, end_elem.value)?,
    ))
}

struct TbsParsed {
    subject_cn: String,
    subject_o: String,
    issuer_cn: String,
    issuer_o: String,
    serial_hex: String,
    not_before: i64,
    not_after: i64,
    sans: Vec<String>,
    is_ca: bool,
    key_algorithm: String,
    public_key_bytes: Vec<u8>,
}

fn parse_tbs_body(tbs_val: &[u8]) -> Result<TbsParsed, &'static str> {
    let cur = if tbs_val.first() == Some(&0xa0) {
        read_tlv(tbs_val)?.1
    } else {
        tbs_val
    };
    let (serial, cur) = expect_tag(cur, TAG_INTEGER)?;
    let (_tbs_alg, cur) = expect_tag(cur, TAG_SEQUENCE)?;
    let (issuer, cur) = expect_tag(cur, TAG_SEQUENCE)?;
    let (validity, cur) = expect_tag(cur, TAG_SEQUENCE)?;
    let (subject, cur) = expect_tag(cur, TAG_SEQUENCE)?;
    let (spki, cur) = expect_tag(cur, TAG_SEQUENCE)?;
    let (not_before, not_after) = parse_validity(validity.value)?;
    let (issuer_cn, issuer_o) = parse_name(issuer.value)?;
    let (subject_cn, subject_o) = parse_name(subject.value)?;
    let (key_algorithm, public_key_bytes) = parse_spki(spki.value)?;
    let (sans, is_ca) = parse_tbs_extensions(cur)?;
    Ok(TbsParsed {
        subject_cn,
        subject_o,
        issuer_cn,
        issuer_o,
        serial_hex: to_hex(serial.value),
        not_before,
        not_after,
        sans,
        is_ca,
        key_algorithm,
        public_key_bytes,
    })
}

/// Parse an X.509 certificate from raw DER bytes.
pub fn parse_der(der: &[u8]) -> Result<X509Cert, &'static str> {
    let (cert_seq, _) = expect_tag(der, TAG_SEQUENCE)?;
    let (tbs, rest) = expect_tag(cert_seq.value, TAG_SEQUENCE)?;
    let (sig_alg, rest) = expect_tag(rest, TAG_SEQUENCE)?;
    let (sig_bits, _) = expect_tag(rest, TAG_BIT_STRING)?;
    let (sig_oid, _) = expect_tag(sig_alg.value, TAG_OID)?;
    if sig_bits.value.is_empty() {
        return Err(prpl_diag::stdlib::CERT_EMPTY_SIG);
    }
    let parsed = parse_tbs_body(tbs.value)?;
    Ok(X509Cert {
        subject_cn: parsed.subject_cn,
        subject_o: parsed.subject_o,
        issuer_cn: parsed.issuer_cn,
        issuer_o: parsed.issuer_o,
        serial_hex: parsed.serial_hex,
        not_before: parsed.not_before,
        not_after: parsed.not_after,
        sans: parsed.sans,
        is_ca: parsed.is_ca,
        key_algorithm: parsed.key_algorithm,
        public_key_bytes: parsed.public_key_bytes,
        tbs_der: tbs.raw.to_vec(),
        sig_alg_oid: sig_oid.value.to_vec(),
        signature_bytes: sig_bits.value[1..].to_vec(),
        raw_der: der.to_vec(),
    })
}

/// Parse an X.509 certificate from PEM text.
pub fn parse_pem(pem: &str) -> Result<X509Cert, &'static str> {
    let (_, der) = pem_decode(pem, Some("CERTIFICATE"))?;
    parse_der(&der)
}

/// Return structured inspection metadata for an [`X509Cert`].
pub fn inspect(cert: &X509Cert) -> CertInfo {
    CertInfo {
        subject_cn: cert.subject_cn.clone(),
        subject_o: cert.subject_o.clone(),
        issuer_cn: cert.issuer_cn.clone(),
        issuer_o: cert.issuer_o.clone(),
        serial_hex: cert.serial_hex.clone(),
        not_before: cert.not_before,
        not_after: cert.not_after,
        sans: cert.sans.clone(),
        is_ca: cert.is_ca,
        key_algorithm: cert.key_algorithm.clone(),
    }
}

/// Compute lowercase hex SHA-256 fingerprint of the certificate DER encoding.
pub fn fingerprint_sha256(cert: &X509Cert) -> String {
    sha256_hex(&cert.raw_der)
}

/// Return `true` if `epoch_secs` falls within `[not_before, not_after]`.
pub const fn is_valid_at(cert: &X509Cert, epoch_secs: i64) -> bool {
    epoch_secs >= cert.not_before && epoch_secs <= cert.not_after
}

fn dns_pattern_matches(pattern: &str, host: &str) -> bool {
    let pat = pattern.trim_end_matches('.').to_ascii_lowercase();
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if pat == h {
        return true;
    }
    if let Some(rest) = pat.strip_prefix("*.") {
        if !rest.contains('.') || rest.contains('*') {
            return false;
        }
        if let Some((first_label, suffix)) = h.split_once('.') {
            return !first_label.is_empty() && suffix == rest;
        }
    }
    false
}

/// Verify `host` against certificate SANs (or CN fallback when SANs are absent) per RFC 6125.
pub fn verify_hostname(cert: &X509Cert, host: &str) -> bool {
    let target = host.trim();
    if target.is_empty() {
        return false;
    }
    if !cert.sans.is_empty() {
        if let Ok(target_ip) = target.parse::<IpAddr>() {
            return cert
                .sans
                .iter()
                .any(|s| s.parse::<IpAddr>().ok() == Some(target_ip));
        }
        return cert.sans.iter().any(|s| dns_pattern_matches(s, target));
    }
    !cert.subject_cn.is_empty() && dns_pattern_matches(&cert.subject_cn, target)
}

fn verify_ed25519_cert_sig(cert: &X509Cert, issuer: &X509Cert) -> Result<(), &'static str> {
    if cert.sig_alg_oid != OID_ED25519
        || issuer.public_key_bytes.len() != 32
        || cert.signature_bytes.len() != 64
    {
        return Err(prpl_diag::stdlib::CERT_UNSUPPORTED_SIG);
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&issuer.public_key_bytes);
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&cert.signature_bytes);
    if !ed25519_verify(&pk, &cert.tbs_der, &sig) {
        return Err(prpl_diag::stdlib::CERT_SIG_VERIFY_FAILED);
    }
    Ok(())
}

/// Fail-closed verification of a leaf certificate against a trust-anchor CA certificate at `now_secs`.
pub fn verify_chain(leaf_pem: &str, ca_pem: &str, now_secs: i64) -> Result<(), &'static str> {
    let leaf = parse_pem(leaf_pem)?;
    let ca = parse_pem(ca_pem)?;
    if !is_valid_at(&leaf, now_secs) {
        return Err(prpl_diag::stdlib::CERT_LEAF_TIME_INVALID);
    }
    if !is_valid_at(&ca, now_secs) {
        return Err(prpl_diag::stdlib::CERT_CA_TIME_INVALID);
    }
    if !ca.is_ca {
        return Err(prpl_diag::stdlib::CERT_ISSUER_NOT_CA);
    }
    if leaf.issuer_cn != ca.subject_cn || leaf.issuer_o != ca.subject_o {
        return Err(prpl_diag::stdlib::CERT_ISSUER_MISMATCH);
    }
    verify_ed25519_cert_sig(&ca, &ca)?;
    verify_ed25519_cert_sig(&leaf, &ca)?;
    Ok(())
}

fn build_name(cn: &str, org: Option<&str>) -> Vec<u8> {
    let mut rdns = Vec::new();
    let cn_atv = encode_sequence(&[
        &encode_tlv(TAG_OID, OID_CN),
        &encode_tlv(TAG_UTF8_STRING, cn.as_bytes()),
    ]);
    rdns.extend_from_slice(&encode_tlv(TAG_SET, &cn_atv));
    if let Some(o) = org
        && !o.is_empty()
    {
        let o_atv = encode_sequence(&[
            &encode_tlv(TAG_OID, OID_O),
            &encode_tlv(TAG_PRINTABLE_STRING, o.as_bytes()),
        ]);
        rdns.extend_from_slice(&encode_tlv(TAG_SET, &o_atv));
    }
    encode_tlv(TAG_SEQUENCE, &rdns)
}

fn build_ed25519_alg() -> Vec<u8> {
    encode_sequence(&[&encode_tlv(TAG_OID, OID_ED25519)])
}

fn build_san_ext(sans: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for &s in sans {
        if let Ok(IpAddr::V4(v4)) = s.parse::<IpAddr>() {
            body.extend_from_slice(&encode_tlv(0x87, &v4.octets()));
        } else if let Ok(IpAddr::V6(v6)) = s.parse::<IpAddr>() {
            body.extend_from_slice(&encode_tlv(0x87, &v6.octets()));
        } else {
            body.extend_from_slice(&encode_tlv(0x82, s.as_bytes()));
        }
    }
    let san_seq = encode_tlv(TAG_SEQUENCE, &body);
    encode_sequence(&[
        &encode_tlv(TAG_OID, OID_SAN),
        &encode_tlv(TAG_OCTET_STRING, &san_seq),
    ])
}

fn build_bc_ext(is_ca: bool) -> Vec<u8> {
    let inner = if is_ca {
        encode_sequence(&[&encode_tlv(TAG_BOOLEAN, &[0xff])])
    } else {
        encode_sequence(&[])
    };
    encode_sequence(&[
        &encode_tlv(TAG_OID, OID_BASIC_CONSTRAINTS),
        &encode_tlv(TAG_BOOLEAN, &[0xff]),
        &encode_tlv(TAG_OCTET_STRING, &inner),
    ])
}

fn build_signed_cert(
    subject_cn: &str,
    issuer_cn: &str,
    subject_pk: &[u8; 32],
    signer_seed: &[u8; 32],
    sans: &[&str],
    is_ca: bool,
    days: u32,
) -> Result<String, &'static str> {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    let now = crate::time::utc_now_ms() / 1_000;
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| prpl_diag::stdlib::SYSTEM_CLOCK_BEFORE_EPOCH)?
        .as_secs()
        .cast_signed();
    let serial_bytes = random_bytes(16)?;
    let version = encode_tlv(0xa0, &encode_integer(&[2])); // v3
    let serial = encode_integer(&serial_bytes);
    let alg = build_ed25519_alg();
    let issuer = build_name(issuer_cn, Some("PRPL"));
    let validity = encode_sequence(&[
        &encode_generalized_time(now - 60),
        &encode_generalized_time(now + i64::from(days) * 86_400),
    ]);
    let subject = build_name(subject_cn, Some("PRPL"));
    let spki = encode_sequence(&[&alg, &encode_bit_string(subject_pk)]);
    let mut ext_body = build_bc_ext(is_ca);
    if !sans.is_empty() {
        ext_body.extend_from_slice(&build_san_ext(sans));
    }
    let exts = encode_tlv(0xa3, &encode_tlv(TAG_SEQUENCE, &ext_body));
    let tbs = encode_sequence(&[
        &version, &serial, &alg, &issuer, &validity, &subject, &spki, &exts,
    ]);
    let sig = ed25519_sign(signer_seed, &tbs);
    let cert_der = encode_sequence(&[&tbs, &alg, &encode_bit_string(&sig)]);
    Ok(pem_encode("CERTIFICATE", &cert_der))
}

fn encode_pkcs8_ed25519(seed: &[u8; 32]) -> String {
    let inner_key = encode_tlv(TAG_OCTET_STRING, seed);
    let pkcs8 = encode_sequence(&[
        &encode_integer(&[0]),
        &build_ed25519_alg(),
        &encode_tlv(TAG_OCTET_STRING, &inner_key),
    ]);
    pem_encode("PRIVATE KEY", &pkcs8)
}

fn decode_pkcs8_ed25519(pem: &str) -> Result<[u8; 32], &'static str> {
    let (_, der) = pem_decode(pem, Some("PRIVATE KEY"))?;
    let (seq, _) = expect_tag(&der, TAG_SEQUENCE)?;
    let (_ver, rest) = expect_tag(seq.value, TAG_INTEGER)?;
    let (alg, rest) = expect_tag(rest, TAG_SEQUENCE)?;
    let (oid, _) = expect_tag(alg.value, TAG_OID)?;
    if oid.value != OID_ED25519 {
        return Err(prpl_diag::stdlib::CERT_UNSUPPORTED_PRIVKEY);
    }
    let (oct, _) = expect_tag(rest, TAG_OCTET_STRING)?;
    let (seed_oct, _) = expect_tag(oct.value, TAG_OCTET_STRING)?;
    if seed_oct.value.len() != 32 {
        return Err(prpl_diag::stdlib::CERT_INVALID_ED25519_LEN);
    }
    let mut seed = [0u8; 32];
    seed.copy_from_slice(seed_oct.value);
    Ok(seed)
}

/// Generate a self-signed Ed25519 X.509 v3 CA certificate and PKCS#8 private key in PEM format.
pub fn generate_self_signed(
    cn: &str,
    sans: &[&str],
    days: u32,
) -> Result<(String, String), &'static str> {
    if cn.trim().is_empty() || days == 0 {
        return Err(prpl_diag::stdlib::CERT_INVALID_SELF_SIGNED_PARAMS);
    }
    let (seed, pk) = ed25519_keygen()?;
    let cert_pem = build_signed_cert(cn, cn, &pk, &seed, sans, true, days)?;
    let key_pem = encode_pkcs8_ed25519(&seed);
    Ok((cert_pem, key_pem))
}

/// Create an RFC 2986 PKCS#10 Certificate Signing Request (CSR) and Ed25519 private key in PEM.
pub fn create_csr(cn: &str, sans: &[&str]) -> Result<(String, String), &'static str> {
    if cn.trim().is_empty() {
        return Err(prpl_diag::stdlib::CERT_INVALID_CSR_CN);
    }
    let (seed, pk) = ed25519_keygen()?;
    let alg = build_ed25519_alg();
    let subject = build_name(cn, Some("PRPL"));
    let spki = encode_sequence(&[&alg, &encode_bit_string(&pk)]);
    let attrs = if sans.is_empty() {
        encode_tlv(0xa0, &[])
    } else {
        let san_ext = build_san_ext(sans);
        let ext_list = encode_tlv(TAG_SEQUENCE, &san_ext);
        let ext_set = encode_tlv(TAG_SET, &ext_list);
        let attr = encode_sequence(&[&encode_tlv(TAG_OID, OID_EXT_REQ), &ext_set]);
        encode_tlv(0xa0, &attr)
    };
    let cri = encode_sequence(&[&encode_integer(&[0]), &subject, &spki, &attrs]);
    let sig = ed25519_sign(&seed, &cri);
    let csr_der = encode_sequence(&[&cri, &alg, &encode_bit_string(&sig)]);
    Ok((
        pem_encode("CERTIFICATE REQUEST", &csr_der),
        encode_pkcs8_ed25519(&seed),
    ))
}

fn extract_csr_sans(ccur: &[u8]) -> Result<Vec<String>, &'static str> {
    if ccur.is_empty() {
        return Ok(Vec::new());
    }
    let (attrs, _) = read_tlv(ccur)?;
    if attrs.tag != 0xa0 || attrs.value.is_empty() {
        return Ok(Vec::new());
    }
    let (attr, _) = expect_tag(attrs.value, TAG_SEQUENCE)?;
    let (aoid, arest) = expect_tag(attr.value, TAG_OID)?;
    if aoid.value != OID_EXT_REQ {
        return Ok(Vec::new());
    }
    let (aset, _) = expect_tag(arest, TAG_SET)?;
    Ok(parse_extensions(aset.value)?.0)
}

struct CsrEnvelope {
    cri_raw: Vec<u8>,
    cri_val: Vec<u8>,
    sig: [u8; 64],
}

fn parse_csr_envelope(csr_der: &[u8]) -> Result<CsrEnvelope, &'static str> {
    let (csr_seq, _) = expect_tag(csr_der, TAG_SEQUENCE)?;
    let (cri, rest) = expect_tag(csr_seq.value, TAG_SEQUENCE)?;
    let (alg, rest) = expect_tag(rest, TAG_SEQUENCE)?;
    let (oid, _) = expect_tag(alg.value, TAG_OID)?;
    let (sig_bits, _) = expect_tag(rest, TAG_BIT_STRING)?;
    if oid.value != OID_ED25519 || sig_bits.value.len() != 65 {
        return Err(prpl_diag::stdlib::CERT_UNSUPPORTED_CSR_SIG);
    }
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_bits.value[1..]);
    Ok(CsrEnvelope {
        cri_raw: cri.raw.to_vec(),
        cri_val: cri.value.to_vec(),
        sig,
    })
}

fn verify_and_parse_csr(csr_pem: &str) -> Result<(String, [u8; 32], Vec<String>), &'static str> {
    let (_, csr_der) = pem_decode(csr_pem, Some("CERTIFICATE REQUEST"))?;
    let env = parse_csr_envelope(&csr_der)?;
    let (_ver, ccur) = expect_tag(&env.cri_val, TAG_INTEGER)?;
    let (subject, ccur) = expect_tag(ccur, TAG_SEQUENCE)?;
    let (spki, ccur) = expect_tag(ccur, TAG_SEQUENCE)?;
    let (subject_cn, _) = parse_name(subject.value)?;
    let (_, pk_bytes) = parse_spki(spki.value)?;
    if pk_bytes.len() != 32 {
        return Err(prpl_diag::stdlib::CERT_INVALID_CSR_PUBKEY);
    }
    let mut sub_pk = [0u8; 32];
    sub_pk.copy_from_slice(&pk_bytes);
    if !ed25519_verify(&sub_pk, &env.cri_raw, &env.sig) {
        return Err(prpl_diag::stdlib::CERT_CSR_SIG_FAILED);
    }
    Ok((subject_cn, sub_pk, extract_csr_sans(ccur)?))
}

/// Verify a PKCS#10 CSR and sign a new X.509 v3 leaf certificate using the CA certificate & private key.
pub fn sign_csr(
    csr_pem: &str,
    ca_cert_pem: &str,
    ca_key_pem: &str,
    days: u32,
) -> Result<String, &'static str> {
    if days == 0 {
        return Err(prpl_diag::stdlib::CERT_INVALID_DAYS);
    }
    let ca_cert = parse_pem(ca_cert_pem)?;
    if !ca_cert.is_ca {
        return Err(prpl_diag::stdlib::CERT_SIGNER_NOT_CA);
    }
    let ca_seed = decode_pkcs8_ed25519(ca_key_pem)?;
    if ca_cert.public_key_bytes != ed25519_public_from_seed(&ca_seed) {
        return Err(prpl_diag::stdlib::CERT_CA_KEY_MISMATCH);
    }
    let (subject_cn, sub_pk, csr_sans) = verify_and_parse_csr(csr_pem)?;
    let san_refs: Vec<&str> = csr_sans.iter().map(String::as_str).collect();
    build_signed_cert(
        &subject_cn,
        &ca_cert.subject_cn,
        &sub_pk,
        &ca_seed,
        &san_refs,
        false,
        days,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_signed_csr_signing_and_chain_verification() {
        let (ca_pem, ca_key) = generate_self_signed("PRPL Root CA", &[], 365).unwrap();
        let ca = parse_pem(&ca_pem).unwrap();
        let info = inspect(&ca);
        assert_eq!(info.subject_cn, "PRPL Root CA");
        assert!(info.is_ca);
        assert_eq!(info.key_algorithm, "Ed25519");
        assert_eq!(fingerprint_sha256(&ca).len(), 64);

        let (csr_pem, _leaf_key) =
            create_csr("api.example.com", &["*.example.com", "127.0.0.1"]).unwrap();
        let leaf_pem = sign_csr(&csr_pem, &ca_pem, &ca_key, 90).unwrap();
        let leaf = parse_pem(&leaf_pem).unwrap();
        assert!(!leaf.is_ca);
        assert!(verify_hostname(&leaf, "api.example.com"));
        assert!(verify_hostname(&leaf, "127.0.0.1"));
        assert!(!verify_hostname(&leaf, "a.b.example.com"));
        assert!(!verify_hostname(&leaf, "evil.org"));

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .cast_signed();
        assert!(is_valid_at(&leaf, now));
        assert!(verify_chain(&leaf_pem, &ca_pem, now).is_ok());
        // Fail-closed on expiry
        assert!(verify_chain(&leaf_pem, &ca_pem, now + 400 * 86_400).is_err());
        // Fail-closed on wrong CA
        let (other_ca, _) = generate_self_signed("Other CA", &[], 365).unwrap();
        assert!(verify_chain(&leaf_pem, &other_ca, now).is_err());
    }
}
