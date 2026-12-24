//! Pure-Rust Byte-Level BPE tokenizer (`std/bpe`) compatible with Hugging Face `tokenizer.json`.
//! Supports up to 16 concurrent model handles and GPT-2 / Llama-3 contraction pre-tokenization.

mod model;
mod pipeline;
mod queue;
#[cfg(test)]
mod tests;
mod unicode;
pub use model::last_error;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

struct BpeModel {
    vocab: HashMap<String, i64>,
    id_to_tok: HashMap<i64, String>,
    merges: HashMap<(i64, i64), (usize, i64)>,
    cached_bytes: usize,
    cache: HashMap<Vec<u8>, Vec<i64>>,
    gpt2_contractions: bool,
    whole: bool,
    nfc: bool,
    special: Option<i64>,
}

impl BpeModel {
    fn new() -> Self {
        Self {
            vocab: HashMap::new(),
            id_to_tok: HashMap::new(),
            merges: HashMap::new(),
            cached_bytes: 0,
            cache: HashMap::new(),
            gpt2_contractions: false,
            whole: false,
            nfc: false,
            special: None,
        }
    }
}

struct BpeRegistry {
    models: Vec<BpeModel>,
    generations: [i64; 16],
    b2u: [String; 256],
    u2b: HashMap<char, u8>,
}

fn build_byte_tables() -> ([String; 256], HashMap<char, u8>) {
    let mut direct = [false; 256];
    for b in (33..=126).chain(161..=172).chain(174..=255) {
        direct[b] = true;
    }
    let mut b2u: [String; 256] = std::array::from_fn(|_| String::new());
    let mut u2b = HashMap::with_capacity(256);
    let mut extra = 0u32;
    for b in 0..256usize {
        let cp = if direct[b] {
            u32::try_from(b).unwrap_or(0)
        } else {
            let v = 256 + extra;
            extra += 1;
            v
        };
        if let Some(ch) = char::from_u32(cp) {
            b2u[b] = ch.to_string();
            u2b.insert(ch, u8::try_from(b).unwrap_or(0));
        }
    }
    (b2u, u2b)
}

fn global_bpe() -> &'static Mutex<BpeRegistry> {
    static STATE: OnceLock<Mutex<BpeRegistry>> = OnceLock::new();
    STATE.get_or_init(|| {
        let (b2u, u2b) = build_byte_tables();
        Mutex::new(BpeRegistry {
            models: vec![BpeModel::new()],
            generations: [0; 16],
            b2u,
            u2b,
        })
    })
}

const fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0x0B)
}

const fn byte_class(b: u8) -> u8 {
    if b.is_ascii_alphabetic() || b == b'_' {
        1
    } else if b.is_ascii_digit() {
        2
    } else if is_ws(b) {
        4
    } else {
        3
    }
}

const fn matches_class(cls: u8, b: u8) -> bool {
    match cls {
        1 => b.is_ascii_alphanumeric() || b == b'_',
        2 => b.is_ascii_digit(),
        3 => !(is_ws(b) || b.is_ascii_alphanumeric() || b == b'_'),
        _ => is_ws(b),
    }
}

fn match_gpt2_contraction(bs: &[u8], pos: usize) -> Option<usize> {
    if bs.get(pos) != Some(&b'\'') {
        return None;
    }
    let c1 = *bs.get(pos + 1)?;
    if matches!(c1, b's' | b't' | b'm' | b'd') {
        return Some(pos + 2);
    }
    let c2 = *bs.get(pos + 2)?;
    if matches!((c1, c2), (b'r' | b'v', b'e') | (b'l', b'l')) {
        return Some(pos + 3);
    }
    None
}

fn advance_piece(bs: &[u8], pos: usize) -> usize {
    let n = bs.len();
    let body = if bs[pos] == b' ' && pos + 1 < n && !is_ws(bs[pos + 1]) {
        pos + 1
    } else {
        pos
    };
    let cls = byte_class(bs[body]);
    let mut end = body + 1;
    while end < n && matches_class(cls, bs[end]) {
        end += 1;
    }
    end
}

fn bpe_piece(model: &mut BpeModel, b2u: &[String; 256], piece: &[u8]) -> Vec<i64> {
    if let Some(hit) = model.cache.get(piece) {
        return hit.clone();
    }
    let base = piece
        .iter()
        .map(|&b| model.vocab.get(&b2u[usize::from(b)]).copied().unwrap_or(0))
        .collect();
    let ids = queue::merge(model, base);
    if piece.len() <= 256 {
        let cost = piece.len() + std::mem::size_of_val(ids.as_slice());
        if model.cached_bytes + cost > 1024 * 1024 || model.cache.len() >= 16384 {
            model.cache.clear();
            model.cached_bytes = 0;
        }
        model.cache.insert(piece.to_vec(), ids.clone());
        model.cached_bytes += cost;
    }
    ids
}

/// Load a Hugging Face `tokenizer.json` into default handle `0` and return vocab size.
pub fn load_file(path: &str) -> i64 {
    let Some(model) = model::load(path) else {
        return -1;
    };
    let n = i64::try_from(model.vocab.len()).unwrap_or(0);
    let Ok(mut reg) = global_bpe().lock() else {
        return -1;
    };
    reg.models[0] = model;
    n
}

/// Load a Hugging Face `tokenizer.json` into a new multi-model slot and return its handle ID.
pub fn load_handle(path: &str) -> i64 {
    let Some(model) = model::load(path) else {
        return -1;
    };
    let Ok(mut reg) = global_bpe().lock() else {
        return -1;
    };
    let slot = (1..16).find(|&index| {
        reg.generations[index] <= i64::MAX - 32
            && reg.models.get(index).is_none_or(|m| m.vocab.is_empty())
    });
    let Some(slot) = slot else {
        model::set_error(prpl_diag::native::BPE_HANDLES);
        return -1;
    };
    if slot == reg.models.len() {
        reg.models.push(model);
    } else {
        reg.models[slot] = model;
    }
    reg.generations[slot] + i64::try_from(slot).unwrap_or_default()
}

fn live_slot(reg: &BpeRegistry, handle: i64) -> Option<usize> {
    let slot = usize::try_from(handle % 16).ok()?;
    let model = reg.models.get(slot)?;
    (!model.vocab.is_empty() && handle - handle % 16 == reg.generations[slot]).then_some(slot)
}

/// Close a loaded handle. Handle zero belongs to the default model.
pub fn close(handle: i64) -> bool {
    let Ok(mut reg) = global_bpe().lock() else {
        return false;
    };
    let Some(slot) = live_slot(&reg, handle).filter(|slot| *slot != 0) else {
        return false;
    };
    reg.models[slot] = BpeModel::new();
    reg.generations[slot] += 16;
    true
}

/// Return loaded default vocabulary size.
pub fn vocab_size() -> i64 {
    global_bpe().lock().map_or(0, |reg| {
        i64::try_from(reg.models[0].vocab.len()).unwrap_or(0)
    })
}

fn segment(model: &mut BpeModel, table: &[String; 256], piece: &str, out: &mut Vec<i64>) {
    let bs = piece.as_bytes();
    let mut pos = 0;
    while pos < bs.len() {
        let end = if model.whole {
            bs.len()
        } else if model.gpt2_contractions {
            match_gpt2_contraction(bs, pos)
                .unwrap_or_else(|| pos + unicode::boundary(&piece[pos..]))
        } else {
            advance_piece(bs, pos)
        };
        out.extend(bpe_piece(model, table, &bs[pos..end]));
        pos = end;
    }
}

fn encode_row(model: &mut BpeModel, table: &[String; 256], input: &str, literal: bool) -> Vec<i64> {
    let mut out = Vec::with_capacity(input.len() / 2);
    if let Some(id) = model.special.filter(|_| !literal) {
        for (i, piece) in input.split(pipeline::END).enumerate() {
            if i > 0 {
                out.push(id);
            }
            segment(model, table, piece, &mut out);
        }
    } else {
        segment(model, table, input, &mut out);
    }
    out
}

fn run(handle: i64, input: &str, literal: bool, offsets: Option<bool>) -> Vec<i64> {
    let Ok(mut reg) = global_bpe().lock() else {
        return Vec::new();
    };
    let Some(idx) = live_slot(&reg, handle) else {
        return Vec::new();
    };
    let BpeRegistry { models, b2u, .. } = &mut *reg;
    let model = &mut models[idx];
    let mapped = model.nfc.then(|| unicode::nfc(input));
    let normalized = mapped.as_ref().map_or(input, |x| x.0.as_str());
    let ids = encode_row(model, b2u, normalized, literal);
    let Some(original) = offsets else {
        return ids;
    };
    let mut pairs = Vec::with_capacity(ids.len() * 2);
    let mut start = 0;
    for id in ids {
        let end = start + model.id_to_tok[&id].chars().count();
        let range = if original && let Some((_, ranges)) = &mapped {
            ranges[start..end]
                .iter()
                .fold(ranges[start].clone(), |r, p| {
                    r.start.min(p.start)..r.end.max(p.end)
                })
        } else {
            unicode::align(normalized, start, end)
        };
        pairs.push(i64::try_from(range.start).unwrap_or_default());
        pairs.push(i64::try_from(range.end).unwrap_or_default());
        start = end;
    }
    pairs
}

/// Encode both sequences under one model snapshot and return the split index.
pub fn encode_pair(handle: i64, first: &str, second: &str) -> Option<(Vec<i64>, usize)> {
    let mut reg = global_bpe().lock().ok()?;
    let idx = live_slot(&reg, handle)?;
    let BpeRegistry { models, b2u, .. } = &mut *reg;
    let model = &mut models[idx];
    let mut encode_one = |text: &str| {
        let normalized = model.nfc.then(|| unicode::nfc(text).0);
        encode_row(model, b2u, normalized.as_deref().unwrap_or(text), false)
    };
    let mut ids = encode_one(first);
    let boundary = ids.len();
    ids.extend(encode_one(second));
    Some((ids, boundary))
}

/// Encode using a specific model handle.
pub fn encode_with(handle: i64, input: &str) -> Vec<i64> {
    run(handle, input, false, None)
}

/// Encode special marker text as ordinary input.
pub fn encode_literal(handle: i64, input: &str) -> Vec<i64> {
    run(handle, input, true, None)
}

/// Return half-open byte ranges, flattened as successive start and end pairs.
pub fn offsets(handle: i64, input: &str, original: bool) -> Vec<i64> {
    run(handle, input, false, Some(original))
}

/// Encode arbitrary UTF-8 text using default handle `0`.
pub fn encode(input: &str) -> Vec<i64> {
    encode_with(0, input)
}

/// Encode delimited text into one flat token-ID list with -1 separators.
pub fn encode_flat(joined: &str, sep: &str) -> Vec<i64> {
    if sep.is_empty() {
        return encode(joined);
    }
    let Ok(mut reg) = global_bpe().lock() else {
        return Vec::new();
    };
    let BpeRegistry { models, b2u, .. } = &mut *reg;
    let model = &mut models[0];
    if model.vocab.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, line) in joined.split(sep).enumerate() {
        if i > 0 {
            out.push(-1);
        }
        let normalized = model.nfc.then(|| unicode::nfc(line).0);
        out.extend(encode_row(
            model,
            b2u,
            normalized.as_deref().unwrap_or(line),
            false,
        ));
    }
    out
}

/// Decode BPE token IDs back into exact original UTF-8 text using a specific handle.
pub fn decode_with(handle: i64, ids: &[i64]) -> String {
    model::set_error(prpl_diag::native::BPE_HANDLES);
    let Ok(reg) = global_bpe().lock() else {
        return String::new();
    };
    let Some(idx) = live_slot(&reg, handle) else {
        return String::new();
    };
    let Some(model) = reg.models.get(idx) else {
        return String::new();
    };
    model::set_error(prpl_diag::native::BPE_IDS);
    let mut out_bytes = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(tok) = model.id_to_tok.get(id) else {
            return String::new();
        };
        for ch in tok.chars() {
            let Some(&byte) = reg.u2b.get(&ch) else {
                return String::new();
            };
            out_bytes.push(byte);
        }
    }
    model::set_error(prpl_diag::native::BPE_TEXT);
    let Ok(text) = String::from_utf8(out_bytes) else {
        return String::new();
    };
    if text.contains('\0') {
        return String::new();
    }
    model::set_error("");
    text
}

/// Decode BPE token IDs using default handle `0`.
pub fn decode(ids: &[i64]) -> String {
    decode_with(0, ids)
}

#[cfg(test)]
mod unit_tests {
    use super::{BpeModel, advance_piece, encode_row, match_gpt2_contraction, matches_class};

    #[test]
    fn gpt2_contractions_match_and_reject_boundaries() {
        for (input, pos, want) in [
            (&b"it's"[..], 2, Some(4)),
            (b"can't", 3, Some(5)),
            (b"I'm", 1, Some(3)),
            (b"I'd", 1, Some(3)),
            (b"we're", 2, Some(5)),
            (b"I've", 1, Some(4)),
            (b"I'll", 1, Some(4)),
            (b"as", 0, None),
            (b"a'xy", 1, None),
            (b"'r", 0, None),
            (b"'", 0, None),
        ] {
            assert_eq!(match_gpt2_contraction(input, pos), want);
        }
    }

    #[test]
    fn piece_boundaries_and_byte_classes() {
        assert!(matches_class(1, b'a') && matches_class(1, b'_') && !matches_class(1, b'!'));
        assert!(matches_class(2, b'7') && !matches_class(2, b'a'));
        assert!(matches_class(3, b'!') && !matches_class(3, b'a'));
        assert!(matches_class(0, b' ') && !matches_class(0, b'a'));
        for (input, want) in [
            (&b" hi!"[..], 3),
            (b" ", 1),
            (b"  a", 2),
            (b" \ta", 2),
            (b"!hi", 1),
            (b"hi!", 2),
        ] {
            assert_eq!(advance_piece(input, 0), want);
        }
    }

    #[test]
    fn encode_row_handles_special_separator_and_literal_mode() {
        let (b2u, _) = super::build_byte_tables();
        let mut model = BpeModel::new();
        for (i, ch) in ['a', 'b'].iter().enumerate() {
            let tok = b2u[usize::from(*ch as u8)].clone();
            model.vocab.insert(tok, i64::try_from(i + 1).unwrap());
        }
        model.special = Some(99);
        let joined = format!("a{}b", super::pipeline::END);
        assert_eq!(encode_row(&mut model, &b2u, &joined, false), vec![1, 99, 2]);
        let literal_ids = encode_row(&mut model, &b2u, &joined, true);
        assert!(!literal_ids.is_empty() && !literal_ids.contains(&99));
        assert_eq!(encode_row(&mut model, &b2u, "ab", true), vec![1, 2]);
        assert_eq!(encode_row(&mut model, &b2u, "ab", false), vec![1, 2]);
    }
}
