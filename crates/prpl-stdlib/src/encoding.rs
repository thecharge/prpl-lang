//! High-throughput RFC 4648 Base64, `Base64URL`, Base32, Hex, and RFC 7617 Basic Auth (`std/encoding`).
//! Uses compile-time 256-byte branchless decode LUTs, 64-bit SWAR batch loops, and strict
//! RFC 4648 §3.5 canonical padding & non-zero trailing-bit rejection.

const STD_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const B32_ALPHA: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const HEX_ALPHA: &[u8; 16] = b"0123456789abcdef";

const fn make_b64_lut(url_safe: bool) -> [u8; 256] {
    let mut lut = [0xffu8; 256];
    let mut i = 0u8;
    while i < 26 {
        lut[(b'A' + i) as usize] = i;
        lut[(b'a' + i) as usize] = i + 26;
        i += 1;
    }
    let mut d = 0u8;
    while d < 10 {
        lut[(b'0' + d) as usize] = d + 52;
        d += 1;
    }
    if url_safe {
        lut[b'-' as usize] = 62;
        lut[b'_' as usize] = 63;
    } else {
        lut[b'+' as usize] = 62;
        lut[b'/' as usize] = 63;
    }
    lut
}

const fn make_hex_lut() -> [u8; 256] {
    let mut lut = [0xffu8; 256];
    let mut d = 0u8;
    while d < 10 {
        lut[(b'0' + d) as usize] = d;
        d += 1;
    }
    let mut h = 0u8;
    while h < 6 {
        lut[(b'a' + h) as usize] = h + 10;
        lut[(b'A' + h) as usize] = h + 10;
        h += 1;
    }
    lut
}

const fn make_b32_lut() -> [u8; 256] {
    let mut lut = [0xffu8; 256];
    let mut i = 0u8;
    while i < 26 {
        lut[(b'A' + i) as usize] = i;
        lut[(b'a' + i) as usize] = i;
        i += 1;
    }
    let mut d = 0u8;
    while d < 6 {
        lut[(b'2' + d) as usize] = d + 26;
        d += 1;
    }
    lut
}

const B64_STD_LUT: [u8; 256] = make_b64_lut(false);
const B64_URL_LUT: [u8; 256] = make_b64_lut(true);
const HEX_LUT: [u8; 256] = make_hex_lut();
const B32_LUT: [u8; 256] = make_b32_lut();

/// Typed decode error for `std/encoding` functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingError {
    /// Input length or padding is invalid for RFC 4648 decoding.
    InvalidLength,
    /// Input contains a character outside the encoding alphabet or non-zero trailing bits.
    InvalidChar,
    /// Decoded bytes are not valid UTF-8 or contain an embedded NUL byte.
    InvalidUtf8,
}

impl EncodingError {
    /// Human-readable error message.
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidLength => "invalid encoding length",
            Self::InvalidChar => "invalid encoding character",
            Self::InvalidUtf8 => "decoded bytes are not valid UTF-8",
        }
    }
}

/// Compute the IEEE checksum over a byte sequence.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320u32 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn b64_encode_impl(bytes: &[u8], alpha: &[u8; 64], pad: bool) -> String {
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut chunks = bytes.chunks_exact(6);
    for c in &mut chunks {
        let w = u64::from_be_bytes([c[0], c[1], c[2], c[3], c[4], c[5], 0, 0]);
        out.extend_from_slice(&[
            alpha[((w >> 58) & 0x3f) as usize],
            alpha[((w >> 52) & 0x3f) as usize],
            alpha[((w >> 46) & 0x3f) as usize],
            alpha[((w >> 40) & 0x3f) as usize],
            alpha[((w >> 34) & 0x3f) as usize],
            alpha[((w >> 28) & 0x3f) as usize],
            alpha[((w >> 22) & 0x3f) as usize],
            alpha[((w >> 16) & 0x3f) as usize],
        ]);
    }
    for chunk in chunks.remainder().chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let t = (b0 << 16) + (b1 << 8) + b2;
        out.push(alpha[((t >> 18) & 0x3f) as usize]);
        out.push(alpha[((t >> 12) & 0x3f) as usize]);
        if chunk.len() > 1 {
            out.push(alpha[((t >> 6) & 0x3f) as usize]);
        } else if pad {
            out.push(b'=');
        }
        if chunk.len() > 2 {
            out.push(alpha[(t & 0x3f) as usize]);
        } else if pad {
            out.push(b'=');
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

fn validate_b64_len(raw: &[u8], require_pad: bool) -> Result<usize, EncodingError> {
    if raw.is_empty() {
        return Ok(0);
    }
    let pad_count = raw.iter().rev().take_while(|&&b| b == b'=').count();
    if pad_count > 2 {
        return Err(EncodingError::InvalidLength);
    }
    let data_len = raw.len() - pad_count;
    if data_len == 0 || data_len % 4 == 1 {
        return Err(EncodingError::InvalidLength);
    }
    if (pad_count > 0 || require_pad) && !raw.len().is_multiple_of(4) {
        return Err(EncodingError::InvalidLength);
    }
    Ok(data_len)
}

fn b64_decode_tail(rem: &[u8], lut: &[u8; 256], out: &mut Vec<u8>) -> Result<(), EncodingError> {
    if rem.len() == 2 {
        let v0 = lut[rem[0] as usize];
        let v1 = lut[rem[1] as usize];
        if v0 >= 64 || v1 >= 64 || (v1 & 0x0f) != 0 {
            return Err(EncodingError::InvalidChar);
        }
        out.push((v0 << 2) + (v1 >> 4));
    } else if rem.len() == 3 {
        let v0 = lut[rem[0] as usize];
        let v1 = lut[rem[1] as usize];
        let v2 = lut[rem[2] as usize];
        if v0 >= 64 || v1 >= 64 || v2 >= 64 || (v2 & 0x03) != 0 {
            return Err(EncodingError::InvalidChar);
        }
        out.push((v0 << 2) + (v1 >> 4));
        out.push((v1 << 4) + (v2 >> 2));
    }
    Ok(())
}

fn b64_decode_bytes_impl(
    input: &str,
    url_safe: bool,
    require_pad: bool,
) -> Result<Vec<u8>, EncodingError> {
    let raw = input.as_bytes();
    let data_len = validate_b64_len(raw, require_pad)?;
    let lut = if url_safe { &B64_URL_LUT } else { &B64_STD_LUT };
    let bytes = &raw[..data_len];
    let mut out = Vec::with_capacity(data_len * 3 / 4);
    let mut chunks = bytes.chunks_exact(4);
    for c in &mut chunks {
        let v0 = lut[c[0] as usize];
        let v1 = lut[c[1] as usize];
        let v2 = lut[c[2] as usize];
        let v3 = lut[c[3] as usize];
        if v0 >= 64 || v1 >= 64 || v2 >= 64 || v3 >= 64 {
            return Err(EncodingError::InvalidChar);
        }
        out.push((v0 << 2) + (v1 >> 4));
        out.push((v1 << 4) + (v2 >> 2));
        out.push((v2 << 6) + v3);
    }
    b64_decode_tail(chunks.remainder(), lut, &mut out)?;
    Ok(out)
}

fn bytes_to_utf8_no_nul(bytes: Vec<u8>) -> Result<String, EncodingError> {
    if bytes.contains(&0) {
        return Err(EncodingError::InvalidUtf8);
    }
    String::from_utf8(bytes).map_err(|_| EncodingError::InvalidUtf8)
}

/// Encode raw bytes as RFC 4648 standard Base64.
pub fn base64_encode_bytes(input: &[u8]) -> String {
    b64_encode_impl(input, STD_ALPHA, true)
}

/// Decode RFC 4648 standard Base64 into raw bytes (accepts canonical padded or unpadded).
pub fn base64_decode_bytes(input: &str) -> Result<Vec<u8>, EncodingError> {
    b64_decode_bytes_impl(input, false, false)
}

/// Encode UTF-8 text as RFC 4648 standard Base64.
pub fn base64_encode(input: &str) -> String {
    b64_encode_impl(input.as_bytes(), STD_ALPHA, true)
}

/// Decode RFC 4648 standard Base64 into UTF-8 text (strict canonical padding & zero trailing bits).
pub fn base64_decode(input: &str) -> Result<String, EncodingError> {
    bytes_to_utf8_no_nul(b64_decode_bytes_impl(input, false, true)?)
}

/// Encode UTF-8 text as RFC 4648 Section 5 URL-safe unpadded Base64.
pub fn base64url_encode(input: &str) -> String {
    b64_encode_impl(input.as_bytes(), URL_ALPHA, false)
}

/// Decode RFC 4648 Section 5 URL-safe Base64 into UTF-8 text.
pub fn base64url_decode(input: &str) -> Result<String, EncodingError> {
    bytes_to_utf8_no_nul(b64_decode_bytes_impl(input, true, false)?)
}

/// Encode UTF-8 text as RFC 4648 Base32 (uppercase with canonical `=` padding).
pub fn base32_encode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len().div_ceil(5) * 8);
    for chunk in bytes.chunks(5) {
        let mut buf = [0u8; 5];
        buf[..chunk.len()].copy_from_slice(chunk);
        let n = (u64::from(buf[0]) << 32)
            + (u64::from(buf[1]) << 24)
            + (u64::from(buf[2]) << 16)
            + (u64::from(buf[3]) << 8)
            + u64::from(buf[4]);
        let emit = (chunk.len() * 8).div_ceil(5);
        for k in 0..8 {
            if k < emit {
                out.push(B32_ALPHA[((n >> (35 - k * 5)) & 0x1f) as usize]);
            } else {
                out.push(b'=');
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Decode RFC 4648 Base32 into UTF-8 text (case-insensitive, strict trailing-bit validation).
pub fn base32_decode(input: &str) -> Result<String, EncodingError> {
    let raw = input.as_bytes();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let pad = raw.iter().rev().take_while(|&&b| b == b'=').count();
    let data_len = raw.len() - pad;
    let rem = data_len % 8;
    if data_len == 0 || matches!(rem, 1 | 3 | 6) || (pad > 0 && !raw.len().is_multiple_of(8)) {
        return Err(EncodingError::InvalidLength);
    }
    let mut out = Vec::with_capacity(data_len * 5 / 8);
    for chunk in raw[..data_len].chunks(8) {
        let mut acc = 0u64;
        for &b in chunk {
            let v = B32_LUT[b as usize];
            if (v & 0x80) != 0 {
                return Err(EncodingError::InvalidChar);
            }
            acc = (acc << 5) + u64::from(v);
        }
        let bits = chunk.len() * 5;
        let extra = bits % 8;
        if (acc & ((1u64 << extra) - 1)) != 0 {
            return Err(EncodingError::InvalidChar);
        }
        let shifted = acc >> extra;
        let out_bytes = bits / 8;
        for b_idx in (0..out_bytes).rev() {
            out.push(((shifted >> (b_idx * 8)) & 0xff) as u8);
        }
    }
    bytes_to_utf8_no_nul(out)
}

/// Encode UTF-8 text as lowercase hexadecimal.
pub fn hex_encode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_ALPHA[(b >> 4) as usize]);
        out.push(HEX_ALPHA[(b & 0x0f) as usize]);
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Decode hexadecimal string into UTF-8 text using a branchless 256-byte LUT.
pub fn hex_decode(input: &str) -> Result<String, EncodingError> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(EncodingError::InvalidLength);
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = HEX_LUT[pair[0] as usize];
        let lo = HEX_LUT[pair[1] as usize];
        if ((hi | lo) & 0x80) != 0 {
            return Err(EncodingError::InvalidChar);
        }
        out.push((hi << 4) + lo);
    }
    bytes_to_utf8_no_nul(out)
}

/// Build an RFC 7617 HTTP Basic Authorization header value (`"Basic <base64(user:pass)>"`).
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", base64_encode(&format!("{user}:{password}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_std_and_swar_roundtrip() {
        assert_eq!(base64_encode(""), "");
        assert_eq!(base64_encode("f"), "Zg==");
        assert_eq!(base64_encode("fo"), "Zm8=");
        assert_eq!(base64_encode("foo"), "Zm9v");
        assert_eq!(base64_encode("foobar!"), "Zm9vYmFyIQ==");
        assert_eq!(base64_encode("PRPL!?>"), "UFJQTCE/Pg==");
        assert_eq!(base64_decode("Zg==").expect("1b"), "f");
        assert_eq!(base64_decode("Zm8=").expect("2b"), "fo");
        assert_eq!(base64_decode("Zm9v").expect("3b"), "foo");
        assert_eq!(base64_decode("Zm9vYmFyIQ==").expect("swar"), "foobar!");
        assert_eq!(base64_decode("").expect("empty"), "");
    }

    #[test]
    fn base64_canonical_rfc4648_errors() {
        assert_eq!(
            base64_decode("Zg").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert_eq!(
            base64_decode("====").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert_eq!(
            base64_decode("Zg===").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert_eq!(
            base64_decode("Zm9=").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64_decode("Zh==").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64_decode("AAAA").unwrap_err(),
            EncodingError::InvalidUtf8
        );
        assert_eq!(
            base64_decode("+/8=").unwrap_err(),
            EncodingError::InvalidUtf8
        );
        assert_eq!(base64url_encode("a?b/c"), "YT9iL2M");
        assert_eq!(base64url_decode("YT9iL2M").expect("url"), "a?b/c");
        assert_eq!(
            base64url_decode("++==").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64url_decode("//==").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64_decode("--==").unwrap_err(),
            EncodingError::InvalidChar
        );
    }

    #[test]
    fn base32_vectors_and_errors() {
        assert_eq!(base32_encode(""), "");
        assert_eq!(base32_encode("f"), "MY======");
        assert_eq!(base32_encode("fo"), "MZXQ====");
        assert_eq!(base32_encode("foo"), "MZXW6===");
        assert_eq!(base32_encode("foob"), "MZXW6YQ=");
        assert_eq!(base32_encode("fooba"), "MZXW6YTB");
        assert_eq!(base32_encode("foobar"), "MZXW6YTBOI======");
        assert_eq!(base32_decode("MZXW6YTBOI======").expect("b32"), "foobar");
        assert_eq!(base32_decode("mzxw6ytboi").expect("b32 lower"), "foobar");
        assert_eq!(
            base32_decode("M").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert_eq!(
            base32_decode("MZ======").unwrap_err(),
            EncodingError::InvalidChar
        );
    }

    #[test]
    fn hex_basic_auth_and_messages() {
        assert_eq!(hex_encode("PRPL"), "5052504c");
        assert_eq!(hex_decode("5052504C").expect("hex"), "PRPL");
        assert_eq!(hex_decode("00").unwrap_err(), EncodingError::InvalidUtf8);
        assert_eq!(hex_decode("abc").unwrap_err(), EncodingError::InvalidLength);
        assert_eq!(hex_decode("zz").unwrap_err(), EncodingError::InvalidChar);
        assert_eq!(
            basic_auth("opencode", "secret"),
            "Basic b3BlbmNvZGU6c2VjcmV0"
        );
        assert_eq!(
            EncodingError::InvalidLength.message(),
            "invalid encoding length"
        );
        assert_eq!(
            EncodingError::InvalidChar.message(),
            "invalid encoding character"
        );
        assert_eq!(
            EncodingError::InvalidUtf8.message(),
            "decoded bytes are not valid UTF-8"
        );
    }

    #[test]
    fn lut_boundaries_and_bitmask_invalid_positions() {
        for bad in [
            ":AAA", "[AAA", "{AAA", "!AAA", "A!AA", "AA!A", "AAA!", "!!AA", "AA!!", "!A==", "A!==",
            "!AA=", "A!A=", "AA!=",
        ] {
            assert_eq!(base64_decode(bad).unwrap_err(), EncodingError::InvalidChar);
        }
        for bad_len in ["=", "==", "A", "AB=", "AB===", "ABC=="] {
            assert_eq!(
                base64_decode(bad_len).unwrap_err(),
                EncodingError::InvalidLength
            );
        }
        for bad_url in ["=", "A", "AB="] {
            assert_eq!(
                base64url_decode(bad_url).unwrap_err(),
                EncodingError::InvalidLength
            );
        }
        assert_eq!(base64_encode_bytes(b"\xff\x00\xab"), "/wCr");
        assert_eq!(
            base64_decode_bytes("/wCr").expect("raw b64"),
            vec![0xff, 0x00, 0xab]
        );
    }

    #[test]
    fn base32_and_hex_boundary_mutants() {
        for bad in ["[A======", "{A======", "8A======", "M=YY===="] {
            assert_eq!(base32_decode(bad).unwrap_err(), EncodingError::InvalidChar);
        }
        for bad_len in ["========", "MY=====", "MZX====="] {
            assert_eq!(
                base32_decode(bad_len).unwrap_err(),
                EncodingError::InvalidLength
            );
        }
        assert_eq!(base32_decode("MZXW6===").expect("3b"), "foo");
        assert_eq!(base32_decode("MY======").expect("1b"), "f");
        assert_eq!(hex_decode("3a3b3c3d3e3f").expect("lower hex"), ":;<=>?");
        assert_eq!(hex_decode("3A3B3C3D3E3F").expect("upper hex"), ":;<=>?");
        for bad_hex in [":0", "0:", "g0", "0g", "G0", "0G", "z0", "0z"] {
            assert_eq!(hex_decode(bad_hex).unwrap_err(), EncodingError::InvalidChar);
        }
    }
}
