//! Deterministic offline 64-dim SQ8 structural vector embeddings and alpha-normalized
//! Type-2 clone hashing (`HyperVec`, Alpha 8.7 Section 18.1).
//!
//! Zero external ML or network dependencies; guaranteed identical across runs and hosts.

use prpl_constants::graph::{HYPERVEC_DIM, SQ8_SCALE};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::HashMap;

/// Pending vector record produced during incremental file indexing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeVectorRecord {
    /// Hypergraph node key (e.g. `fn:crates/foo/src/lib.rs::bar`).
    pub node_key: String,
    /// Vector family identifier (e.g. `fn_struct_v1`).
    pub vec_kind: String,
    /// Quantized `HYPERVEC_DIM`-element SQ8 vector (`i8` stored as raw bytes).
    pub qvec: [i8; HYPERVEC_DIM],
    /// Alpha-normalized Type-2 token SHA-256 hex digest.
    pub body_t2_hash: String,
}

/// Quantize a 64-dim float vector to unit-normalized SQ8 (`i8` in `[-127, 127]`).
#[must_use]
pub fn quantize_sq8(raw: &[f32; HYPERVEC_DIM]) -> [i8; HYPERVEC_DIM] {
    let norm = raw.iter().map(|&x| x * x).sum::<f32>().sqrt();
    let mut out = [0i8; HYPERVEC_DIM];
    if norm <= f32::EPSILON {
        return out;
    }
    for (dst, &v) in out.iter_mut().zip(raw.iter()) {
        let unit = (v / norm).clamp(-1.0, 1.0);
        let scaled = (unit * SQ8_SCALE).round().clamp(-SQ8_SCALE, SQ8_SCALE);
        #[allow(clippy::cast_possible_truncation)]
        {
            *dst = scaled as i8;
        }
    }
    out
}

/// Dequantize an SQ8 vector back to approximate unit floats.
#[must_use]
pub fn dequantize_sq8(q: &[i8; HYPERVEC_DIM]) -> [f32; HYPERVEC_DIM] {
    let mut out = [0.0f32; HYPERVEC_DIM];
    for (dst, &v) in out.iter_mut().zip(q.iter()) {
        *dst = f32::from(v) / SQ8_SCALE;
    }
    out
}

/// Compute approximate cosine similarity between two unit-normalized SQ8 vectors.
#[must_use]
pub fn cosine_sq8(a: &[i8; HYPERVEC_DIM], b: &[i8; HYPERVEC_DIM]) -> f32 {
    let mut dot = 0i32;
    let mut na = 0i32;
    let mut nb = 0i32;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xi = i32::from(x);
        let yi = i32::from(y);
        dot += xi * yi;
        na += xi * xi;
        nb += yi * yi;
    }
    if na == 0 || nb == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    {
        (dot as f32) / ((na as f32).sqrt() * (nb as f32).sqrt())
    }
}

/// Convert `[i8; HYPERVEC_DIM]` to a 64-byte slice for `SQLite` `BLOB` storage.
#[must_use]
pub fn sq8_to_bytes(q: &[i8; HYPERVEC_DIM]) -> [u8; HYPERVEC_DIM] {
    let mut out = [0u8; HYPERVEC_DIM];
    for (dst, &v) in out.iter_mut().zip(q.iter()) {
        *dst = v.to_ne_bytes()[0];
    }
    out
}

/// Decode a `SQLite` `BLOB` back into `[i8; HYPERVEC_DIM]`.
#[must_use]
pub fn bytes_to_sq8(bytes: &[u8]) -> Option<[i8; HYPERVEC_DIM]> {
    if bytes.len() != HYPERVEC_DIM {
        return None;
    }
    let mut out = [0i8; HYPERVEC_DIM];
    for (dst, &b) in out.iter_mut().zip(bytes.iter()) {
        *dst = i8::from_ne_bytes([b]);
    }
    Some(out)
}

/// Deterministically embed a function body into `(sq8_vector, body_t2_hash)`.
///
/// Buckets 0..48 encode alpha-normalized token unigram/bigram hashes; buckets 48..64
/// encode control-flow, operator, and metric features (`cc`, `lines`, `nesting`).
#[must_use]
pub fn embed_function_struct(
    body: &str,
    cc: u64,
    lines: usize,
    max_nest: usize,
) -> ([i8; HYPERVEC_DIM], String) {
    let tokens = normalize_tokens(body);
    let mut hasher = Sha256::new();
    let mut raw = [0.0f32; HYPERVEC_DIM];
    let mut prev_bucket: Option<usize> = None;

    for tok in &tokens {
        hasher.update(tok.as_bytes());
        hasher.update(b"\x1f");
        let h = fnv1a_32(tok.as_bytes());
        let b1 = crate::fastrange::fast_range32(h, 32) as usize;
        raw[b1] += 1.0;
        if let Some(pb) = prev_bucket {
            let bigram_hash = crate::fastrange::mix64(((pb as u64) << 8) ^ (b1 as u64));
            let b2 = 32 + crate::fastrange::fast_range_usize(bigram_hash, 16);
            raw[b2] += 0.75;
        }
        prev_bucket = Some(b1);
        accumulate_structural_bucket(tok, &mut raw);
    }
    #[allow(clippy::cast_precision_loss)]
    {
        raw[60] = (cc as f32).ln_1p();
        raw[61] = (lines as f32).ln_1p();
        raw[62] = max_nest as f32;
        raw[63] = (tokens.len() as f32).ln_1p();
    }
    let digest = format!("{:x}", hasher.finalize());
    (quantize_sq8(&raw), digest)
}

/// Deterministically embed a mutation site (`mut_site_v1`) into an SQ8 vector record.
#[must_use]
pub fn embed_mut_site(
    node_key: String,
    op: &str,
    context: &str,
    line_no: usize,
) -> NodeVectorRecord {
    let payload = format!("{op} {context}");
    let (qvec, body_t2_hash) = embed_function_struct(&payload, 1, line_no.min(1000), 1);
    NodeVectorRecord {
        node_key,
        vec_kind: prpl_constants::graph::VEC_KIND_MUT_SITE.to_string(),
        qvec,
        body_t2_hash,
    }
}

fn accumulate_structural_bucket(tok: &str, raw: &mut [f32; HYPERVEC_DIM]) {
    let idx = if tok.starts_with('$') {
        58
    } else {
        match tok {
            "if" | "else" | "match" | "switch" => 48,
            "for" | "while" | "loop" | "forever" => 49,
            "return" | "yield" | "break" | "continue" => 50,
            "let" | "mut" | "const" | "static" => 51,
            "fn" | "def" | "function" | "struct" | "enum" => 52,
            "==" | "!=" | "<=" | ">=" | "<" | ">" => 53,
            "&&" | "||" | "!" => 54,
            "+" | "-" | "*" | "/" | "%" => 55,
            "NUM" => 56,
            "STR" => 57,
            _ => 59,
        }
    };
    raw[idx] += 1.0;
}

/// Alpha-normalize identifiers (preserving first-occurrence binding IDs `$0`, `$1`, ...)
/// and literals for Type-2 clone hashing.
fn normalize_tokens(src: &str) -> Vec<Cow<'static, str>> {
    let mut out = Vec::new();
    let mut bindings: HashMap<&str, usize> = HashMap::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let (tok, next_i) = next_norm_token(src, bytes, i, &mut bindings);
        if let Some(t) = tok {
            out.push(t);
        }
        i = next_i;
    }
    out
}

fn next_norm_token<'a>(
    src: &'a str,
    bytes: &[u8],
    i: usize,
    bindings: &mut HashMap<&'a str, usize>,
) -> (Option<Cow<'static, str>>, usize) {
    let b = bytes[i];
    if b.is_ascii_whitespace() {
        return (None, i + 1);
    }
    if matches!(b, b'"' | b'\'' | b'`') {
        return (Some(Cow::Borrowed("STR")), skip_quoted(bytes, i, b));
    }
    if b.is_ascii_digit() {
        return (Some(Cow::Borrowed("NUM")), skip_ident_tail(bytes, i));
    }
    if b.is_ascii_alphabetic() || b == b'_' {
        let end = skip_ident_tail(bytes, i);
        let word = &src[i..end];
        if let Some(kw) = keyword_token(word) {
            return (Some(Cow::Borrowed(kw)), end);
        }
        let next_id = bindings.len();
        let id = *bindings.entry(word).or_insert(next_id);
        return (Some(Cow::Owned(format!("${id}"))), end);
    }
    let (sym, step) = read_symbol(bytes, i);
    (sym.map(Cow::Borrowed), i + step)
}

fn skip_ident_tail(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    i
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

const KEYWORDS: &[(&str, &str)] = &[
    ("if", "if"),
    ("else", "else"),
    ("match", "match"),
    ("switch", "switch"),
    ("for", "for"),
    ("while", "while"),
    ("loop", "loop"),
    ("forever", "forever"),
    ("return", "return"),
    ("yield", "yield"),
    ("break", "break"),
    ("continue", "continue"),
    ("let", "let"),
    ("mut", "mut"),
    ("const", "const"),
    ("static", "static"),
    ("fn", "fn"),
    ("def", "def"),
    ("function", "function"),
    ("struct", "struct"),
    ("enum", "enum"),
    ("true", "BOOL"),
    ("false", "BOOL"),
    ("null", "NULL"),
    ("None", "NULL"),
    ("NULL", "NULL"),
];

fn keyword_token(word: &str) -> Option<&'static str> {
    KEYWORDS.iter().find(|&&(k, _)| k == word).map(|&(_, v)| v)
}

const TWO_CHAR_SYMS: &[([u8; 2], &str)] = &[
    (*b"==", "=="),
    (*b"!=", "!="),
    (*b"<=", "<="),
    (*b">=", ">="),
    (*b"&&", "&&"),
    (*b"||", "||"),
];

const ONE_CHAR_SYMS: &[(u8, &str)] = &[
    (b'<', "<"),
    (b'>', ">"),
    (b'!', "!"),
    (b'+', "+"),
    (b'-', "-"),
    (b'*', "*"),
    (b'/', "/"),
    (b'%', "%"),
];

fn read_symbol(bytes: &[u8], i: usize) -> (Option<&'static str>, usize) {
    if i + 1 < bytes.len() {
        let pair = [bytes[i], bytes[i + 1]];
        if let Some(&(_, sym)) = TWO_CHAR_SYMS.iter().find(|&&(p, _)| p == pair) {
            return (Some(sym), 2);
        }
    }
    let one = ONE_CHAR_SYMS
        .iter()
        .find(|&&(b, _)| b == bytes[i])
        .map(|&(_, s)| s);
    (one, 1)
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sq8_quantization_preserves_inner_product_within_proved_bound() {
        let mut a = [0.0f32; HYPERVEC_DIM];
        let mut b = [0.0f32; HYPERVEC_DIM];
        for i in 0..HYPERVEC_DIM {
            #[allow(clippy::cast_precision_loss)]
            {
                a[i] = ((i % 7) as f32) + 0.5;
                b[i] = ((i % 5) as f32) + 0.25;
            }
        }
        let qa = quantize_sq8(&a);
        let qb = quantize_sq8(&b);
        let na = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb = b.iter().map(|x| x * x).sum::<f32>().sqrt();
        let exact: f32 = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| (x / na) * (y / nb))
            .sum();
        let approx = cosine_sq8(&qa, &qb);
        assert!(
            (exact - approx).abs() < 0.02,
            "err={}",
            (exact - approx).abs()
        );
        assert_eq!(bytes_to_sq8(&sq8_to_bytes(&qa)), Some(qa));
        assert!(bytes_to_sq8(&[0u8; 4]).is_none());
        let dq = dequantize_sq8(&qa);
        assert!((dq[0] - (a[0] / na)).abs() <= 1.0 / 254.0 + 1e-4);
    }

    #[test]
    fn type2_clone_hash_matches_alpha_renamed_functions_and_separates_distinct_ones() {
        let f1 = "if x > 0 { let y = x + 1; return y; } else { return 0; }";
        let f2 = "if count > 99 { let total = count + 42; return total; } else { return 7; }";
        let f3 = "while ready { for i in 0..n { break; } }";
        let (v1, h1) = embed_function_struct(f1, 2, 4, 1);
        let (v2, h2) = embed_function_struct(f2, 2, 4, 1);
        let (v3, h3) = embed_function_struct(f3, 3, 4, 2);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert!(cosine_sq8(&v1, &v2) > 0.99);
        assert!(cosine_sq8(&v1, &v3) < 0.90);

        // Alpha-preserving binding IDs distinguish `a + a` from `a + b`.
        let (_, haa) = embed_function_struct("fn alias_a(a, b) { return a + a; }", 1, 1, 0);
        let (_, hab) = embed_function_struct("fn alias_b(a, b) { return a + b; }", 1, 1, 0);
        let (_, hxx) = embed_function_struct("fn renamed(x, y) { return x + x; }", 1, 1, 0);
        assert_ne!(haa, hab);
        assert_eq!(haa, hxx);
    }

    #[test]
    fn fnv1a_skip_quoted_and_whitespace_token_boundaries() {
        // Distinct byte orderings must hash differently (kills removing wrapping_mul).
        assert_ne!(fnv1a_32(b"ab"), fnv1a_32(b"ba"));

        // Trailing backslash at EOF inside quote must terminate cleanly at bytes.len().
        let trailing_bs = b"\"abc\\";
        assert_eq!(skip_quoted(trailing_bs, 0, b'"'), trailing_bs.len());
        let escaped_quote = b"\"a\\\"b\"x";
        assert_eq!(skip_quoted(escaped_quote, 0, b'"'), 6);

        // Whitespace yields (None, i + 1).
        let mut bindings = HashMap::new();
        assert_eq!(next_norm_token(" a", b" a", 0, &mut bindings), (None, 1));
    }
}
