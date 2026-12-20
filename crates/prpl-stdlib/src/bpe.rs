//! Pure-Rust Byte-Level BPE tokenizer (`std/bpe`) compatible with Hugging Face `tokenizer.json`.
//! Supports up to 16 concurrent model handles and GPT-2 / Llama-3 contraction pre-tokenization.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

struct BpeModel {
    vocab: HashMap<String, i64>,
    id_to_tok: HashMap<i64, String>,
    merges: HashMap<(String, String), usize>,
    cache: HashMap<Vec<u8>, Vec<i64>>,
    gpt2_contractions: bool,
}

impl BpeModel {
    fn new() -> Self {
        Self {
            vocab: HashMap::new(),
            id_to_tok: HashMap::new(),
            merges: HashMap::new(),
            cache: HashMap::new(),
            gpt2_contractions: false,
        }
    }
}

struct BpeRegistry {
    models: Vec<BpeModel>,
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
    let c1 = bs.get(pos + 1)?.to_ascii_lowercase();
    if matches!(c1, b's' | b't' | b'm' | b'd') {
        return Some(pos + 2);
    }
    let c2 = bs.get(pos + 2)?.to_ascii_lowercase();
    if matches!((c1, c2), (b'r' | b'v', b'e') | (b'l', b'l')) {
        return Some(pos + 3);
    }
    None
}

fn advance_piece(bs: &[u8], pos: usize, gpt2: bool) -> usize {
    if gpt2 && let Some(end) = match_gpt2_contraction(bs, pos) {
        return end;
    }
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
    let mut syms: Vec<String> = piece.iter().map(|&b| b2u[usize::from(b)].clone()).collect();
    while syms.len() >= 2 {
        let mut best_i = None;
        let mut best_r = usize::MAX;
        for i in 0..(syms.len() - 1) {
            if let Some(&r) = model.merges.get(&(syms[i].clone(), syms[i + 1].clone()))
                && r < best_r
            {
                best_r = r;
                best_i = Some(i);
            }
        }
        let Some(idx) = best_i else {
            break;
        };
        let merged = format!("{}{}", syms[idx], syms[idx + 1]);
        syms[idx] = merged;
        syms.remove(idx + 1);
    }
    let ids: Vec<i64> = syms
        .iter()
        .map(|s| *model.vocab.get(s).unwrap_or(&0))
        .collect();
    model.cache.insert(piece.to_vec(), ids.clone());
    ids
}

fn parse_merges(arr: &[serde_json::Value]) -> HashMap<(String, String), usize> {
    let mut out = HashMap::with_capacity(arr.len());
    for (rank, m) in arr.iter().enumerate() {
        if let Some(pair) = m.as_array()
            && pair.len() == 2
            && let (Some(a), Some(b)) = (pair[0].as_str(), pair[1].as_str())
        {
            out.insert((a.to_owned(), b.to_owned()), rank);
        } else if let Some(s) = m.as_str()
            && let Some((a, b)) = s.split_once(' ')
        {
            out.insert((a.to_owned(), b.to_owned()), rank);
        }
    }
    out
}

fn parse_model_from_file(path: &str) -> Option<BpeModel> {
    let raw = std::fs::read_to_string(path).ok()?;
    let doc = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    let root = doc.get("model").unwrap_or(&doc);
    let v_obj = root.get("vocab").and_then(serde_json::Value::as_object)?;
    let m_arr = root.get("merges").and_then(serde_json::Value::as_array)?;
    let mut model = BpeModel::new();
    if let Some(pt) = doc.get("pre_tokenizer")
        && pt.get("type").and_then(serde_json::Value::as_str) == Some("ByteLevel")
        && pt.get("use_regex").and_then(serde_json::Value::as_bool) == Some(true)
    {
        model.gpt2_contractions = true;
    }
    for (tok, id_val) in v_obj {
        if let Some(id) = id_val.as_i64() {
            model.vocab.insert(tok.clone(), id);
            model.id_to_tok.insert(id, tok.clone());
        }
    }
    model.merges = parse_merges(m_arr);
    Some(model)
}

/// Load a Hugging Face `tokenizer.json` into default handle `0` and return vocab size.
pub fn load_file(path: &str) -> i64 {
    let Some(model) = parse_model_from_file(path) else {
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
    let Some(model) = parse_model_from_file(path) else {
        return -1;
    };
    let Ok(mut reg) = global_bpe().lock() else {
        return -1;
    };
    if reg.models.len() >= 16 {
        return -1;
    }
    let handle = i64::try_from(reg.models.len()).unwrap_or(-1);
    reg.models.push(model);
    handle
}

/// Return loaded default vocabulary size.
pub fn vocab_size() -> i64 {
    global_bpe().lock().map_or(0, |reg| {
        i64::try_from(reg.models[0].vocab.len()).unwrap_or(0)
    })
}

/// Encode arbitrary UTF-8 text using a specific multi-model handle.
pub fn encode_with(handle: i64, input: &str) -> Vec<i64> {
    let Ok(mut reg) = global_bpe().lock() else {
        return Vec::new();
    };
    let Ok(idx) = usize::try_from(handle) else {
        return Vec::new();
    };
    if idx >= reg.models.len() {
        return Vec::new();
    }
    let reg_ref = &mut *reg;
    let model = &mut reg_ref.models[idx];
    let b2u = &reg_ref.b2u;
    let bs = input.as_bytes();
    let mut out = Vec::with_capacity(bs.len() / 2);
    let mut pos = 0;
    while pos < bs.len() {
        let end = advance_piece(bs, pos, model.gpt2_contractions);
        out.extend(bpe_piece(model, b2u, &bs[pos..end]));
        pos = end;
    }
    out
}

/// Encode arbitrary UTF-8 text using default handle `0`.
pub fn encode(input: &str) -> Vec<i64> {
    encode_with(0, input)
}

/// Encode `sep`-delimited text segments into one flat token-ID list with `-1` separators.
pub fn encode_flat(joined: &str, sep: &str) -> Vec<i64> {
    if sep.is_empty() {
        return encode(joined);
    }
    let Ok(mut reg) = global_bpe().lock() else {
        return Vec::new();
    };
    let reg_ref = &mut *reg;
    let model = &mut reg_ref.models[0];
    let b2u = &reg_ref.b2u;
    let mut out = Vec::with_capacity(joined.len() / 2);
    for (idx, line) in joined.split(sep).enumerate() {
        if idx > 0 {
            out.push(-1);
        }
        let bs = line.as_bytes();
        let mut pos = 0;
        while pos < bs.len() {
            let end = advance_piece(bs, pos, model.gpt2_contractions);
            out.extend(bpe_piece(model, b2u, &bs[pos..end]));
            pos = end;
        }
    }
    out
}

/// Decode BPE token IDs back into exact original UTF-8 text using a specific handle.
pub fn decode_with(handle: i64, ids: &[i64]) -> String {
    let Ok(reg) = global_bpe().lock() else {
        return String::new();
    };
    let Ok(idx) = usize::try_from(handle) else {
        return String::new();
    };
    let Some(model) = reg.models.get(idx) else {
        return String::new();
    };
    let mut out_bytes = Vec::with_capacity(ids.len() * 4);
    for id in ids {
        if let Some(tok) = model.id_to_tok.get(id) {
            for ch in tok.chars() {
                if let Some(&b) = reg.u2b.get(&ch) {
                    out_bytes.push(b);
                }
            }
        }
    }
    String::from_utf8_lossy(&out_bytes).into_owned()
}

/// Decode BPE token IDs using default handle `0`.
pub fn decode(ids: &[i64]) -> String {
    decode_with(0, ids)
}
