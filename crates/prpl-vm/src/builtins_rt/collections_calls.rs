//! Stateless `std/buf`, `std/once`, `std/pool`, and `std/bytes` runtime calls for `prpl-vm`.

use crate::eval::{as_i64, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;

fn extract_list(val: Option<&Value>) -> Vec<Value> {
    match val {
        Some(Value::List(items)) => items.clone(),
        _ => Vec::new(),
    }
}

fn extract_bytes(val: Option<&Value>) -> Vec<u8> {
    extract_list(val)
        .into_iter()
        .map(|v| u8::try_from(as_i64(Some(&v)).rem_euclid(256)).unwrap_or(0))
        .collect()
}

pub(super) fn eval_std_buf_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "new" | "text_new" => Some(Value::List(Vec::new())),
        "push" => {
            let mut out = extract_list(args.first());
            out.push(args.get(1).cloned().unwrap_or(Value::Null));
            Some(Value::List(out))
        }
        "extend" => {
            let mut out = extract_list(args.first());
            out.extend(extract_list(args.get(1)));
            Some(Value::List(out))
        }
        "len" => Some(Value::Int(
            i64::try_from(extract_list(args.first()).len()).unwrap_or(0),
        )),
        "is_empty" => Some(Value::Bool(extract_list(args.first()).is_empty())),
        "freeze" => Some(Value::List(extract_list(args.first()))),
        "text_push" => {
            let mut out = extract_list(args.first());
            let part = show_value(args.get(1).unwrap_or(&Value::Void));
            out.push(Value::Text(part));
            Some(Value::List(out))
        }
        "text_finish" => {
            let parts = extract_list(args.first());
            let mut joined = String::new();
            for item in &parts {
                joined.push_str(&show_value(item));
            }
            Some(Value::Text(joined))
        }
        _ => None,
    }
}

pub(super) fn eval_std_once_call(func: &str, args: &[Value]) -> Option<Value> {
    if func == "new" {
        let mut rec = IndexMap::new();
        rec.insert("init".to_owned(), Value::Bool(false));
        rec.insert("value".to_owned(), Value::Null);
        return Some(Value::Record(rec));
    }
    let rec = match args.first() {
        Some(Value::Record(r)) => r.clone(),
        _ => IndexMap::new(),
    };
    let is_set = matches!(rec.get("init"), Some(Value::Bool(true)));
    match func {
        "is_set" => Some(Value::Bool(is_set)),
        "get" => Some(if is_set {
            rec.get("value").cloned().unwrap_or(Value::Null)
        } else {
            Value::Null
        }),
        "get_or" => Some(if is_set {
            rec.get("value").cloned().unwrap_or(Value::Null)
        } else {
            args.get(1).cloned().unwrap_or(Value::Null)
        }),
        "set" => {
            if is_set {
                return Some(Value::Record(rec));
            }
            let mut out = IndexMap::new();
            out.insert("init".to_owned(), Value::Bool(true));
            out.insert(
                "value".to_owned(),
                args.get(1).cloned().unwrap_or(Value::Null),
            );
            Some(Value::Record(out))
        }
        _ => None,
    }
}

fn pool_parts(val: Option<&Value>) -> (i64, Vec<Value>) {
    let Some(Value::Record(rec)) = val else {
        return (0, Vec::new());
    };
    let cap = as_i64(rec.get("cap")).max(0);
    let items = extract_list(rec.get("items"));
    (cap, items)
}

fn make_pool(cap: i64, items: Vec<Value>) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("cap".to_owned(), Value::Int(cap.max(0)));
    rec.insert("items".to_owned(), Value::List(items));
    Value::Record(rec)
}

pub(super) fn eval_std_pool_call(func: &str, args: &[Value]) -> Option<Value> {
    if func == "new" {
        let cap = as_i64(args.first()).max(0);
        return Some(make_pool(cap, Vec::new()));
    }
    let (cap, mut items) = pool_parts(args.first());
    match func {
        "len" => Some(Value::Int(i64::try_from(items.len()).unwrap_or(0))),
        "capacity" => Some(Value::Int(cap)),
        "release" => {
            let cap_usize = usize::try_from(cap).unwrap_or(0);
            if items.len() < cap_usize {
                items.push(args.get(1).cloned().unwrap_or(Value::Null));
            }
            Some(make_pool(cap, items))
        }
        "acquire" => {
            let popped = items.pop();
            let mut res = IndexMap::new();
            res.insert("hit".to_owned(), Value::Bool(popped.is_some()));
            res.insert("value".to_owned(), popped.unwrap_or(Value::Null));
            res.insert("pool".to_owned(), make_pool(cap, items));
            Some(Value::Record(res))
        }
        _ => None,
    }
}

fn crc32_ieee(data: &[u8]) -> i64 {
    i64::from(prpl_stdlib::encoding::crc32(data))
}

fn decode_hex_bytes(raw: &str) -> Result<Vec<Value>, Value> {
    let trimmed = raw.trim();
    if !trimmed.len().is_multiple_of(2) {
        return Err(validation_err("", prpl_diag::native::INVALID_HEX_STRING));
    }
    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]);
        let lo = hex_nibble(pair[1]);
        match (hi, lo) {
            (Some(h), Some(l)) => out.push(Value::Int(i64::from((h << 4) | l))),
            _ => return Err(validation_err("", prpl_diag::native::INVALID_HEX_STRING)),
        }
    }
    Ok(out)
}

pub(super) const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn bytes_to_hex(bs: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bs.len() * 2);
    for &b in bs {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn eval_bytes_transform(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "from_text" => {
            let s = show_value(args.first().unwrap_or(&Value::Void));
            Some(Value::List(
                s.as_bytes()
                    .iter()
                    .map(|&b| Value::Int(i64::from(b)))
                    .collect(),
            ))
        }
        "to_text" => {
            let bs = extract_bytes(args.first());
            let text = String::from_utf8(bs).unwrap_or_else(|e| {
                e.into_bytes()
                    .into_iter()
                    .map(|b| if b < 0x80 { b as char } else { '?' })
                    .collect()
            });
            Some(Value::Text(text))
        }
        "to_hex" => Some(Value::Text(bytes_to_hex(&extract_bytes(args.first())))),
        "from_hex" => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            Some(match decode_hex_bytes(&raw) {
                Ok(list) => Value::List(list),
                Err(err) => err,
            })
        }
        "char_code" => {
            let s = show_value(args.first().unwrap_or(&Value::Void));
            let cp = s.chars().next().map_or(-1_i64, |c| i64::from(u32::from(c)));
            Some(Value::Int(cp))
        }
        "from_char_code" => {
            let cp = u32::try_from(as_i64(args.first())).ok();
            let text = cp
                .and_then(char::from_u32)
                .map_or_else(String::new, |c| c.to_string());
            Some(Value::Text(text))
        }
        _ => None,
    }
}

pub(super) fn eval_std_bytes_call(func: &str, args: &[Value]) -> Option<Value> {
    if let Some(v) = eval_bytes_transform(func, args) {
        return Some(v);
    }
    match func {
        "len" => Some(Value::Int(
            i64::try_from(extract_bytes(args.first()).len()).unwrap_or(0),
        )),
        "slice" => {
            let bs = extract_bytes(args.first());
            let len = bs.len();
            let start = usize::try_from(as_i64(args.get(1)).max(0))
                .unwrap_or(len)
                .min(len);
            let end = usize::try_from(as_i64(args.get(2)).max(0))
                .unwrap_or(len)
                .min(len);
            let out = if start < end {
                bs[start..end]
                    .iter()
                    .map(|&b| Value::Int(i64::from(b)))
                    .collect()
            } else {
                Vec::new()
            };
            Some(Value::List(out))
        }
        "concat" => {
            let mut out = extract_bytes(args.first());
            out.extend(extract_bytes(args.get(1)));
            Some(Value::List(
                out.into_iter().map(|b| Value::Int(i64::from(b))).collect(),
            ))
        }
        "eq" => Some(Value::Bool(
            extract_bytes(args.first()) == extract_bytes(args.get(1)),
        )),
        "crc32" => Some(Value::Int(crc32_ieee(&extract_bytes(args.first())))),
        _ => None,
    }
}

pub(super) fn eval_std_crypto_call(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = show_value(args.first().unwrap_or(&Value::Void));
    let a1 = show_value(args.get(1).unwrap_or(&Value::Void));
    let a2 = show_value(args.get(2).unwrap_or(&Value::Void));
    let a3 = show_value(args.get(3).unwrap_or(&Value::Void));
    match func {
        "sha256" => Some(Value::Text(prpl_stdlib::crypto::sha256_hex(a0.as_bytes()))),
        "hmac_sha256" => Some(Value::Text(prpl_stdlib::crypto::hmac_sha256_hex(
            a0.as_bytes(),
            a1.as_bytes(),
        ))),
        "hkdf_sha256" => {
            let len = usize::try_from(as_i64(args.get(3)).max(0)).unwrap_or(0);
            Some(
                match prpl_stdlib::crypto::hkdf_sha256_hex(
                    a0.as_bytes(),
                    a1.as_bytes(),
                    a2.as_bytes(),
                    len,
                ) {
                    Ok(h) => Value::Text(h),
                    Err(msg) => validation_err("", msg),
                },
            )
        }
        "encrypt" => Some(
            match prpl_stdlib::crypto::encrypt_hex(&a0, &a1, a2.as_bytes(), a3.as_bytes()) {
                Ok(h) => Value::Text(h),
                Err(msg) => validation_err("", msg),
            },
        ),
        "decrypt" => Some(
            match prpl_stdlib::crypto::decrypt_text(&a0, &a1, &a2, a3.as_bytes()) {
                Ok(pt) => Value::Text(pt),
                Err(msg) => validation_err("", msg),
            },
        ),
        "constant_time_eq" => Some(Value::Bool(prpl_stdlib::crypto::constant_time_eq(
            a0.as_bytes(),
            a1.as_bytes(),
        ))),
        "random_hex" => {
            let len = usize::try_from(as_i64(args.first()).max(0)).unwrap_or(0);
            Some(match prpl_stdlib::crypto::random_hex(len) {
                Ok(h) => Value::Text(h),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => super::wave_b2_calls::eval_std_crypto_ext_call(func, args),
    }
}

pub(super) fn eval_std_encoding_call(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = show_value(args.first().unwrap_or(&Value::Void));
    let a1 = show_value(args.get(1).unwrap_or(&Value::Void));
    match func {
        "base64_encode" => Some(Value::Text(prpl_stdlib::encoding::base64_encode(&a0))),
        "base64_decode" => Some(match prpl_stdlib::encoding::base64_decode(&a0) {
            Ok(s) => Value::Text(s),
            Err(err) => validation_err("", err.message()),
        }),
        "base64url_encode" => Some(Value::Text(prpl_stdlib::encoding::base64url_encode(&a0))),
        "base64url_decode" => Some(match prpl_stdlib::encoding::base64url_decode(&a0) {
            Ok(s) => Value::Text(s),
            Err(err) => validation_err("", err.message()),
        }),
        "base32_encode" => Some(Value::Text(prpl_stdlib::encoding::base32_encode(&a0))),
        "base32_decode" => Some(match prpl_stdlib::encoding::base32_decode(&a0) {
            Ok(s) => Value::Text(s),
            Err(err) => validation_err("", err.message()),
        }),
        "hex_encode" => Some(Value::Text(prpl_stdlib::encoding::hex_encode(&a0))),
        "hex_decode" => Some(match prpl_stdlib::encoding::hex_decode(&a0) {
            Ok(s) => Value::Text(s),
            Err(err) => validation_err("", err.message()),
        }),
        "basic_auth" => Some(Value::Text(prpl_stdlib::encoding::basic_auth(&a0, &a1))),
        _ => None,
    }
}

fn bpe_pair(args: &[Value]) -> Value {
    let mut rec = IndexMap::new();
    let h = as_i64(args.first());
    let a = show_value(args.get(1).unwrap_or(&Value::Void));
    let b = show_value(args.get(2).unwrap_or(&Value::Void));
    if let Some((ids, split)) = prpl_stdlib::bpe::encode_pair(h, &a, &b) {
        let n = ids.len();
        rec.insert(
            "ids".to_owned(),
            Value::List(ids.into_iter().map(Value::Int).collect()),
        );
        rec.insert(
            "type_ids".to_owned(),
            Value::List((0..n).map(|i| Value::Int(i64::from(i >= split))).collect()),
        );
        rec.insert(
            "attention_mask".to_owned(),
            Value::List(vec![Value::Int(1); n]),
        );
        rec.insert(
            "special_tokens_mask".to_owned(),
            Value::List(vec![Value::Int(0); n]),
        );
    }
    Value::Record(rec)
}

fn encode_bpe_input(func: &str, args: &[Value]) -> Value {
    let h = as_i64(args.first());
    let s = show_value(args.get(1).unwrap_or(&Value::Void));
    let ids = match func {
        "encode_literal" => prpl_stdlib::bpe::encode_literal(h, &s),
        "offsets" => {
            prpl_stdlib::bpe::offsets(h, &s, matches!(args.get(2), Some(Value::Bool(true))))
        }
        _ => prpl_stdlib::bpe::encode_with(h, &s),
    };
    Value::List(ids.into_iter().map(Value::Int).collect())
}

pub(super) fn eval_std_bpe_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "load" => {
            let path = show_value(args.first().unwrap_or(&Value::Void));
            Some(Value::Int(prpl_stdlib::bpe::load_file(&path)))
        }
        "load_handle" => {
            let path = show_value(args.first().unwrap_or(&Value::Void));
            Some(Value::Int(prpl_stdlib::bpe::load_handle(&path)))
        }
        "close" => Some(Value::Bool(prpl_stdlib::bpe::close(as_i64(args.first())))),
        "last_error" => Some(Value::Text(prpl_stdlib::bpe::last_error())),
        "encode_pair" => Some(bpe_pair(args)),
        "vocab_size" => Some(Value::Int(prpl_stdlib::bpe::vocab_size())),
        "encode" => {
            let s = show_value(args.first().unwrap_or(&Value::Void));
            let ids = prpl_stdlib::bpe::encode(&s);
            Some(Value::List(ids.into_iter().map(Value::Int).collect()))
        }
        "encode_with" | "encode_literal" | "offsets" => Some(encode_bpe_input(func, args)),
        "encode_flat" => {
            let joined = show_value(args.first().unwrap_or(&Value::Void));
            let sep = show_value(args.get(1).unwrap_or(&Value::Void));
            let ids = prpl_stdlib::bpe::encode_flat(&joined, &sep);
            Some(Value::List(ids.into_iter().map(Value::Int).collect()))
        }
        "decode" | "decode_with" => {
            let (h, arg_idx) = if func == "decode_with" {
                (as_i64(args.first()), 1)
            } else {
                (0, 0)
            };
            let ids = match args.get(arg_idx) {
                Some(Value::List(items)) => items
                    .iter()
                    .filter_map(|v| match v {
                        Value::Int(n) => Some(*n),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            Some(Value::Text(prpl_stdlib::bpe::decode_with(h, &ids)))
        }
        _ => None,
    }
}
