//! Structural offset API and the live lexer span scanners.
#![allow(clippy::cast_possible_truncation, clippy::struct_excessive_bools)]
//!
//! The public structural scanner preserves the alpha.8.5 offset API.
//! The lexer uses the smaller span scanners below for its own token stream.

/// Structural delimiter byte positions outside strings and comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralScan {
    /// Byte offsets of structural tokens (`{`, `}`, `(`, `)`, `[`, `]`, `,`, `:`, `;`, `@`).
    pub positions: Vec<u32>,
    /// Number of 64-byte SIMD chunks processed.
    pub chunks_scanned: usize,
}

#[derive(Default)]
struct ScanState {
    in_backtick: bool,
    in_quote: bool,
    in_line_comment: bool,
    block_comment_depth: u32,
    escaped: bool,
    consumed: usize,
}

/// Scan `bytes` for structural token offsets in 64-byte chunks.
#[must_use]
pub fn scan_structural(bytes: &[u8]) -> StructuralScan {
    let mut positions = Vec::with_capacity(bytes.len() / 8);
    let mut state = ScanState::default();
    let mut offset = 0usize;
    let mut chunks_scanned = 0usize;

    while offset + 64 <= bytes.len() {
        let chunk: &[u8; 64] = bytes[offset..offset + 64]
            .try_into()
            .expect("exact 64-byte chunk");
        let mask = interesting_mask_64(chunk);
        process_chunk_mask(bytes, offset, mask, &mut state, &mut positions);
        offset += 64;
        chunks_scanned += 1;
    }

    if offset < bytes.len() {
        let mut tail = [0u8; 64];
        let rem = bytes.len() - offset;
        tail[..rem].copy_from_slice(&bytes[offset..]);
        let valid_mask = if rem == 64 {
            u64::MAX
        } else {
            (1u64 << rem) - 1
        };
        let mask = interesting_mask_64(&tail) & valid_mask;
        process_chunk_mask(bytes, offset, mask, &mut state, &mut positions);
    }

    StructuralScan {
        positions,
        chunks_scanned,
    }
}

/// Reference scalar structural scanner for byte-for-byte parity verification.
#[must_use]
pub fn scan_structural_scalar(bytes: &[u8]) -> Vec<u32> {
    let mut positions = Vec::with_capacity(bytes.len() / 8);
    let mut state = ScanState::default();
    let mut i = 0usize;
    while i < bytes.len() {
        i = step_byte(bytes, i, &mut state, &mut positions);
    }
    positions
}

fn process_chunk_mask(
    bytes: &[u8],
    base: usize,
    mut mask: u64,
    state: &mut ScanState,
    positions: &mut Vec<u32>,
) {
    let mut skip_until = state.consumed.max(base);
    while mask != 0 {
        let bit = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        let idx = base + bit;
        if idx < skip_until {
            continue;
        }
        if state.escaped && idx > skip_until {
            state.escaped = false;
        }
        let next = step_byte(bytes, idx, state, positions);
        skip_until = next;
    }
    state.consumed = skip_until;
    if state.escaped && skip_until < base + 64 {
        state.escaped = false;
    }
}

fn step_byte(bytes: &[u8], idx: usize, state: &mut ScanState, positions: &mut Vec<u32>) -> usize {
    let b = bytes[idx];
    if state.in_line_comment {
        if b == b'\n' {
            state.in_line_comment = false;
        }
        return idx + 1;
    }
    if state.block_comment_depth > 0 {
        return step_block_comment(bytes, idx, state);
    }
    if state.in_backtick || state.in_quote {
        return step_string_byte(b, idx, state);
    }
    if b == b'/' && idx + 1 < bytes.len() {
        if bytes[idx + 1] == b'/' {
            state.in_line_comment = true;
            return idx + 2;
        }
        if bytes[idx + 1] == b'*' {
            state.block_comment_depth = 1;
            return idx + 2;
        }
    }
    if b == b'`' {
        state.in_backtick = true;
        return idx + 1;
    }
    if b == b'"' {
        state.in_quote = true;
        return idx + 1;
    }
    if is_structural(b) {
        positions.push(idx as u32);
    }
    idx + 1
}

fn step_block_comment(bytes: &[u8], idx: usize, state: &mut ScanState) -> usize {
    let b = bytes[idx];
    if b == b'/' && idx + 1 < bytes.len() && bytes[idx + 1] == b'*' {
        state.block_comment_depth += 1;
        return idx + 2;
    }
    if b == b'*' && idx + 1 < bytes.len() && bytes[idx + 1] == b'/' {
        state.block_comment_depth -= 1;
        return idx + 2;
    }
    idx + 1
}

fn step_string_byte(b: u8, idx: usize, state: &mut ScanState) -> usize {
    if state.escaped {
        state.escaped = false;
        return idx + 1;
    }
    if b == b'\\' {
        state.escaped = true;
        return idx + 1;
    }
    if state.in_backtick && b == b'`' {
        state.in_backtick = false;
    } else if state.in_quote && b == b'"' {
        state.in_quote = false;
    }
    idx + 1
}

#[inline]
const fn is_structural(b: u8) -> bool {
    matches!(
        b,
        b'{' | b'}' | b'(' | b')' | b'[' | b']' | b',' | b':' | b';' | b'@'
    )
}

#[cfg(test)]
#[inline]
const fn is_interesting(b: u8) -> bool {
    is_structural(b) || matches!(b, b'`' | b'"' | b'\\' | b'/' | b'*' | b'\n')
}

#[inline]
fn interesting_mask_64(chunk: &[u8; 64]) -> u64 {
    // 64-byte SWAR/SIMD-auto-vectorized structural bitmask across 8 x 8-byte words.
    let mut out = 0u64;
    for lane in 0..8usize {
        let word = u64::from_le_bytes([
            chunk[lane * 8],
            chunk[lane * 8 + 1],
            chunk[lane * 8 + 2],
            chunk[lane * 8 + 3],
            chunk[lane * 8 + 4],
            chunk[lane * 8 + 5],
            chunk[lane * 8 + 6],
            chunk[lane * 8 + 7],
        ]);
        let lane_mask = u64::from(swar_interesting_mask_8(word));
        out |= lane_mask << (lane * 8);
    }
    out
}

#[inline]
const fn swar_eq_byte(word: u64, target: u8) -> u64 {
    let x = word ^ (0x0101_0101_0101_0101u64 * target as u64);
    (x.wrapping_sub(0x0101_0101_0101_0101u64)) & !x & 0x8080_8080_8080_8080u64
}

const HIGH_BITS: u64 = 0x8080_8080_8080_8080u64;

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

/// SWAR/SIMD scan for contiguous spaces and tabs starting at `start`.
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

/// SWAR/SIMD scan to the next `\n` or `\r`, reporting whether any non-ASCII byte was crossed.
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

/// SWAR/SIMD scan across plain ASCII bytes inside a backtick string literal.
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

#[inline]
const fn swar_interesting_mask_8(word: u64) -> u8 {
    let m = swar_eq_byte(word, b'{')
        | swar_eq_byte(word, b'}')
        | swar_eq_byte(word, b'(')
        | swar_eq_byte(word, b')')
        | swar_eq_byte(word, b'[')
        | swar_eq_byte(word, b']')
        | swar_eq_byte(word, b',')
        | swar_eq_byte(word, b':')
        | swar_eq_byte(word, b';')
        | swar_eq_byte(word, b'@')
        | swar_eq_byte(word, b'`')
        | swar_eq_byte(word, b'"')
        | swar_eq_byte(word, b'\\')
        | swar_eq_byte(word, b'/')
        | swar_eq_byte(word, b'*')
        | swar_eq_byte(word, b'\n');
    // Pack the 8 high bits (0x80 in each byte) into the low 8 bits using a magic multiply.
    (((m >> 7).wrapping_mul(0x0102_0408_1020_4080u64)) >> 56) as u8
}

#[cfg(test)]
fn interesting_mask_scalar(chunk: &[u8; 64]) -> u64 {
    let mut mask = 0u64;
    for (i, &b) in chunk.iter().enumerate() {
        if is_interesting(b) {
            mask |= 1u64 << i;
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simd_matches_scalar_on_complex_prpl_source() {
        let src = concat!(
            "// comment with { } [ ] @pure\n",
            "/* nested /* block { } */ comment */\n",
            "@pure @hot\n",
            "fn add(a: int, b: int): int {\n",
            "    let msg = `escaped \\` { [ ] } \"quote\"`\n",
            "    let arr = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]\n",
            "    return a + b + arr[0]\n",
            "}\n",
        )
        .repeat(4);
        let simd = scan_structural(src.as_bytes());
        let scalar = scan_structural_scalar(src.as_bytes());
        assert_eq!(simd.positions, scalar);
        assert!(simd.chunks_scanned > 0);
    }

    #[test]
    fn comment_markers_and_escapes_across_chunks() {
        for padding in 60..=130 {
            for sample in ["/*/ { */ (", "/* /* { */ } */ (", "`x\\`{` (", "//{\n("] {
                let input = format!("{}{sample}", " ".repeat(padding));
                let offsets = scan_structural(input.as_bytes()).positions;
                assert_eq!(offsets, vec![u32::try_from(input.len() - 1).unwrap()]);
                assert_eq!(offsets, scan_structural_scalar(input.as_bytes()));
            }
        }
    }

    #[test]
    fn mask_matches_scalar_on_boundary_chunk() {
        let mut chunk = [b'x'; 64];
        chunk[0] = b'{';
        chunk[31] = b'@';
        chunk[32] = b'`';
        chunk[63] = b'}';
        assert_eq!(interesting_mask_64(&chunk), interesting_mask_scalar(&chunk));
    }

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
