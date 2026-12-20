//! Pure-Rust Byte-Level BPE tokenizer (`std/bpe`) compatible with Hugging Face `tokenizer.json`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

struct BpeState {
    vocab: HashMap<String, i64>,
    id_to_tok: HashMap<i64, String>,
    merges: HashMap<(String, String), usize>,
    cache: HashMap<Vec<u8>, Vec<i64>>,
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

fn global_bpe() -> &'static Mutex<BpeState> {
    static STATE: OnceLock<Mutex<BpeState>> = OnceLock::new();
    STATE.get_or_init(|| {
        let (b2u, u2b) = build_byte_tables();
        Mutex::new(BpeState {
            vocab: HashMap::new(),
            id_to_tok: HashMap::new(),
            merges: HashMap::new(),
            cache: HashMap::new(),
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

fn bpe_piece(st: &mut BpeState, piece: &[u8]) -> Vec<i64> {
    if let Some(hit) = st.cache.get(piece) {
        return hit.clone();
    }
    let mut syms: Vec<String> = piece
        .iter()
        .map(|&b| st.b2u[usize::from(b)].clone())
        .collect();
    while syms.len() >= 2 {
        let mut best_i = None;
        let mut best_r = usize::MAX;
        for i in 0..(syms.len() - 1) {
            if let Some(&r) = st.merges.get(&(syms[i].clone(), syms[i + 1].clone()))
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
        .map(|s| *st.vocab.get(s).unwrap_or(&0))
        .collect();
    st.cache.insert(piece.to_vec(), ids.clone());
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

/// Load a Hugging Face `tokenizer.json` or flat `{ vocab, merges }` file.
pub fn load_file(path: &str) -> i64 {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return -1;
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return -1;
    };
    let root = doc.get("model").unwrap_or(&doc);
    let Some(v_obj) = root.get("vocab").and_then(serde_json::Value::as_object) else {
        return -1;
    };
    let Some(m_arr) = root.get("merges").and_then(serde_json::Value::as_array) else {
        return -1;
    };
    let Ok(mut st) = global_bpe().lock() else {
        return -1;
    };
    st.vocab.clear();
    st.id_to_tok.clear();
    st.cache.clear();
    for (tok, id_val) in v_obj {
        if let Some(id) = id_val.as_i64() {
            st.vocab.insert(tok.clone(), id);
            st.id_to_tok.insert(id, tok.clone());
        }
    }
    st.merges = parse_merges(m_arr);
    i64::try_from(st.vocab.len()).unwrap_or(0)
}

/// Return loaded vocabulary size.
pub fn vocab_size() -> i64 {
    global_bpe()
        .lock()
        .map_or(0, |st| i64::try_from(st.vocab.len()).unwrap_or(0))
}

/// Encode arbitrary UTF-8 text into Byte-Level BPE token IDs.
pub fn encode(input: &str) -> Vec<i64> {
    let Ok(mut st) = global_bpe().lock() else {
        return Vec::new();
    };
    let bs = input.as_bytes();
    let mut out = Vec::with_capacity(bs.len() / 2);
    let mut pos = 0;
    while pos < bs.len() {
        let end = advance_piece(bs, pos);
        out.extend(bpe_piece(&mut st, &bs[pos..end]));
        pos = end;
    }
    out
}

/// Encode `sep`-delimited text segments into one flat token-ID list with `-1` separators.
pub fn encode_flat(joined: &str, sep: &str) -> Vec<i64> {
    if sep.is_empty() {
        return encode(joined);
    }
    let Ok(mut st) = global_bpe().lock() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(joined.len() / 2);
    for (idx, line) in joined.split(sep).enumerate() {
        if idx > 0 {
            out.push(-1);
        }
        let bs = line.as_bytes();
        let mut pos = 0;
        while pos < bs.len() {
            let end = advance_piece(bs, pos);
            out.extend(bpe_piece(&mut st, &bs[pos..end]));
            pos = end;
        }
    }
    out
}

/// Decode BPE token IDs back into exact original UTF-8 text.
pub fn decode(ids: &[i64]) -> String {
    let Ok(st) = global_bpe().lock() else {
        return String::new();
    };
    let mut out_bytes = Vec::with_capacity(ids.len() * 4);
    for id in ids {
        if let Some(tok) = st.id_to_tok.get(id) {
            for ch in tok.chars() {
                if let Some(&b) = st.u2b.get(&ch) {
                    out_bytes.push(b);
                }
            }
        }
    }
    String::from_utf8_lossy(&out_bytes).into_owned()
}
