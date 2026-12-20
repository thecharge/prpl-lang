//! Pure-Rust RFC 4648 Base64, `Base64URL`, Hex, and HTTP Basic Auth encoding (`std/encoding`).

const STD_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const HEX_ALPHA: &[u8; 16] = b"0123456789abcdef";

fn b64_encode_impl(input: &[u8], alpha: &[u8; 64], pad: bool) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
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
        let triple = (b0 << 16) + (b1 << 8) + b2;
        out.push(alpha[((triple >> 18) & 0x3f) as usize] as char);
        out.push(alpha[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(alpha[((triple >> 6) & 0x3f) as usize] as char);
        } else if pad {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(alpha[(triple & 0x3f) as usize] as char);
        } else if pad {
            out.push('=');
        }
    }
    out
}

fn b64_val(b: u8, url_safe: bool) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' if !url_safe => Some(62),
        b'/' if !url_safe => Some(63),
        b'-' if url_safe => Some(62),
        b'_' if url_safe => Some(63),
        _ => None,
    }
}

/// Typed decode error for `std/encoding` functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingError {
    /// Input length is invalid for Base64 or Hex decoding.
    InvalidLength,
    /// Input contains a character outside the encoding alphabet.
    InvalidChar,
    /// Decoded bytes are not valid UTF-8.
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

fn b64_decode_bytes_impl(input: &str, url_safe: bool) -> Result<Vec<u8>, EncodingError> {
    let trimmed = input.trim_end_matches('=');
    if trimmed.len() % 4 == 1 {
        return Err(EncodingError::InvalidLength);
    }
    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let v0 = b64_val(chunk[0], url_safe).ok_or(EncodingError::InvalidChar)?;
        let v1 = b64_val(chunk[1], url_safe).ok_or(EncodingError::InvalidChar)?;
        out.push((v0 << 2) + (v1 >> 4));
        if chunk.len() > 2 {
            let v2 = b64_val(chunk[2], url_safe).ok_or(EncodingError::InvalidChar)?;
            out.push((v1 << 4) + (v2 >> 2));
            if chunk.len() > 3 {
                let v3 = b64_val(chunk[3], url_safe).ok_or(EncodingError::InvalidChar)?;
                out.push((v2 << 6) + v3);
            }
        }
    }
    Ok(out)
}

fn b64_decode_impl(input: &str, url_safe: bool) -> Result<String, EncodingError> {
    let out = b64_decode_bytes_impl(input, url_safe)?;
    String::from_utf8(out).map_err(|_| EncodingError::InvalidUtf8)
}

/// Encode raw bytes as RFC 4648 standard Base64.
pub fn base64_encode_bytes(data: &[u8]) -> String {
    b64_encode_impl(data, STD_ALPHA, true)
}

/// Decode RFC 4648 standard Base64 into raw bytes.
pub fn base64_decode_bytes(input: &str) -> Result<Vec<u8>, EncodingError> {
    b64_decode_bytes_impl(input, false)
}

/// Encode UTF-8 text as RFC 4648 standard Base64.
pub fn base64_encode(input: &str) -> String {
    b64_encode_impl(input.as_bytes(), STD_ALPHA, true)
}

/// Decode RFC 4648 standard Base64 into UTF-8 text.
pub fn base64_decode(input: &str) -> Result<String, EncodingError> {
    b64_decode_impl(input, false)
}

/// Encode UTF-8 text as RFC 4648 Section 5 URL-safe unpadded Base64.
pub fn base64url_encode(input: &str) -> String {
    b64_encode_impl(input.as_bytes(), URL_ALPHA, false)
}

/// Decode RFC 4648 Section 5 URL-safe Base64 into UTF-8 text.
pub fn base64url_decode(input: &str) -> Result<String, EncodingError> {
    b64_decode_impl(input, true)
}

/// Encode UTF-8 text as lowercase hexadecimal.
pub fn hex_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        out.push(HEX_ALPHA[(b >> 4) as usize] as char);
        out.push(HEX_ALPHA[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode hexadecimal string into UTF-8 text.
pub fn hex_decode(input: &str) -> Result<String, EncodingError> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(EncodingError::InvalidLength);
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]).ok_or(EncodingError::InvalidChar)?;
        let lo = hex_nibble(pair[1]).ok_or(EncodingError::InvalidChar)?;
        out.push((hi << 4) + lo);
    }
    String::from_utf8(out).map_err(|_| EncodingError::InvalidUtf8)
}

/// Build an RFC 7617 HTTP Basic Authorization header value (`"Basic <base64(user:pass)>"`).
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", base64_encode(&format!("{user}:{password}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_std_roundtrip() {
        assert_eq!(base64_encode(""), "");
        assert_eq!(base64_encode("f"), "Zg==");
        assert_eq!(base64_encode("fo"), "Zm8=");
        assert_eq!(base64_encode("foo"), "Zm9v");
        assert_eq!(base64_encode("PRPL!?>"), "UFJQTCE/Pg==");
        assert_eq!(base64_encode("a?b/c"), "YT9iL2M=");
        assert_eq!(base64_decode("Zg==").expect("1b"), "f");
        assert_eq!(base64_decode("Zm8=").expect("2b"), "fo");
        assert_eq!(base64_decode("Zm9v").expect("3b"), "foo");
        assert_eq!(base64_decode("YT9iL2M=").expect("std"), "a?b/c");
        assert_eq!(base64_decode("").expect("empty"), "");
    }

    #[test]
    fn base64_url_and_errors() {
        assert_eq!(
            base64_decode("  Zm9v\n").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64_decode("+/8=").unwrap_err(),
            EncodingError::InvalidUtf8
        );
        assert_eq!(
            base64_decode("A").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert_eq!(
            base64_decode("@@@=").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(
            base64_decode("Zm=v").unwrap_err(),
            EncodingError::InvalidChar
        );
        assert_eq!(base64url_encode("a?b/c"), "YT9iL2M");
        assert_eq!(base64url_encode("\u{00fb}\u{00ff}"), "w7vDvw");
        assert_eq!(base64url_decode("YT9iL2M").expect("url"), "a?b/c");
        assert_eq!(
            base64url_decode("-_8").unwrap_err(),
            EncodingError::InvalidUtf8
        );
        assert_eq!(
            base64url_decode("+/8=").unwrap_err(),
            EncodingError::InvalidChar
        );
    }

    #[test]
    fn encoding_error_messages_and_alphabet_guards() {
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
        assert_eq!(
            base64_decode("__==").unwrap_err(),
            EncodingError::InvalidChar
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
    fn base64_bytes_variants() {
        assert_eq!(base64_encode_bytes(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(
            base64_decode_bytes("+//+").expect("bytes"),
            vec![0xfb, 0xff, 0xfe]
        );
        assert_eq!(base64_decode_bytes("Zg==").expect("1b"), vec![b'f']);
        assert_eq!(base64_decode_bytes("Zm8=").expect("2b"), vec![b'f', b'o']);
        assert_eq!(
            base64_decode_bytes("Zm9v").expect("3b"),
            vec![b'f', b'o', b'o']
        );
        assert_eq!(base64_decode_bytes("Zg").expect("unpad2"), vec![b'f']);
        assert_eq!(
            base64_decode_bytes("Zm8").expect("unpad3"),
            vec![b'f', b'o']
        );
        assert_eq!(base64_decode_bytes("Zm9=").expect("pad1"), vec![b'f', b'o']);
        assert_eq!(
            base64_decode_bytes("A===").unwrap_err(),
            EncodingError::InvalidLength
        );
        assert!(base64_decode_bytes("====").expect("pad").is_empty());
    }

    #[test]
    fn hex_and_basic_auth_roundtrip_and_errors() {
        assert_eq!(hex_encode("PRPL"), "5052504c");
        assert_eq!(hex_decode("5052504c").expect("lower"), "PRPL");
        assert_eq!(hex_decode("5052504C").expect("upper"), "PRPL");
        assert_eq!(
            hex_decode("09afAF").unwrap_err(),
            EncodingError::InvalidUtf8
        );
        assert_eq!(hex_decode("abc").unwrap_err(), EncodingError::InvalidLength);
        assert_eq!(hex_decode("zz").unwrap_err(), EncodingError::InvalidChar);
        assert_eq!(hex_decode("0z").unwrap_err(), EncodingError::InvalidChar);
        assert_eq!(
            basic_auth("opencode", "secret"),
            "Basic b3BlbmNvZGU6c2VjcmV0"
        );
    }
}
