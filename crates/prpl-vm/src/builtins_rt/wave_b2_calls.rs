//! VM dispatchers for Wave B2 standard-library modules and extensions (`Tasks 18.7–18.12`):
//! `std/cert`, `std/compress`, `std/ui`, plus extensions to `std/crypto`, `std/iso`, and `std/math`.

use crate::eval::{as_f64, as_i64, json_to_value, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::crypto::{from_hex, to_hex};
use prpl_stdlib::pure_modules::{
    cert, compress, crypto_ext, iso_ext, jwt_paseto as jp, math_ext, ui_tokens,
};

fn s_arg(args: &[Value], i: usize) -> String {
    args.get(i).map_or_else(String::new, show_value)
}

fn text_list_arg(args: &[Value], i: usize) -> Vec<String> {
    match args.get(i) {
        Some(Value::List(xs)) => xs.iter().map(show_value).collect(),
        _ => Vec::new(),
    }
}

fn cert_info_to_value(c: &cert::X509Cert) -> Value {
    let info = cert::inspect(c);
    let mut rec = IndexMap::new();
    rec.insert(
        "subject".to_owned(),
        Value::Text(format!("CN={}", info.subject_cn)),
    );
    rec.insert(
        "issuer".to_owned(),
        Value::Text(format!("CN={}", info.issuer_cn)),
    );
    rec.insert("is_ca".to_owned(), Value::Bool(info.is_ca));
    rec.insert("not_before".to_owned(), Value::Int(info.not_before));
    rec.insert("not_after".to_owned(), Value::Int(info.not_after));
    rec.insert(
        "sans".to_owned(),
        Value::List(info.sans.into_iter().map(Value::Text).collect()),
    );
    rec.insert(
        "fingerprint_sha256".to_owned(),
        Value::Text(cert::fingerprint_sha256(c)),
    );
    Value::Record(rec)
}

fn eval_std_cert_gen(func: &str, a0: &str, args: &[Value]) -> Option<Value> {
    match func {
        "generate_self_signed" => {
            let sans = text_list_arg(args, 1);
            let san_refs: Vec<&str> = sans.iter().map(String::as_str).collect();
            let days = u32::try_from(as_i64(args.get(2)).max(0)).unwrap_or(0);
            Some(match cert::generate_self_signed(a0, &san_refs, days) {
                Ok((cert_pem, key_pem)) => {
                    let mut rec = IndexMap::new();
                    rec.insert("cert_pem".to_owned(), Value::Text(cert_pem));
                    rec.insert("key_pem".to_owned(), Value::Text(key_pem));
                    Value::Record(rec)
                }
                Err(msg) => validation_err("", msg),
            })
        }
        "create_csr" => {
            let sans = text_list_arg(args, 1);
            let san_refs: Vec<&str> = sans.iter().map(String::as_str).collect();
            Some(match cert::create_csr(a0, &san_refs) {
                Ok((csr_pem, key_pem)) => {
                    let mut rec = IndexMap::new();
                    rec.insert("csr_pem".to_owned(), Value::Text(csr_pem));
                    rec.insert("key_pem".to_owned(), Value::Text(key_pem));
                    Value::Record(rec)
                }
                Err(msg) => validation_err("", msg),
            })
        }
        "sign_csr" => {
            let ca_cert = s_arg(args, 1);
            let ca_key = s_arg(args, 2);
            let days = u32::try_from(as_i64(args.get(3)).max(0)).unwrap_or(0);
            Some(match cert::sign_csr(a0, &ca_cert, &ca_key, days) {
                Ok(pem) => Value::Text(pem),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => None,
    }
}

/// Evaluate `std/cert` calls.
pub(super) fn eval_std_cert_call(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    if let Some(v) = eval_std_cert_gen(func, &a0, args) {
        return Some(v);
    }
    match func {
        "parse_pem" | "inspect_pem" => Some(match cert::parse_pem(&a0) {
            Ok(c) => cert_info_to_value(&c),
            Err(msg) => validation_err("", msg),
        }),
        "parse_der" => {
            let Some(raw) = from_hex(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match cert::parse_der(&raw) {
                Ok(c) => cert_info_to_value(&c),
                Err(msg) => validation_err("", msg),
            })
        }
        "fingerprint_sha256" => Some(match cert::parse_pem(&a0) {
            Ok(c) => Value::Text(cert::fingerprint_sha256(&c)),
            Err(msg) => validation_err("", msg),
        }),
        "is_valid_at" => {
            let ts = as_i64(args.get(1));
            Some(match cert::parse_pem(&a0) {
                Ok(c) => Value::Bool(ts >= c.not_before && ts <= c.not_after),
                Err(msg) => validation_err("", msg),
            })
        }
        "verify_hostname" => {
            let host = s_arg(args, 1);
            Some(match cert::parse_pem(&a0) {
                Ok(c) => Value::Bool(cert::verify_hostname(&c, &host)),
                Err(msg) => validation_err("", msg),
            })
        }
        "verify_chain" => {
            let ca = s_arg(args, 1);
            let now = as_i64(args.get(2));
            Some(Value::Bool(cert::verify_chain(&a0, &ca, now).is_ok()))
        }
        _ => None,
    }
}

/// Evaluate `std/compress` calls.
pub(super) fn eval_std_compress_call(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    match func {
        "deflate" => Some(Value::Text(to_hex(&compress::deflate_compress(
            a0.as_bytes(),
        )))),
        "inflate" => {
            let Some(raw) = from_hex(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match compress::deflate_decompress(&raw) {
                Ok(bytes) => Value::Text(String::from_utf8_lossy(&bytes).into_owned()),
                Err(msg) => validation_err("", msg),
            })
        }
        "gzip" => Some(Value::Text(to_hex(&compress::gzip_compress(a0.as_bytes())))),
        "gunzip" => {
            let Some(raw) = from_hex(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match compress::gzip_decompress(&raw) {
                Ok(bytes) => Value::Text(String::from_utf8_lossy(&bytes).into_owned()),
                Err(msg) => validation_err("", msg),
            })
        }
        "zstd_compress" => Some(Value::Text(to_hex(&compress::zstd_compress(a0.as_bytes())))),
        "zstd_decompress" => {
            let Some(raw) = from_hex(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match compress::zstd_decompress(&raw) {
                Ok(bytes) => Value::Text(String::from_utf8_lossy(&bytes).into_owned()),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => None,
    }
}

fn eval_ui_tokens_load(args: &[Value]) -> Value {
    let raw = s_arg(args, 0);
    match ui_tokens::DesignTokens::from_json(&raw) {
        Ok(dt) => {
            let mut rec = IndexMap::new();
            for k in dt.keys() {
                if let Some(tok) = dt.get(&k) {
                    rec.insert(k, json_to_value(tok.value.clone()));
                }
            }
            Value::Record(rec)
        }
        Err(msg) => validation_err("", &msg),
    }
}

fn eval_ui_tokens_css_vars(args: &[Value]) -> Value {
    let mut out = String::from(":root {\n");
    if let Some(Value::Record(rec)) = args.first() {
        let mut keys: Vec<&String> = rec.keys().collect();
        keys.sort();
        for k in keys {
            if let Some(v) = rec.get(k) {
                let var = k.replace('.', "-");
                let s = show_value(v);
                out.push_str("  --");
                out.push_str(&var);
                out.push_str(": ");
                out.push_str(&s);
                out.push_str(";\n");
            }
        }
    }
    out.push_str("}\n");
    Value::Text(out)
}

/// Evaluate `std/ui` calls.
pub(super) fn eval_std_ui_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "tokens_load" => Some(eval_ui_tokens_load(args)),
        "tokens_resolve" => {
            let path = s_arg(args, 1);
            match args.first() {
                Some(Value::Record(rec)) => Some(rec.get(&path).cloned().unwrap_or(Value::Null)),
                _ => Some(Value::Null),
            }
        }
        "tokens_css_vars" => Some(eval_ui_tokens_css_vars(args)),
        "ansi_style" => Some(Value::Text(ui_tokens::ansi_style(
            &s_arg(args, 0),
            &s_arg(args, 1),
        ))),
        "strip_ansi" => Some(Value::Text(ui_tokens::strip_ansi(&s_arg(args, 0)))),
        "term_width" => Some(Value::Int(query_term_size().0)),
        "term_height" => Some(Value::Int(query_term_size().1)),
        "text_node" => Some(make_ui_text_node(args)),
        "box_node" => Some(make_ui_box_node(args)),
        "row_node" => Some(make_ui_flex_node("row", args)),
        "col_node" => Some(make_ui_flex_node("col", args)),
        "render" => Some(Value::Text(
            args.first().map_or_else(String::new, render_ui_node),
        )),
        _ => None,
    }
}

fn query_term_size() -> (i64, i64) {
    let env_w = std::env::var(prpl_constants::env::COLUMNS)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0);
    let env_h = std::env::var(prpl_constants::env::LINES)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0);
    if let (Some(w), Some(h)) = (env_w, env_h) {
        return (w, h);
    }
    #[cfg(unix)]
    if std::io::IsTerminal::is_terminal(&std::io::stdout())
        && let Ok(out) = std::process::Command::new("stty")
            .arg("size")
            .stdin(std::process::Stdio::inherit())
            .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut parts = text.split_whitespace();
        if let (Some(r), Some(c)) = (
            parts.next().and_then(|s| s.parse::<i64>().ok()),
            parts.next().and_then(|s| s.parse::<i64>().ok()),
        ) && r > 0
            && c > 0
        {
            return (env_w.unwrap_or(c), env_h.unwrap_or(r));
        }
    }
    (env_w.unwrap_or(80), env_h.unwrap_or(24))
}

fn make_ui_text_node(args: &[Value]) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("kind".to_owned(), Value::Text("text".to_owned()));
    rec.insert("content".to_owned(), Value::Text(s_arg(args, 0)));
    rec.insert("style".to_owned(), Value::Text(s_arg(args, 1)));
    Value::Record(rec)
}

fn make_ui_box_node(args: &[Value]) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("kind".to_owned(), Value::Text("box".to_owned()));
    rec.insert("title".to_owned(), Value::Text(s_arg(args, 0)));
    let children = match args.get(1) {
        Some(Value::List(xs)) => xs.clone(),
        _ => Vec::new(),
    };
    rec.insert("children".to_owned(), Value::List(children));
    let border = match args.get(2) {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    rec.insert("border".to_owned(), Value::Bool(border));
    Value::Record(rec)
}

fn make_ui_flex_node(kind: &str, args: &[Value]) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("kind".to_owned(), Value::Text(kind.to_owned()));
    let children = match args.first() {
        Some(Value::List(xs)) => xs.clone(),
        _ => Vec::new(),
    };
    rec.insert("children".to_owned(), Value::List(children));
    let gap = as_i64(args.get(1)).clamp(0, 64);
    rec.insert("gap".to_owned(), Value::Int(gap));
    Value::Record(rec)
}

fn render_ui_node(node: &Value) -> String {
    let Value::Record(rec) = node else {
        return show_value(node);
    };
    let kind = rec.get("kind").map_or_else(String::new, show_value);
    match kind.as_str() {
        "text" => {
            let content = rec.get("content").map_or_else(String::new, show_value);
            let style = rec.get("style").map_or_else(String::new, show_value);
            if style.is_empty() {
                content
            } else {
                ui_tokens::ansi_style(&content, &style)
            }
        }
        "row" => {
            let gap = usize::try_from(as_i64(rec.get("gap")).clamp(0, 64)).unwrap_or(0);
            let sep = " ".repeat(gap);
            match rec.get("children") {
                Some(Value::List(xs)) => {
                    xs.iter().map(render_ui_node).collect::<Vec<_>>().join(&sep)
                }
                _ => String::new(),
            }
        }
        "col" => {
            let gap = usize::try_from(as_i64(rec.get("gap")).clamp(0, 64)).unwrap_or(0);
            let sep = "\n".repeat(gap + 1);
            match rec.get("children") {
                Some(Value::List(xs)) => {
                    xs.iter().map(render_ui_node).collect::<Vec<_>>().join(&sep)
                }
                _ => String::new(),
            }
        }
        "box" => render_ui_box(rec),
        _ => show_value(node),
    }
}

fn render_ui_box(rec: &IndexMap<String, Value>) -> String {
    use std::fmt::Write as _;
    let title = rec.get("title").map_or_else(String::new, show_value);
    let border = !matches!(rec.get("border"), Some(Value::Bool(false)));
    let body = match rec.get("children") {
        Some(Value::List(xs)) => xs.iter().map(render_ui_node).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    };
    if !border {
        return if title.is_empty() {
            body
        } else {
            format!("{title}\n{body}")
        };
    }
    let lines: Vec<&str> = if body.is_empty() {
        vec![]
    } else {
        body.lines().collect()
    };
    let mut width = ui_tokens::strip_ansi(&title).chars().count();
    for line in &lines {
        width = width.max(ui_tokens::strip_ansi(line).chars().count());
    }
    let mut out = String::new();
    let dash = "-".repeat(width + 2);
    if title.is_empty() {
        let _ = writeln!(out, "+{dash}+");
    } else {
        let pad = "-".repeat(width.saturating_sub(ui_tokens::strip_ansi(&title).chars().count()));
        let _ = writeln!(out, "+-{title}{pad}-+");
    }
    for line in &lines {
        let vis = ui_tokens::strip_ansi(line).chars().count();
        let pad = " ".repeat(width.saturating_sub(vis));
        let _ = writeln!(out, "| {line}{pad} |");
    }
    let _ = write!(out, "+{dash}+");
    out
}

fn hex_32(hex: &str) -> Option<[u8; 32]> {
    let v = from_hex(hex)?;
    v.try_into().ok()
}

fn hex_12(hex: &str) -> Option<[u8; 12]> {
    let v = from_hex(hex)?;
    v.try_into().ok()
}

fn hex_64(hex: &str) -> Option<[u8; 64]> {
    let v = from_hex(hex)?;
    v.try_into().ok()
}

fn eval_crypto_keys(func: &str, a0: &str, a1: &str, a2: &str) -> Option<Value> {
    match func {
        "ed25519_keygen" => Some(match crypto_ext::ed25519_keygen() {
            Ok((priv_b, pub_b)) => {
                let mut rec = IndexMap::new();
                rec.insert("private_hex".to_owned(), Value::Text(to_hex(&priv_b)));
                rec.insert("public_hex".to_owned(), Value::Text(to_hex(&pub_b)));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "ed25519_sign" => {
            let Some(sk) = hex_32(a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(to_hex(&crypto_ext::ed25519_sign(
                &sk,
                a1.as_bytes(),
            ))))
        }
        "ed25519_verify" => {
            let (Some(pk), Some(sig)) = (hex_32(a0), hex_64(a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Bool(crypto_ext::ed25519_verify(
                &pk,
                a1.as_bytes(),
                &sig,
            )))
        }
        "x25519_keygen" => Some(match crypto_ext::x25519_keygen() {
            Ok((priv_b, pub_b)) => {
                let mut rec = IndexMap::new();
                rec.insert("private_hex".to_owned(), Value::Text(to_hex(&priv_b)));
                rec.insert("public_hex".to_owned(), Value::Text(to_hex(&pub_b)));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "x25519_shared_secret" => {
            let (Some(sk), Some(pk)) = (hex_32(a0), hex_32(a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match crypto_ext::x25519_shared_secret(&sk, &pk) {
                Ok(ss) => Value::Text(to_hex(&ss)),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => None,
    }
}

fn eval_crypto_aead_and_keys(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    let a1 = s_arg(args, 1);
    let a2 = s_arg(args, 2);
    let a3 = s_arg(args, 3);
    if let Some(v) = eval_crypto_keys(func, &a0, &a1, &a2) {
        return Some(v);
    }
    match func {
        "aes256_gcm_encrypt" => {
            let (Some(k), Some(n)) = (hex_32(&a0), hex_12(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(to_hex(&crypto_ext::aes256_gcm_encrypt(
                &k,
                &n,
                a2.as_bytes(),
                a3.as_bytes(),
            ))))
        }
        "aes256_gcm_decrypt" => {
            let (Some(k), Some(n), Some(ct)) = (hex_32(&a0), hex_12(&a1), from_hex(&a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(
                match crypto_ext::aes256_gcm_decrypt(&k, &n, &ct, a3.as_bytes()) {
                    Ok(pt) => Value::Text(String::from_utf8_lossy(&pt).into_owned()),
                    Err(msg) => validation_err("", msg),
                },
            )
        }
        _ => None,
    }
}

fn eval_crypto_jwt_eddsa(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    let a1 = s_arg(args, 1);
    match func {
        "jwt_eddsa_sign" => {
            let Some(seed) = hex_32(&a1) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(jp::jwt_eddsa_sign(&a0, &seed)))
        }
        "jwt_eddsa_verify" => {
            let Some(pk) = hex_32(&a1) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let now = u64::try_from(as_i64(args.get(2)).max(0)).unwrap_or(0);
            Some(match jp::jwt_eddsa_verify(&a0, &pk, now) {
                Ok(payload) => Value::Text(payload),
                Err(msg) => validation_err("", msg),
            })
        }
        "jwks_export_ed25519" => {
            let Some(pk) = hex_32(&a1) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(jp::jwks_export_ed25519(&a0, &pk)))
        }
        "jwks_verify_jwt" => {
            let a2 = s_arg(args, 2);
            let now = u64::try_from(as_i64(args.get(3)).max(0)).unwrap_or(0);
            Some(match jp::jwks_verify_jwt(&a0, &a1, &a2, now) {
                Ok(payload) => Value::Text(payload),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => None,
    }
}

fn paseto_ok_rec(msg: &[u8], ftr: &[u8]) -> Value {
    let mut rec = IndexMap::new();
    rec.insert(
        "message".to_owned(),
        Value::Text(String::from_utf8_lossy(msg).into_owned()),
    );
    rec.insert(
        "footer".to_owned(),
        Value::Text(String::from_utf8_lossy(ftr).into_owned()),
    );
    Value::Record(rec)
}

fn eval_crypto_paseto(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    let a1 = s_arg(args, 1);
    let a2 = s_arg(args, 2);
    let a3 = s_arg(args, 3);
    match func {
        "paseto_v4_public_sign" => {
            let Some(seed) = hex_32(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(jp::paseto_v4_public_sign(
                &seed,
                a1.as_bytes(),
                a2.as_bytes(),
                a3.as_bytes(),
            )))
        }
        "paseto_v4_public_verify" => {
            let Some(pk) = hex_32(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match jp::paseto_v4_public_verify(&pk, &a1, a2.as_bytes()) {
                Ok((m, f)) => paseto_ok_rec(&m, &f),
                Err(msg) => validation_err("", msg),
            })
        }
        "paseto_v4_local_encrypt" => {
            let (Some(k), Some(n)) = (hex_32(&a0), hex_32(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let a4 = s_arg(args, 4);
            Some(Value::Text(jp::paseto_v4_local_encrypt(
                &k,
                &n,
                a2.as_bytes(),
                a3.as_bytes(),
                a4.as_bytes(),
            )))
        }
        "paseto_v4_local_decrypt" => {
            let Some(k) = hex_32(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match jp::paseto_v4_local_decrypt(&k, &a1, a2.as_bytes()) {
                Ok((m, f)) => paseto_ok_rec(&m, &f),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => None,
    }
}

/// Evaluate `std/crypto` Wave B2 + Wave C3 extension calls.
pub(super) fn eval_std_crypto_ext_call(func: &str, args: &[Value]) -> Option<Value> {
    if let Some(v) = eval_crypto_aead_and_keys(func, args)
        .or_else(|| eval_crypto_jwt_eddsa(func, args))
        .or_else(|| eval_crypto_paseto(func, args))
    {
        return Some(v);
    }
    let a0 = s_arg(args, 0);
    let a1 = s_arg(args, 1);
    match func {
        "sha512" => Some(Value::Text(crypto_ext::sha512_hex(a0.as_bytes()))),
        "blake3" => Some(Value::Text(crypto_ext::blake3_hex(a0.as_bytes()))),
        "hmac_sha512" => Some(Value::Text(crypto_ext::hmac_sha512_hex(
            a0.as_bytes(),
            a1.as_bytes(),
        ))),
        "pbkdf2_sha256" => {
            let iters = u32::try_from(as_i64(args.get(2)).max(0)).unwrap_or(0);
            let dk_len = usize::try_from(as_i64(args.get(3)).max(0)).unwrap_or(0);
            Some(
                match crypto_ext::pbkdf2_sha256(a0.as_bytes(), a1.as_bytes(), iters, dk_len) {
                    Ok(dk) => Value::Text(to_hex(&dk)),
                    Err(msg) => validation_err("", msg),
                },
            )
        }
        "random_bytes" => {
            let len = usize::try_from(as_i64(args.first()).max(0)).unwrap_or(0);
            Some(match crypto_ext::random_bytes(len) {
                Ok(b) => Value::Text(to_hex(&b)),
                Err(msg) => validation_err("", msg),
            })
        }
        "jwt_sign_hs256" => Some(match crypto_ext::jwt_sign_hs256(&a0, a1.as_bytes()) {
            Ok(tok) => Value::Text(tok),
            Err(msg) => validation_err("", msg),
        }),
        "jwt_verify_hs256" => Some(
            match crypto_ext::jwt_verify_hs256(&a0, a1.as_bytes(), None) {
                Ok(payload) => Value::Text(payload.to_string()),
                Err(msg) => validation_err("", msg),
            },
        ),
        _ => None,
    }
}

fn duration_to_value(d: iso_ext::IsoDuration) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("negative".to_owned(), Value::Bool(d.negative));
    rec.insert(
        "years".to_owned(),
        Value::Int(i64::try_from(d.years).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "months".to_owned(),
        Value::Int(i64::try_from(d.months).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "weeks".to_owned(),
        Value::Int(i64::try_from(d.weeks).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "days".to_owned(),
        Value::Int(i64::try_from(d.days).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "hours".to_owned(),
        Value::Int(i64::try_from(d.hours).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "minutes".to_owned(),
        Value::Int(i64::try_from(d.minutes).unwrap_or(i64::MAX)),
    );
    rec.insert(
        "seconds".to_owned(),
        Value::Int(i64::try_from(d.seconds).unwrap_or(i64::MAX)),
    );
    Value::Record(rec)
}

fn rec_u64(rec: &IndexMap<String, Value>, k: &str) -> u64 {
    rec.get(k)
        .map_or(0, |v| u64::try_from(as_i64(Some(v)).max(0)).unwrap_or(0))
}

fn eval_iso_net_and_ids(func: &str, a0: &str, a1: &str) -> Option<Value> {
    match func {
        "mod97_compute" => Some(match iso_ext::mod97_compute(a0) {
            Ok(d) => Value::Int(i64::from(d)),
            Err(msg) => validation_err("", msg),
        }),
        "mod97_check" => Some(Value::Bool(iso_ext::mod97_check(a0))),
        "uuid_v5" => Some(match iso_ext::uuid_v5(a0, a1) {
            Ok(u) => Value::Text(u),
            Err(msg) => validation_err("", msg),
        }),
        "ulid_new" => Some(match iso_ext::ulid_new() {
            Ok(u) => Value::Text(u),
            Err(msg) => validation_err("", msg),
        }),
        "ip_canonical" => Some(match iso_ext::ip_canonical(a0) {
            Ok(ip) => Value::Text(ip),
            Err(msg) => validation_err("", msg),
        }),
        "cidr_contains" => Some(match iso_ext::cidr_contains(a0, a1) {
            Ok(b) => Value::Bool(b),
            Err(msg) => validation_err("", msg),
        }),
        "semver_satisfies" => Some(match iso_ext::semver_satisfies(a0, a1) {
            Ok(b) => Value::Bool(b),
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

/// Evaluate `std/iso` Wave B2 extension calls.
pub(super) fn eval_std_iso_ext_call(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    let a1 = s_arg(args, 1);
    if let Some(v) = eval_iso_net_and_ids(func, &a0, &a1) {
        return Some(v);
    }
    match func {
        "iso8601_duration_parse" => Some(match iso_ext::iso8601_duration_parse(&a0) {
            Ok(d) => duration_to_value(d),
            Err(msg) => validation_err("", msg),
        }),
        "iso8601_duration_format" => {
            let d = if let Some(Value::Record(rec)) = args.first() {
                iso_ext::IsoDuration {
                    negative: matches!(rec.get("negative"), Some(Value::Bool(true))),
                    years: rec_u64(rec, "years"),
                    months: rec_u64(rec, "months"),
                    weeks: rec_u64(rec, "weeks"),
                    days: rec_u64(rec, "days"),
                    hours: rec_u64(rec, "hours"),
                    minutes: rec_u64(rec, "minutes"),
                    seconds: rec_u64(rec, "seconds"),
                }
            } else {
                iso_ext::IsoDuration::default()
            };
            Some(Value::Text(iso_ext::iso8601_duration_format(&d)))
        }
        "iso8601_week_date" => {
            let y = i32::try_from(as_i64(args.first())).unwrap_or(0);
            let m = u32::try_from(as_i64(args.get(1)).max(0)).unwrap_or(0);
            let d = u32::try_from(as_i64(args.get(2)).max(0)).unwrap_or(0);
            Some(match iso_ext::iso8601_week_date(y, m, d) {
                Ok(s) => Value::Text(s),
                Err(msg) => validation_err("", msg),
            })
        }
        "iso8601_ordinal_date" => {
            let y = i32::try_from(as_i64(args.first())).unwrap_or(0);
            let m = u32::try_from(as_i64(args.get(1)).max(0)).unwrap_or(0);
            let d = u32::try_from(as_i64(args.get(2)).max(0)).unwrap_or(0);
            Some(match iso_ext::iso8601_ordinal_date(y, m, d) {
                Ok(s) => Value::Text(s),
                Err(msg) => validation_err("", msg),
            })
        }
        "subdivision" => Some(match iso_ext::subdivision(&a0) {
            Ok(s) => Value::Text(s),
            Err(msg) => validation_err("", msg),
        }),
        "language" => Some(match iso_ext::language(&a0) {
            Ok((a2, a3, name)) => {
                let mut rec = IndexMap::new();
                rec.insert("alpha2".to_owned(), Value::Text(a2.to_owned()));
                rec.insert("alpha3".to_owned(), Value::Text(a3.to_owned()));
                rec.insert("name".to_owned(), Value::Text(name.to_owned()));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

fn eval_math_ext_predicates(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "gcd" => Some(Value::Int(math_ext::gcd(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        "lcm" => Some(Value::Int(math_ext::lcm(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        "to_radians" => Some(Value::Float(math_ext::to_radians(as_f64(args.first())))),
        "to_degrees" => Some(Value::Float(math_ext::to_degrees(as_f64(args.first())))),
        "is_nan" => Some(Value::Bool(math_ext::is_nan(as_f64(args.first())))),
        "is_inf" => Some(Value::Bool(math_ext::is_inf(as_f64(args.first())))),
        "is_finite" => Some(Value::Bool(math_ext::is_finite(as_f64(args.first())))),
        _ => None,
    }
}

/// Evaluate `std/math` Wave B2 extension calls.
pub(super) fn eval_math_ext_call(func: &str, args: &[Value]) -> Option<Value> {
    if let Some(v) = eval_math_ext_predicates(func, args) {
        return Some(v);
    }
    match func {
        "pi" => Some(Value::Float(math_ext::PI)),
        "tau" => Some(Value::Float(math_ext::TAU)),
        "e" => Some(Value::Float(math_ext::E)),
        "round" => Some(Value::Float(math_ext::round(as_f64(args.first())))),
        "fract" => Some(Value::Float(math_ext::fract(as_f64(args.first())))),
        "sign" => Some(Value::Float(math_ext::sign(as_f64(args.first())))),
        "clamp" => Some(Value::Float(math_ext::clamp(
            as_f64(args.first()),
            as_f64(args.get(1)),
            as_f64(args.get(2)),
        ))),
        "lerp" => Some(Value::Float(math_ext::lerp(
            as_f64(args.first()),
            as_f64(args.get(1)),
            as_f64(args.get(2)),
        ))),
        "fmod" => Some(Value::Float(math_ext::fmod(
            as_f64(args.first()),
            as_f64(args.get(1)),
        ))),
        "min" => Some(Value::Float(math_ext::min(
            as_f64(args.first()),
            as_f64(args.get(1)),
        ))),
        "max" => Some(Value::Float(math_ext::max(
            as_f64(args.first()),
            as_f64(args.get(1)),
        ))),
        "ln" => Some(Value::Float(math_ext::ln(as_f64(args.first())))),
        "powi" => Some(Value::Float(math_ext::powi(
            as_f64(args.first()),
            as_i64(args.get(1)),
        ))),
        _ => None,
    }
}
