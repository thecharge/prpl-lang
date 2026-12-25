//! Safe 8-byte SWAR span scanners used by the PRPL lexer.
//!
//! Processes 8-byte little-endian words using portable bit-parallel masks
//! (`#![forbid(unsafe_code)]`) for whitespace, comments, backtick runs, and identifiers.

const HIGH_BITS: u64 = 0x8080_8080_8080_8080u64;

#[inline]
const fn swar_eq_byte(word: u64, target: u8) -> u64 {
    let x = word ^ (0x0101_0101_0101_0101u64 * target as u64);
    (x.wrapping_sub(0x0101_0101_0101_0101u64)) & !x & HIGH_BITS
}

#[inline]
fn load_u64_le(bytes: &[u8], i: usize) -> u64 {
    u64::from_le_bytes([
        bytes[i],
        bytes[i + 1],
        bytes[i + 2],
        bytes[i + 3],
        bytes[i + 4],
        bytes[i + 5],
        bytes[i + 6],
        bytes[i + 7],
    ])
}

/// Scan contiguous spaces and tabs starting at `start`.
#[inline]
pub(crate) fn scan_ws_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i + 8 <= bytes.len() {
        let mut non_ws = 0u8;
        for lane in 0..8usize {
            let b = bytes[i + lane];
            if b != b' ' && b != b'\t' {
                non_ws |= 1u8 << lane;
            }
        }
        if non_ws != 0 {
            return i + non_ws.trailing_zeros() as usize;
        }
        i += 8;
    }
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

/// SWAR scan to the next `\n` or `\r`, reporting whether any non-ASCII byte was crossed.
#[inline]
pub(crate) fn scan_comment_end(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start;
    let mut non_ascii = false;
    while i + 8 <= bytes.len() {
        let word = load_u64_le(bytes, i);
        let eol = swar_eq_byte(word, b'\n') | swar_eq_byte(word, b'\r');
        if eol != 0 {
            let off = eol.trailing_zeros() as usize >> 3;
            let prefix_mask = if off == 0 { 0 } else { (1u64 << (off * 8)) - 1 };
            non_ascii |= (word & prefix_mask & HIGH_BITS) != 0;
            return (i + off, non_ascii);
        }
        non_ascii |= (word & HIGH_BITS) != 0;
        i += 8;
    }
    while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
        non_ascii |= bytes[i] >= 0x80;
        i += 1;
    }
    (i, non_ascii)
}

/// SWAR scan across plain ASCII bytes inside a backtick string literal.
/// Stops at `` ` ``, `\`, `{`, `}`, `\n`, or any non-ASCII UTF-8 byte.
#[inline]
pub(crate) fn scan_backtick_run_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i + 8 <= bytes.len() {
        let word = load_u64_le(bytes, i);
        let stop = (word & HIGH_BITS)
            | swar_eq_byte(word, b'`')
            | swar_eq_byte(word, b'\\')
            | swar_eq_byte(word, b'{')
            | swar_eq_byte(word, b'}')
            | swar_eq_byte(word, b'\n');
        if stop != 0 {
            return i + (stop.trailing_zeros() as usize >> 3);
        }
        i += 8;
    }
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 || matches!(b, b'`' | b'\\' | b'{' | b'}' | b'\n') {
            break;
        }
        i += 1;
    }
    i
}

const IDENT_CONT: [bool; 256] = {
    let mut t = [false; 256];
    let mut b = b'a';
    while b <= b'z' {
        t[b as usize] = true;
        b += 1;
    }
    let mut b = b'A';
    while b <= b'Z' {
        t[b as usize] = true;
        b += 1;
    }
    let mut b = b'0';
    while b <= b'9' {
        t[b as usize] = true;
        b += 1;
    }
    t[b'_' as usize] = true;
    t
};

/// Branch-reduced scan for identifier continuation bytes (`[A-Za-z0-9_]*`).
#[inline]
pub(crate) fn scan_ident_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i + 4 <= bytes.len()
        && IDENT_CONT[usize::from(bytes[i])]
        && IDENT_CONT[usize::from(bytes[i + 1])]
        && IDENT_CONT[usize::from(bytes[i + 2])]
        && IDENT_CONT[usize::from(bytes[i + 3])]
    {
        i += 4;
    }
    while i < bytes.len() && IDENT_CONT[usize::from(bytes[i])] {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_lexer_scanners_handle_ascii_utf8_and_boundaries() {
        assert_eq!(scan_ws_end(b"        \t\tx", 0), 10);
        assert_eq!(scan_ws_end(b"  x", 0), 2);
        assert_eq!(scan_ws_end(b" != 12345678", 0), 1);
        assert_eq!(
            scan_comment_end(b"// hello world 123456\nnext", 0),
            (21, false)
        );
        assert_eq!(
            scan_comment_end("// café résumé\r\n".as_bytes(), 0),
            (17, true)
        );
        assert_eq!(
            scan_backtick_run_end(b"plain ascii run 0123456789{x}`", 0),
            26
        );
        assert_eq!(scan_backtick_run_end("abc_é_xyz`".as_bytes(), 0), 4);
        assert_eq!(scan_ident_end(b"alpha_beta_0123 + 1", 0), 15);
    }
}
