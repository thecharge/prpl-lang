//! Minimal pure-Rust ASN.1 DER reader/writer and PEM encoder/decoder for `std/cert`.

use crate::encoding::{base64_decode_bytes, base64_encode_bytes};
use std::fmt::Write as _;

/// ASN.1 DER universal and context-specific tags used by X.509 / PKCS#8 / PKCS#10.
pub const TAG_BOOLEAN: u8 = 0x01;
pub const TAG_INTEGER: u8 = 0x02;
pub const TAG_BIT_STRING: u8 = 0x03;
pub const TAG_OCTET_STRING: u8 = 0x04;
pub const TAG_OID: u8 = 0x06;
pub const TAG_UTF8_STRING: u8 = 0x0c;
pub const TAG_PRINTABLE_STRING: u8 = 0x13;
pub const TAG_UTC_TIME: u8 = 0x17;
pub const TAG_GENERALIZED_TIME: u8 = 0x18;
pub const TAG_SEQUENCE: u8 = 0x30;
pub const TAG_SET: u8 = 0x31;

/// Parsed ASN.1 DER TLV element.
#[derive(Debug, Clone, Copy)]
pub struct DerElem<'a> {
    /// Raw tag byte.
    pub tag: u8,
    /// Full TLV bytes (tag + length + value).
    pub raw: &'a [u8],
    /// Value payload bytes.
    pub value: &'a [u8],
}

/// Read one DER TLV element from `input`, returning `(elem, remaining)`.
pub fn read_tlv(input: &[u8]) -> Result<(DerElem<'_>, &[u8]), &'static str> {
    if input.len() < 2 {
        return Err(prpl_diag::stdlib::ASN1_TRUNCATED);
    }
    let tag = input[0];
    let len_byte = input[1];
    let (len, hdr_len) = if len_byte & 0x80 == 0 {
        (usize::from(len_byte), 2usize)
    } else {
        let n = usize::from(len_byte & 0x7f);
        if n == 0 || n > 4 || input.len() < 2 + n {
            return Err(prpl_diag::stdlib::ASN1_INVALID_LENGTH);
        }
        let mut l = 0usize;
        for &b in &input[2..2 + n] {
            l = (l << 8) | usize::from(b);
        }
        (l, 2 + n)
    };
    let end = hdr_len
        .checked_add(len)
        .ok_or(prpl_diag::stdlib::ASN1_LENGTH_OVERFLOW)?;
    if end > input.len() {
        return Err(prpl_diag::stdlib::ASN1_EXCEEDS_BUFFER);
    }
    Ok((
        DerElem {
            tag,
            raw: &input[..end],
            value: &input[hdr_len..end],
        },
        &input[end..],
    ))
}

/// Expect a specific DER tag and return `(elem, remaining)`.
pub fn expect_tag(input: &[u8], tag: u8) -> Result<(DerElem<'_>, &[u8]), &'static str> {
    let (elem, rest) = read_tlv(input)?;
    if elem.tag != tag {
        return Err(prpl_diag::stdlib::ASN1_UNEXPECTED_TAG);
    }
    Ok((elem, rest))
}

/// Encode a DER TLV with the given `tag` and `value`.
pub fn encode_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let len = value.len();
    let mut out = Vec::with_capacity(len + 6);
    out.push(tag);
    if len < 128 {
        #[allow(clippy::cast_possible_truncation)]
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        #[allow(clippy::cast_possible_truncation)]
        out.push(len as u8);
    } else if len <= 0xffff {
        out.push(0x82);
        #[allow(clippy::cast_possible_truncation)]
        out.push((len >> 8) as u8);
        #[allow(clippy::cast_possible_truncation)]
        out.push((len & 0xff) as u8);
    } else {
        out.push(0x83);
        #[allow(clippy::cast_possible_truncation)]
        out.push((len >> 16) as u8);
        #[allow(clippy::cast_possible_truncation)]
        out.push(((len >> 8) & 0xff) as u8);
        #[allow(clippy::cast_possible_truncation)]
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(value);
    out
}

/// Encode a DER `INTEGER` from positive big-endian bytes (prepending `0x00` if MSB is set).
pub fn encode_integer(bytes: &[u8]) -> Vec<u8> {
    let trimmed = bytes
        .iter()
        .position(|&b| b != 0)
        .map_or(&bytes[bytes.len().saturating_sub(1)..], |i| &bytes[i..]);
    let mut val = Vec::with_capacity(trimmed.len() + 1);
    if trimmed.is_empty() || trimmed[0] & 0x80 != 0 {
        val.push(0);
    }
    val.extend_from_slice(trimmed);
    encode_tlv(TAG_INTEGER, &val)
}

/// Encode a DER `BIT STRING` with 0 unused bits.
pub fn encode_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut val = Vec::with_capacity(bytes.len() + 1);
    val.push(0);
    val.extend_from_slice(bytes);
    encode_tlv(TAG_BIT_STRING, &val)
}

/// Encode a DER `SEQUENCE` from concatenated child elements.
pub fn encode_sequence(children: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for c in children {
        body.extend_from_slice(c);
    }
    encode_tlv(TAG_SEQUENCE, &body)
}

/// Encode DER bytes as PEM with 64-character base64 line wrapping.
pub fn pem_encode(label: &str, der: &[u8]) -> String {
    let b64 = base64_encode_bytes(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    let _ = writeln!(out, "-----END {label}-----");
    out
}

/// Decode a PEM block matching `expected_label` (or any label if `None`) into DER bytes.
pub fn pem_decode(
    pem: &str,
    expected_label: Option<&str>,
) -> Result<(String, Vec<u8>), &'static str> {
    let mut label = None;
    let mut b64 = String::new();
    let mut in_body = false;
    for raw_line in pem.lines() {
        let line = raw_line.trim();
        if !in_body {
            if let Some(rest) = line.strip_prefix("-----BEGIN ")
                && let Some(lbl) = rest.strip_suffix("-----")
            {
                if let Some(exp) = expected_label
                    && lbl != exp
                {
                    continue;
                }
                label = Some(lbl.to_owned());
                in_body = true;
            }
        } else if line.starts_with("-----END ") {
            break;
        } else {
            b64.push_str(line);
        }
    }
    let lbl = label.ok_or(prpl_diag::stdlib::PEM_MISSING_HEADER)?;
    let der = base64_decode_bytes(&b64).map_err(|_| prpl_diag::stdlib::PEM_INVALID_BASE64)?;
    Ok((lbl, der))
}
