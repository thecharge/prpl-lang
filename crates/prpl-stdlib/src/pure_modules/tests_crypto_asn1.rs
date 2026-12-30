//! Comprehensive unit tests for `asn1_der.rs`, `crypto_ext.rs`, and `jwt_paseto.rs`.

use super::asn1_der::{
    TAG_INTEGER, TAG_OCTET_STRING, encode_integer, encode_tlv, expect_tag, pem_decode, pem_encode,
    read_tlv,
};
use super::crypto_ext::{
    blake3_hex, jwt_sign_hs256, jwt_verify_hs256, pbkdf2_sha256, x25519_shared_secret,
};
use super::jwt_paseto::{
    b64u_decode, b64u_encode, ed25519_pubkey, jwks_lookup_ed25519, jwt_eddsa_sign,
    jwt_eddsa_sign_with_header, jwt_eddsa_verify, paseto_v4_local_decrypt, paseto_v4_local_encrypt,
    paseto_v4_public_sign, paseto_v4_public_verify,
};

#[test]
fn asn1_der_lengths_integers_and_pem_edges() {
    for &len in &[0usize, 127, 128, 255, 256, 65_536] {
        let payload = vec![0xABu8; len];
        let encoded = encode_tlv(TAG_OCTET_STRING, &payload);
        let (elem, rest) = expect_tag(&encoded, TAG_OCTET_STRING).expect("valid tlv");
        assert!(rest.is_empty() && elem.value.len() == len);
    }
    for bad in [
        &[0x04u8][..],
        &[0x04, 0x80],
        &[0x04, 0x85, 0, 0, 0, 0, 0],
        &[0x04, 0x82, 0x01],
        &[0x04, 0x05, 0x01, 0x02],
    ] {
        assert!(read_tlv(bad).is_err());
    }
    assert!(expect_tag(&encode_tlv(TAG_OCTET_STRING, b"a"), TAG_INTEGER).is_err());

    for (raw, want) in [
        (&[][..], vec![TAG_INTEGER, 1, 0]),
        (&[0, 0], vec![TAG_INTEGER, 1, 0]),
        (&[0, 0x7F], vec![TAG_INTEGER, 1, 0x7F]),
        (&[0x80], vec![TAG_INTEGER, 2, 0x00, 0x80]),
    ] {
        assert_eq!(encode_integer(raw), want);
    }

    let pem = pem_encode("TEST BLOCK", b"hello der payload");
    let (lbl, der) = pem_decode(&pem, None).expect("any label");
    assert_eq!(
        (lbl.as_str(), der.as_slice()),
        ("TEST BLOCK", &b"hello der payload"[..])
    );
    assert!(pem_decode(&pem, Some("OTHER")).is_err());
    assert!(pem_decode("no header", None).is_err());
    assert!(pem_decode("-----BEGIN X-----\n!!!\n-----END X-----\n", Some("X")).is_err());
}

#[test]
fn crypto_ext_kdf_x25519_blake3_and_hs256_claims() {
    for (iters, dk) in [(0u32, 32usize), (1, 0), (1, 1025)] {
        assert!(pbkdf2_sha256(b"p", b"s", iters, dk).is_err());
    }
    assert_eq!(
        pbkdf2_sha256(b"password", b"salt", 2, 40)
            .expect("dk40")
            .len(),
        40
    );
    assert!(x25519_shared_secret(&[7u8; 32], &[0u8; 32]).is_err());
    assert_eq!(
        blake3_hex(b"a"),
        "17762fddd969a453925d65717ac3eea21320b66b54342fde15128d6caf21215f"
    );
    assert_ne!(blake3_hex(&[0x01u8; 65]), blake3_hex(&[0x02u8; 2048]));

    assert!(jwt_sign_hs256("not json", b"k").is_err());
    let tok = jwt_sign_hs256(r#"{"sub":"u","nbf":100,"exp":200}"#, b"sec").expect("sign");
    assert!(jwt_verify_hs256(&tok, b"sec", Some(100)).is_ok());
    assert!(jwt_verify_hs256(&tok, b"sec", Some(199)).is_ok());
    for (t, s, now) in [
        (tok.as_str(), &b"sec"[..], Some(99)),
        (tok.as_str(), &b"sec"[..], Some(200)),
        (tok.as_str(), &b"wrong"[..], None),
        ("a.b", &b"sec"[..], None),
        ("a.b.c.d", &b"sec"[..], None),
    ] {
        assert!(jwt_verify_hs256(t, s, now).is_err());
    }
    let bad_alg = format!(
        "{}.{}.{}",
        b64u_encode(br#"{"alg":"none"}"#),
        b64u_encode(b"{}"),
        b64u_encode(b"sig")
    );
    assert!(jwt_verify_hs256(&bad_alg, b"sec", None).is_err());
}

#[test]
fn jwt_eddsa_jwks_and_paseto_edges() {
    for data in [&b""[..], b"a", b"ab", b"abc", b"abcd"] {
        assert_eq!(b64u_decode(&b64u_encode(data)).expect("b64u"), data);
    }
    assert!(b64u_decode("a").is_err() && b64u_decode("!!!!").is_err());

    let seed = [0x42u8; 32];
    let pk = ed25519_pubkey(&seed);
    let jwt = jwt_eddsa_sign(r#"{"sub":"x","nbf":50,"exp":100}"#, &seed);
    assert!(jwt_eddsa_verify(&jwt, &pk, 50).is_ok() && jwt_eddsa_verify(&jwt, &pk, 99).is_ok());
    let wrong_alg = jwt_eddsa_sign_with_header(r#"{"alg":"HS256"}"#, "{}", &seed);
    for (t, now) in [
        (jwt.as_str(), 100),
        ("only.two", 0),
        (wrong_alg.as_str(), 0),
    ] {
        assert!(jwt_eddsa_verify(t, &pk, now).is_err());
    }

    for bad_jwks in [
        r#"{"keys":[{"kid":"k1","kty":"RSA","crv":"Ed25519","x":"AA"}]}"#,
        r#"{"keys":[{"kid":"k1","kty":"OKP","crv":"Ed25519"}]}"#,
        r#"{"keys":[{"kid":"k1","kty":"OKP","crv":"Ed25519","x":"AAAA"}]}"#,
    ] {
        assert!(jwks_lookup_ed25519(bad_jwks, "k1").is_err());
    }

    let p_noftr = paseto_v4_public_sign(&seed, b"hello", b"", b"");
    assert_eq!(
        paseto_v4_public_verify(&pk, &p_noftr, b"").expect("p"),
        (b"hello".to_vec(), Vec::new())
    );
    let short_pub = format!("v4.public.{}", b64u_encode(b"short"));
    assert!(paseto_v4_public_verify(&pk, "v3.public.abc", b"").is_err());
    assert!(paseto_v4_public_verify(&pk, &short_pub, b"").is_err());

    let (key, nonce) = ([0x11u8; 32], [0x22u8; 32]);
    let l_noftr = paseto_v4_local_encrypt(&key, &nonce, b"secret", b"", b"");
    assert_eq!(
        paseto_v4_local_decrypt(&key, &l_noftr, b"").expect("l"),
        (b"secret".to_vec(), Vec::new())
    );
    let short_loc = format!("v4.local.{}", b64u_encode(b"short"));
    assert!(paseto_v4_local_decrypt(&key, "v3.local.abc", b"").is_err());
    assert!(paseto_v4_local_decrypt(&key, &short_loc, b"").is_err());
}
