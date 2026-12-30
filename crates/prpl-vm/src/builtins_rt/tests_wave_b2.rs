//! Unit tests for `wave_b2_calls.rs` (`std/cert`, `std/compress`, `std/ui`, `std/crypto`, `std/iso`, `std/math`).

use super::wave_b2_calls::{
    eval_math_ext_call, eval_std_cert_call, eval_std_compress_call, eval_std_crypto_ext_call,
    eval_std_iso_ext_call, eval_std_ui_call,
};
use crate::value::Value;
use indexmap::IndexMap;

fn txt(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn rec_field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Record(m) => m.get(k).unwrap_or_else(|| panic!("missing field {k}")),
        other => panic!("expected Record, got {other:?}"),
    }
}

fn as_text(v: &Value) -> &str {
    match v {
        Value::Text(s) => s.as_str(),
        other => panic!("expected Text, got {other:?}"),
    }
}

fn as_int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        other => panic!("expected Int, got {other:?}"),
    }
}

fn is_err(v: &Value) -> bool {
    matches!(v, Value::Err { .. })
}

#[test]
fn cert_generate_inspect_and_hostname_checks() {
    let ca = eval_std_cert_call(
        "generate_self_signed",
        &[
            txt("TestCA"),
            Value::List(vec![txt("ca.example.com")]),
            Value::Int(30),
        ],
    )
    .expect("ok");
    let ca_pem = as_text(rec_field(&ca, "cert_pem")).to_owned();
    let ca_key = as_text(rec_field(&ca, "key_pem")).to_owned();
    assert!(ca_pem.contains("BEGIN CERTIFICATE") && ca_key.contains("BEGIN PRIVATE KEY"));

    let info = eval_std_cert_call("parse_pem", &[txt(&ca_pem)]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&info, "subject")),
            as_text(rec_field(&info, "issuer")),
            rec_field(&info, "is_ca"),
            rec_field(&info, "sans"),
        ),
        (
            "CN=TestCA",
            "CN=TestCA",
            &Value::Bool(true),
            &Value::List(vec![txt("ca.example.com")])
        )
    );
    let (nb, na) = (
        as_int(rec_field(&info, "not_before")),
        as_int(rec_field(&info, "not_after")),
    );
    let fp = as_text(rec_field(&info, "fingerprint_sha256")).to_owned();
    assert!(na > nb && fp.len() == 64);
    assert_eq!(
        eval_std_cert_call("inspect_pem", &[txt(&ca_pem)]),
        Some(info)
    );
    assert_eq!(
        eval_std_cert_call("fingerprint_sha256", &[txt(&ca_pem)]),
        Some(txt(&fp))
    );

    for (ts, want) in [(nb, true), (na, true), (nb - 1, false), (na + 1, false)] {
        assert_eq!(
            eval_std_cert_call("is_valid_at", &[txt(&ca_pem), Value::Int(ts)]),
            Some(Value::Bool(want))
        );
    }
    for (host, want) in [("ca.example.com", true), ("other.example.com", false)] {
        assert_eq!(
            eval_std_cert_call("verify_hostname", &[txt(&ca_pem), txt(host)]),
            Some(Value::Bool(want))
        );
    }
    check_cert_csr_and_der(&ca_pem, &ca_key, nb);
    check_cert_error_paths(&ca_pem, &ca_key);
}

fn check_cert_csr_and_der(ca_pem: &str, ca_key: &str, nb: i64) {
    let csr = eval_std_cert_call(
        "create_csr",
        &[
            txt("leaf.example.com"),
            Value::List(vec![txt("leaf.example.com")]),
        ],
    )
    .expect("ok");
    let csr_pem = as_text(rec_field(&csr, "csr_pem")).to_owned();
    assert!(as_text(rec_field(&csr, "key_pem")).contains("BEGIN PRIVATE KEY"));
    let leaf_pem = as_text(
        &eval_std_cert_call(
            "sign_csr",
            &[txt(&csr_pem), txt(ca_pem), txt(ca_key), Value::Int(10)],
        )
        .expect("ok"),
    )
    .to_owned();
    assert_eq!(
        eval_std_cert_call(
            "verify_chain",
            &[txt(&leaf_pem), txt(ca_pem), Value::Int(nb + 10)]
        ),
        Some(Value::Bool(true))
    );
    assert_eq!(
        eval_std_cert_call(
            "verify_chain",
            &[txt("bad"), txt(ca_pem), Value::Int(nb + 10)]
        ),
        Some(Value::Bool(false))
    );

    let der = prpl_stdlib::pure_modules::cert::parse_pem(ca_pem)
        .expect("ok")
        .raw_der;
    let der_info =
        eval_std_cert_call("parse_der", &[txt(&prpl_stdlib::crypto::to_hex(&der))]).expect("ok");
    assert_eq!(as_text(rec_field(&der_info, "subject")), "CN=TestCA");
}

fn check_cert_error_paths(ca_pem: &str, ca_key: &str) {
    let cases: Vec<(&str, Vec<Value>)> = vec![
        ("parse_pem", vec![txt("not a pem")]),
        ("parse_der", vec![txt("zzzz")]),
        ("parse_der", vec![txt("0102")]),
        ("fingerprint_sha256", vec![txt("bad")]),
        ("is_valid_at", vec![txt("bad"), Value::Int(0)]),
        ("verify_hostname", vec![txt("bad"), txt("a")]),
        (
            "sign_csr",
            vec![txt("bad"), txt(ca_pem), txt(ca_key), Value::Int(1)],
        ),
    ];
    for (func, args) in cases {
        assert!(is_err(&eval_std_cert_call(func, &args).expect("ok")));
    }
    assert_eq!(eval_std_cert_call("unknown", &[]), None);
}

#[test]
fn compress_all_codecs_and_errors() {
    let payload = "hello world hello world hello world 12345";
    for (enc, dec) in [
        ("deflate", "inflate"),
        ("gzip", "gunzip"),
        ("zstd_compress", "zstd_decompress"),
    ] {
        let hex = as_text(&eval_std_compress_call(enc, &[txt(payload)]).expect("ok")).to_owned();
        assert!(!hex.is_empty());
        assert_eq!(
            eval_std_compress_call(dec, &[txt(&hex)]),
            Some(txt(payload))
        );
        assert!(is_err(
            &eval_std_compress_call(dec, &[txt("not_hex!")]).expect("ok")
        ));
        assert!(is_err(
            &eval_std_compress_call(dec, &[txt("deadbeef")]).expect("ok")
        ));
    }
    assert_eq!(eval_std_compress_call("unknown", &[]), None);
}

#[test]
fn ui_tokens_and_ansi_calls() {
    let json = r##"{"color":{"primary":{"$value":"#112233","$type":"color"},"accent":{"$value":"#445566","$type":"color"}}}"##;
    let toks = eval_std_ui_call("tokens_load", &[txt(json)]).expect("ok");
    assert_eq!(
        eval_std_ui_call("tokens_resolve", &[toks.clone(), txt("color.primary")]),
        Some(txt("#112233"))
    );
    assert_eq!(
        eval_std_ui_call("tokens_resolve", &[toks.clone(), txt("missing")]),
        Some(Value::Null)
    );
    assert_eq!(
        eval_std_ui_call("tokens_resolve", &[Value::Int(1), txt("a")]),
        Some(Value::Null)
    );
    assert!(is_err(
        &eval_std_ui_call("tokens_load", &[txt("{bad")]).expect("ok")
    ));

    let css = as_text(&eval_std_ui_call("tokens_css_vars", &[toks]).expect("ok")).to_owned();
    assert!(css.starts_with(":root {\n") && css.ends_with("}\n"));
    assert!(
        css.contains("  --color-accent: #445566;\n")
            && css.contains("  --color-primary: #112233;\n")
    );
    assert_eq!(
        eval_std_ui_call("tokens_css_vars", &[Value::Null]),
        Some(txt(":root {\n}\n"))
    );

    let styled = eval_std_ui_call("ansi_style", &[txt("hi"), txt("bold")]).expect("ok");
    assert!(as_text(&styled).contains("hi"));
    assert_eq!(eval_std_ui_call("strip_ansi", &[styled]), Some(txt("hi")));
    assert!(as_int(&eval_std_ui_call("term_width", &[]).expect("ok")) > 0);
    assert!(as_int(&eval_std_ui_call("term_height", &[]).expect("ok")) > 0);
}

#[test]
fn ui_nodes_and_rendering() {
    let t1 = eval_std_ui_call("text_node", &[txt("A"), txt("")]).expect("ok");
    let t2 = eval_std_ui_call("text_node", &[txt("B"), txt("bold")]).expect("ok");
    assert_eq!(
        eval_std_ui_call("render", std::slice::from_ref(&t1)),
        Some(txt("A"))
    );
    assert!(
        as_text(&eval_std_ui_call("render", std::slice::from_ref(&t2)).expect("ok")).contains('B')
    );

    let row = eval_std_ui_call(
        "row_node",
        &[Value::List(vec![t1.clone(), t1.clone()]), Value::Int(2)],
    )
    .expect("ok");
    let col = eval_std_ui_call(
        "col_node",
        &[Value::List(vec![t1.clone(), t1.clone()]), Value::Int(1)],
    )
    .expect("ok");
    assert_eq!(eval_std_ui_call("render", &[row]), Some(txt("A  A")));
    assert_eq!(eval_std_ui_call("render", &[col]), Some(txt("A\n\nA")));

    let b_bordered =
        eval_std_ui_call("box_node", &[txt("T"), Value::List(vec![t1.clone()])]).expect("ok");
    let r_bordered = as_text(&eval_std_ui_call("render", &[b_bordered]).expect("ok")).to_owned();
    assert!(r_bordered.contains("+-T-+") && r_bordered.contains("| A |"));

    let b_notitle = eval_std_ui_call(
        "box_node",
        &[txt(""), Value::List(vec![t1.clone()]), Value::Bool(true)],
    )
    .expect("ok");
    assert!(as_text(&eval_std_ui_call("render", &[b_notitle]).expect("ok")).starts_with("+---+"));

    let b_noborder = eval_std_ui_call(
        "box_node",
        &[txt("H"), Value::List(vec![t1.clone()]), Value::Bool(false)],
    )
    .expect("ok");
    let b_bare = eval_std_ui_call(
        "box_node",
        &[txt(""), Value::List(vec![t1]), Value::Bool(false)],
    )
    .expect("ok");
    assert_eq!(eval_std_ui_call("render", &[b_noborder]), Some(txt("H\nA")));
    assert_eq!(eval_std_ui_call("render", &[b_bare]), Some(txt("A")));
    assert_eq!(
        eval_std_ui_call("render", &[Value::Int(42)]),
        Some(txt("42"))
    );

    for kind in ["row", "col"] {
        let mut rec = IndexMap::new();
        rec.insert("kind".to_owned(), txt(kind));
        assert_eq!(
            eval_std_ui_call("render", &[Value::Record(rec)]),
            Some(txt(""))
        );
    }
    let mut unk = IndexMap::new();
    unk.insert("kind".to_owned(), txt("other"));
    assert!(
        as_text(&eval_std_ui_call("render", &[Value::Record(unk)]).expect("ok")).contains("other")
    );
    assert_eq!(eval_std_ui_call("render", &[]), Some(txt("")));
    assert_eq!(eval_std_ui_call("unknown", &[]), None);
}

#[test]
fn crypto_keys_aead_hash_and_kdf() {
    let kp = eval_std_crypto_ext_call("ed25519_keygen", &[]).expect("ok");
    let (sk, pk) = (
        as_text(rec_field(&kp, "private_hex")).to_owned(),
        as_text(rec_field(&kp, "public_hex")).to_owned(),
    );
    let sig =
        as_text(&eval_std_crypto_ext_call("ed25519_sign", &[txt(&sk), txt("msg")]).expect("ok"))
            .to_owned();
    assert_eq!(
        eval_std_crypto_ext_call("ed25519_verify", &[txt(&pk), txt("msg"), txt(&sig)]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        eval_std_crypto_ext_call("ed25519_verify", &[txt(&pk), txt("bad"), txt(&sig)]),
        Some(Value::Bool(false))
    );

    let xa = eval_std_crypto_ext_call("x25519_keygen", &[]).expect("ok");
    let xb = eval_std_crypto_ext_call("x25519_keygen", &[]).expect("ok");
    let ss1 = eval_std_crypto_ext_call(
        "x25519_shared_secret",
        &[
            rec_field(&xa, "private_hex").clone(),
            rec_field(&xb, "public_hex").clone(),
        ],
    )
    .expect("ok");
    let ss2 = eval_std_crypto_ext_call(
        "x25519_shared_secret",
        &[
            rec_field(&xb, "private_hex").clone(),
            rec_field(&xa, "public_hex").clone(),
        ],
    )
    .expect("ok");
    assert_eq!(ss1, ss2);

    let (key, nonce) = ("11".repeat(32), "22".repeat(12));
    let ct = eval_std_crypto_ext_call(
        "aes256_gcm_encrypt",
        &[txt(&key), txt(&nonce), txt("secret"), txt("aad")],
    )
    .expect("ok");
    assert_eq!(
        eval_std_crypto_ext_call(
            "aes256_gcm_decrypt",
            &[txt(&key), txt(&nonce), ct.clone(), txt("aad")]
        ),
        Some(txt("secret"))
    );

    for (func, args, len) in [
        ("sha512", vec![txt("abc")], 128usize),
        ("blake3", vec![txt("abc")], 64),
        ("hmac_sha512", vec![txt("k"), txt("m")], 128),
        (
            "pbkdf2_sha256",
            vec![txt("pw"), txt("salt"), Value::Int(10), Value::Int(16)],
            32,
        ),
        ("random_bytes", vec![Value::Int(8)], 16),
    ] {
        assert_eq!(
            as_text(&eval_std_crypto_ext_call(func, &args).expect("ok")).len(),
            len
        );
    }

    check_crypto_key_and_aead_errors(&sig, &key, &nonce, ct);
}

fn check_crypto_key_and_aead_errors(sig: &str, key: &str, nonce: &str, ct: Value) {
    let bad: Vec<(&str, Vec<Value>)> = vec![
        ("ed25519_sign", vec![txt("aa"), txt("m")]),
        ("ed25519_verify", vec![txt("aa"), txt("m"), txt(sig)]),
        ("x25519_shared_secret", vec![txt("00"), txt("00")]),
        (
            "aes256_gcm_decrypt",
            vec![txt(key), txt(nonce), ct, txt("wrong")],
        ),
        (
            "aes256_gcm_encrypt",
            vec![txt("aa"), txt(nonce), txt("x"), txt("")],
        ),
        (
            "aes256_gcm_decrypt",
            vec![txt("aa"), txt(nonce), txt("bb"), txt("")],
        ),
        (
            "pbkdf2_sha256",
            vec![txt("pw"), txt("salt"), Value::Int(0), Value::Int(16)],
        ),
        ("random_bytes", vec![Value::Int(10_000_000)]),
    ];
    for (func, args) in bad {
        assert!(is_err(&eval_std_crypto_ext_call(func, &args).expect("ok")));
    }
    assert_eq!(eval_std_crypto_ext_call("unknown", &[]), None);
}

#[test]
fn crypto_jwt_and_paseto() {
    let tok = eval_std_crypto_ext_call("jwt_sign_hs256", &[txt(r#"{"sub":"u1"}"#), txt("sec")])
        .expect("ok");
    assert!(
        as_text(&eval_std_crypto_ext_call("jwt_verify_hs256", &[tok, txt("sec")]).expect("ok"))
            .contains("u1")
    );

    let kp = eval_std_crypto_ext_call("ed25519_keygen", &[]).expect("ok");
    let (sk, pk) = (
        as_text(rec_field(&kp, "private_hex")).to_owned(),
        as_text(rec_field(&kp, "public_hex")).to_owned(),
    );
    let ed_tok =
        eval_std_crypto_ext_call("jwt_eddsa_sign", &[txt(r#"{"sub":"a"}"#), txt(&sk)]).expect("ok");
    assert!(
        as_text(
            &eval_std_crypto_ext_call(
                "jwt_eddsa_verify",
                &[ed_tok.clone(), txt(&pk), Value::Int(100)]
            )
            .expect("ok")
        )
        .contains("\"sub\":\"a\"")
    );

    let jwks = eval_std_crypto_ext_call("jwks_export_ed25519", &[txt("k1"), txt(&pk)]).expect("ok");
    assert!(
        as_text(
            &eval_std_crypto_ext_call(
                "jwks_verify_jwt",
                &[jwks, txt("k1"), ed_tok.clone(), Value::Int(100)]
            )
            .expect("ok")
        )
        .contains("\"sub\":\"a\"")
    );

    let ptok = eval_std_crypto_ext_call(
        "paseto_v4_public_sign",
        &[txt(&sk), txt("hello"), txt("ftr"), txt("imp")],
    )
    .expect("ok");
    let pver = eval_std_crypto_ext_call("paseto_v4_public_verify", &[txt(&pk), ptok, txt("imp")])
        .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&pver, "message")),
            as_text(rec_field(&pver, "footer"))
        ),
        ("hello", "ftr")
    );

    let (k32, n32) = ("33".repeat(32), "44".repeat(32));
    let ltok = eval_std_crypto_ext_call(
        "paseto_v4_local_encrypt",
        &[txt(&k32), txt(&n32), txt("body"), txt("ft"), txt("im")],
    )
    .expect("ok");
    let ldec = eval_std_crypto_ext_call("paseto_v4_local_decrypt", &[txt(&k32), ltok, txt("im")])
        .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&ldec, "message")),
            as_text(rec_field(&ldec, "footer"))
        ),
        ("body", "ft")
    );

    check_jwt_paseto_errors(ed_tok, &n32);
}

fn check_jwt_paseto_errors(ed_tok: Value, n32: &str) {
    let bad: Vec<(&str, Vec<Value>)> = vec![
        ("jwt_verify_hs256", vec![txt("bad"), txt("sec")]),
        ("jwt_eddsa_sign", vec![txt("{}"), txt("bad")]),
        ("jwt_eddsa_verify", vec![ed_tok, txt("bad"), Value::Int(0)]),
        ("jwks_export_ed25519", vec![txt("k1"), txt("bad")]),
        (
            "jwks_verify_jwt",
            vec![txt("bad"), txt("{}"), txt("k1"), Value::Int(0)],
        ),
        (
            "paseto_v4_public_sign",
            vec![txt("bad"), txt("h"), txt(""), txt("")],
        ),
        (
            "paseto_v4_public_verify",
            vec![txt("bad"), txt("x"), txt("")],
        ),
        (
            "paseto_v4_local_encrypt",
            vec![txt("aa"), txt(n32), txt("b"), txt(""), txt("")],
        ),
        (
            "paseto_v4_local_decrypt",
            vec![txt("aa"), txt("x"), txt("")],
        ),
    ];
    for (func, args) in bad {
        assert!(is_err(&eval_std_crypto_ext_call(func, &args).expect("ok")));
    }
}

#[test]
fn iso_ext_calls() {
    let d = as_int(&eval_std_iso_ext_call("mod97_compute", &[txt("123456")]).expect("ok"));
    assert!((1..=98).contains(&d));
    assert_eq!(
        eval_std_iso_ext_call("mod97_check", &[txt(&format!("123456{d:02}"))]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        eval_std_iso_ext_call("mod97_check", &[txt("12345600")]),
        Some(Value::Bool(false))
    );

    let u5 = eval_std_iso_ext_call(
        "uuid_v5",
        &[
            txt("6ba7b810-9dad-11d1-80b4-00c04fd430c8"),
            txt("example.com"),
        ],
    )
    .expect("ok");
    assert_eq!(as_text(&u5).len(), 36);
    assert_eq!(
        as_text(&eval_std_iso_ext_call("ulid_new", &[]).expect("ok")).len(),
        26
    );

    let ok_cases: Vec<(&str, Vec<Value>, Value)> = vec![
        (
            "ip_canonical",
            vec![txt("2001:0db8::0001")],
            txt("2001:db8::1"),
        ),
        (
            "cidr_contains",
            vec![txt("10.0.0.0/8"), txt("10.1.2.3")],
            Value::Bool(true),
        ),
        (
            "semver_satisfies",
            vec![txt("1.2.3"), txt("^1.0.0")],
            Value::Bool(true),
        ),
        ("iso8601_duration_format", vec![Value::Null], txt("PT0S")),
        (
            "iso8601_week_date",
            vec![Value::Int(2024), Value::Int(1), Value::Int(1)],
            txt("2024-W01-1"),
        ),
        (
            "iso8601_ordinal_date",
            vec![Value::Int(2024), Value::Int(2), Value::Int(1)],
            txt("2024-032"),
        ),
        ("subdivision", vec![txt("us-ca")], txt("US-CA")),
    ];
    for (func, args, want) in ok_cases {
        assert_eq!(eval_std_iso_ext_call(func, &args), Some(want));
    }
}

#[test]
fn iso_ext_duration_and_language_calls() {
    let dur =
        eval_std_iso_ext_call("iso8601_duration_parse", &[txt("-P1Y2M3W4DT5H6M7S")]).expect("ok");
    for (k, v) in [
        ("years", 1),
        ("months", 2),
        ("weeks", 3),
        ("days", 4),
        ("hours", 5),
        ("minutes", 6),
        ("seconds", 7),
    ] {
        assert_eq!(rec_field(&dur, k), &Value::Int(v));
    }
    assert_eq!(rec_field(&dur, "negative"), &Value::Bool(true));
    assert_eq!(
        eval_std_iso_ext_call("iso8601_duration_format", &[dur]),
        Some(txt("-P1Y2M3W4DT5H6M7S"))
    );

    let lang = eval_std_iso_ext_call("language", &[txt("en")]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&lang, "alpha2")),
            as_text(rec_field(&lang, "alpha3")),
            as_text(rec_field(&lang, "name"))
        ),
        ("en", "eng", "English")
    );
}

#[test]
fn iso_ext_error_paths() {
    let err_cases: Vec<(&str, Vec<Value>)> = vec![
        ("mod97_compute", vec![txt("!!!")]),
        ("uuid_v5", vec![txt("bad"), txt("x")]),
        ("ip_canonical", vec![txt("not_ip")]),
        ("cidr_contains", vec![txt("bad"), txt("1.2.3.4")]),
        ("semver_satisfies", vec![txt("bad"), txt("^1.0.0")]),
        ("iso8601_duration_parse", vec![txt("bad")]),
        (
            "iso8601_week_date",
            vec![Value::Int(2024), Value::Int(13), Value::Int(1)],
        ),
        (
            "iso8601_ordinal_date",
            vec![Value::Int(2024), Value::Int(2), Value::Int(31)],
        ),
        ("subdivision", vec![txt("bad")]),
        ("language", vec![txt("zzz")]),
    ];
    for (func, args) in err_cases {
        assert!(is_err(&eval_std_iso_ext_call(func, &args).expect("ok")));
    }
    assert_eq!(eval_std_iso_ext_call("unknown", &[]), None);
}

#[test]
fn math_ext_calls() {
    let exact: Vec<(&str, Vec<Value>, Value)> = vec![
        ("gcd", vec![Value::Int(12), Value::Int(18)], Value::Int(6)),
        ("lcm", vec![Value::Int(4), Value::Int(6)], Value::Int(12)),
        ("round", vec![Value::Float(2.6)], Value::Float(3.0)),
        ("sign", vec![Value::Float(-5.0)], Value::Float(-1.0)),
        (
            "clamp",
            vec![Value::Float(10.0), Value::Float(0.0), Value::Float(5.0)],
            Value::Float(5.0),
        ),
        (
            "lerp",
            vec![Value::Float(0.0), Value::Float(10.0), Value::Float(0.5)],
            Value::Float(5.0),
        ),
        (
            "fmod",
            vec![Value::Float(7.5), Value::Float(2.0)],
            Value::Float(1.5),
        ),
        ("is_nan", vec![Value::Float(f64::NAN)], Value::Bool(true)),
        (
            "is_inf",
            vec![Value::Float(f64::INFINITY)],
            Value::Bool(true),
        ),
        ("is_finite", vec![Value::Float(1.0)], Value::Bool(true)),
    ];
    for (func, args, want) in exact {
        assert_eq!(eval_math_ext_call(func, &args), Some(want));
    }
    for (func, args, want) in [
        ("pi", vec![], std::f64::consts::PI),
        ("tau", vec![], std::f64::consts::TAU),
        ("e", vec![], std::f64::consts::E),
        ("fract", vec![Value::Float(2.25)], 0.25),
        (
            "to_radians",
            vec![Value::Float(180.0)],
            std::f64::consts::PI,
        ),
        (
            "to_degrees",
            vec![Value::Float(std::f64::consts::PI)],
            180.0,
        ),
    ] {
        let Some(Value::Float(v)) = eval_math_ext_call(func, &args) else {
            panic!("expected float for {func}");
        };
        assert!((v - want).abs() < 1e-12);
    }
    assert_eq!(eval_math_ext_call("unknown", &[]), None);
}
