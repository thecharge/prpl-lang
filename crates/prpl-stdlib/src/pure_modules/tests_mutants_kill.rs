//! Targeted high-signal mutant-killing unit tests for `prpl-stdlib`.

use super::asn1_der::{
    TAG_INTEGER, TAG_OID, TAG_UTC_TIME, encode_bit_string, encode_integer, encode_sequence,
    encode_tlv,
};
use super::cert::parse_der;
use super::compress::{deflate_compress, deflate_decompress, gzip_decompress, zstd_decompress};
use super::crypto_ext::{aes256_gcm_decrypt, blake3_hex, hmac_sha512_hex};
use super::iso_ext::{
    IsoDuration, iso8601_duration_format, iso8601_ordinal_date, mod97_compute, semver_satisfies,
};
use super::math_ext::{clamp, fract, lerp, sign};
use super::pqc_lattice::slh_dsa_128f_verify;
use super::protocols_device::{ram_pool_layout, sdio_decode_cmd, sdio_encode_cmd, usb_crc5};
use super::protocols_net::{
    ble_decode_adv, coap_decode_packet, coap_encode_packet, mqtt_decode_publish, wifi_wpa2_pmk_hex,
};
use super::rpc_frame::{rpc_decode_frame, rpc_encode_frame, rpc_validate_traceparent};
use super::ui_tokens::{DesignTokens, ansi_style, strip_ansi};
use crate::crypto::{from_hex, to_hex};
use crate::http_utils::{ws_frame_decode, ws_frame_encode};

#[test]
fn compress_dynamic_huffman_gzip_flags_and_zstd_fcs() {
    let dyn_hex = "05c1016103400cc430acb62fdf6efc015402000000000000000000000000000050555555555555555555adaaaaaaaaaa6adbb66ddbb6ddddddddddbdf7defb7cfffe7f";
    let dyn_bytes = from_hex(dyn_hex).expect("hex");
    let mut expected = Vec::new();
    for &(ch, count) in &[
        (b'a', 60usize),
        (b'b', 40),
        (b'c', 25),
        (b'd', 15),
        (b'e', 10),
        (b'f', 5),
    ] {
        expected.extend(std::iter::repeat_n(ch, count));
    }
    expected.extend_from_slice(b"ghij");
    assert_eq!(deflate_decompress(&dyn_bytes).expect("dyn"), expected);
    assert!(deflate_decompress(&dyn_bytes[..8]).is_err());

    let raw = b"ok";
    let def = deflate_compress(raw);
    let crc = crate::encoding::crc32(raw).to_le_bytes();
    let isz = u32::try_from(raw.len()).expect("u32").to_le_bytes();
    for (flg, extra) in [
        (0x04u8, vec![1u8, 0, b'X']),
        (0x08u8, b"n\0".to_vec()),
        (0x10u8, b"c\0".to_vec()),
        (0x02u8, vec![0xAA, 0xBB]),
    ] {
        let mut gz = vec![0x1f, 0x8b, 0x08, flg, 0, 0, 0, 0, 0, 0xff];
        gz.extend_from_slice(&extra);
        gz.extend_from_slice(&def);
        gz.extend_from_slice(&crc);
        gz.extend_from_slice(&isz);
        assert_eq!(gzip_decompress(&gz).expect("gz"), raw);
    }
    for bad in [
        &[0x1fu8; 17][..],
        &[
            0x1e, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        &[
            0x1f, 0x8a, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        &[
            0x1f, 0x8b, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    ] {
        assert!(gzip_decompress(bad).is_err());
    }

    let mut fcs2 = vec![0x28u8, 0xb5, 0x2f, 0xfd, 0x60, 0x01, 0x00];
    let hdr = 1u32 | (1u32 << 1) | (257u32 << 3);
    fcs2.extend_from_slice(&hdr.to_le_bytes()[..3]);
    fcs2.push(b'A');
    assert_eq!(zstd_decompress(&fcs2).expect("fcs2"), vec![b'A'; 257]);

    let mut fcs8 = vec![0x28u8, 0xb5, 0x2f, 0xfd, 0xE0];
    fcs8.extend_from_slice(&2u64.to_le_bytes());
    let hdr2 = 1u32 | (2u32 << 3);
    fcs8.extend_from_slice(&hdr2.to_le_bytes()[..3]);
    fcs8.extend_from_slice(b"hi");
    assert_eq!(zstd_decompress(&fcs8).expect("fcs8"), b"hi");

    let mut no_csum = vec![0x28u8, 0xb5, 0x2f, 0xfd, 0x24, 0x01];
    let hdr3 = 1u32 | (1u32 << 3);
    no_csum.extend_from_slice(&hdr3.to_le_bytes()[..3]);
    no_csum.push(b'Z');
    assert!(zstd_decompress(&no_csum).is_err());
}

#[test]
fn math_ext_exact_boundaries() {
    assert_eq!(fract(f64::NEG_INFINITY).to_bits(), (-0.0_f64).to_bits());
    assert_eq!(sign(-0.0_f64).to_bits(), (-0.0_f64).to_bits());
    for (x, lo, hi) in [
        (f64::NAN, 0.0, 1.0),
        (0.5, f64::NAN, 1.0),
        (0.5, 0.0, f64::NAN),
    ] {
        assert!(clamp(x, lo, hi).is_nan());
    }
    for (x, lo, hi, want) in [
        (0.0, 0.0, 1.0, 0.0_f64),
        (1.0, 0.0, 1.0, 1.0),
        (2.0, 2.0, 2.0, 2.0),
    ] {
        assert_eq!(clamp(x, lo, hi).to_bits(), want.to_bits());
    }
    for (a, b, t) in [
        (f64::NAN, 1.0, 0.5),
        (0.0, f64::NAN, 0.5),
        (0.0, 1.0, f64::NAN),
    ] {
        assert!(lerp(a, b, t).is_nan());
    }
    assert_eq!(lerp(-0.0, 1.0, 0.0).to_bits(), (-0.0_f64).to_bits());
    assert_eq!(lerp(1.0, -0.0, 1.0).to_bits(), (-0.0_f64).to_bits());
}

#[test]
fn iso_ext_exact_boundaries() {
    for (dur, want) in [
        (IsoDuration::default(), "PT0S"),
        (
            IsoDuration {
                hours: 2,
                ..IsoDuration::default()
            },
            "PT2H",
        ),
        (
            IsoDuration {
                minutes: 3,
                ..IsoDuration::default()
            },
            "PT3M",
        ),
    ] {
        assert_eq!(iso8601_duration_format(&dur), want);
    }
    assert_eq!(iso8601_ordinal_date(2024, 1, 1).expect("d"), "2024-001");
    assert!(iso8601_ordinal_date(2024, 1, 0).is_err());
    assert_eq!(mod97_compute("A").expect("A"), 68);
    assert_eq!(mod97_compute("Z").expect("Z"), 90);

    for (ver, range, want) in [
        ("1.2.2", "<1.2.3", true),
        ("1.2.3", "<1.2.3", false),
        ("1.2.3", ">=1.2.3", true),
        ("1.2.2", ">=1.2.3", false),
        ("1.2.2", "=1.2.3", false),
        ("1.2.2", "1.2.3", false),
        ("1.2.3", "x", true),
        ("1.2.3", "X", true),
        ("1.2.3", "", true),
    ] {
        assert_eq!(semver_satisfies(ver, range).expect("ok"), want);
    }
    for bad in [">=bad", "<=bad", ">bad", "<bad", "^bad", "~bad", "=bad"] {
        assert!(semver_satisfies("1.2.3", bad).is_err());
    }
}

#[test]
fn protocols_rpc_http_and_ui_edges() {
    let cmd = sdio_encode_cmd(63, 0x1234_5678).expect("cmd");
    let dec = sdio_decode_cmd(&cmd).expect("dec");
    assert_eq!((dec.cmd_index, dec.arg), (63, 0x1234_5678));
    assert!(usb_crc5(0x7FF).is_ok());
    assert_eq!(ram_pool_layout(8, 0, 8).expect("lay0").total_bytes, 0);

    for bad_tp in [
        "00-4bf92f3577b34da6a3ce929d0e0e4736X00f067aa0ba902b7-01",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7X01",
        "00-4bf92f3577b34da6a3ce929d0e0e473g-00f067aa0ba902b7-01",
    ] {
        assert!(!rpc_validate_traceparent(bad_tp));
    }
    let f = rpc_encode_frame(1, "m", "", "aa").expect("f");
    assert!(rpc_decode_frame(&format!("{f}00")).is_err());
    let mut raw = from_hex(&f).expect("raw");
    raw[0] = b'X';
    assert!(rpc_decode_frame(&to_hex(&raw)).is_err());

    let f125 = ws_frame_encode(1, &[b'x'; 125], false);
    assert_eq!(f125.len(), 2 + 125);
    assert_eq!(ws_frame_decode(&f125).expect("125").payload.len(), 125);
    let mut fin0 = ws_frame_encode(1, b"hi", false);
    fin0[0] &= 0x7F;
    assert!(!ws_frame_decode(&fin0).expect("fin0").fin);

    let diamond = r#"{
        "c": { "$value": "v" },
        "a": { "$value": "{c}" },
        "b": { "$value": "{c}" },
        "both": { "$value": ["{a}", "{b}"] }
    }"#;
    let dt = DesignTokens::from_json(diamond).expect("diamond");
    assert_eq!(
        dt.get("both").expect("both").value,
        serde_json::json!(["v", "v"])
    );
    assert_eq!(
        (
            strip_ansi("ab\x1b").as_str(),
            strip_ansi("a\x1bXb").as_str()
        ),
        ("ab\x1b", "a\x1bXb")
    );
    assert_eq!(ansi_style("hi", " , bold , "), "\x1b[1mhi\x1b[0m");
}

fn minimal_der_cert(not_before: &[u8], not_after: &[u8], spki_oid: &[u8]) -> Vec<u8> {
    let alg = encode_sequence(&[&encode_tlv(TAG_OID, spki_oid)]);
    let empty_name = encode_sequence(&[]);
    let validity = encode_sequence(&[not_before, not_after]);
    let spki = encode_sequence(&[&alg, &encode_bit_string(&[1, 2, 3, 4])]);
    let tbs = encode_sequence(&[
        &encode_integer(&[1]),
        &alg,
        &empty_name,
        &validity,
        &empty_name,
        &spki,
    ]);
    encode_sequence(&[&tbs, &alg, &encode_bit_string(&[0u8; 64])])
}

#[test]
fn cert_utc_time_and_spki_oids() {
    let nb = encode_tlv(TAG_UTC_TIME, b"991231235959Z");
    let na = encode_tlv(TAG_UTC_TIME, b"250101000000Z");
    let rsa_oid = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
    let ec_oid = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
    let unk_oid = &[0x2a, 0x01, 0x02];
    let c_rsa = parse_der(&minimal_der_cert(&nb, &na, rsa_oid)).expect("rsa");
    assert_eq!(
        (
            c_rsa.key_algorithm.as_str(),
            c_rsa.not_before,
            c_rsa.not_after
        ),
        ("RSA", 946_684_799, 1_735_689_600)
    );
    assert_eq!(
        parse_der(&minimal_der_cert(&nb, &na, ec_oid))
            .expect("ec")
            .key_algorithm,
        "EC"
    );
    assert_eq!(
        parse_der(&minimal_der_cert(&nb, &na, unk_oid))
            .expect("unk")
            .key_algorithm,
        "Unknown"
    );
    for bad in [
        encode_tlv(TAG_UTC_TIME, b"250101000000X"),
        encode_tlv(TAG_UTC_TIME, b"250101Z"),
        encode_tlv(TAG_INTEGER, b"250101000000Z"),
    ] {
        assert!(parse_der(&minimal_der_cert(&bad, &na, rsa_oid)).is_err());
    }
}

#[test]
fn crypto_gzip_protocols_and_ui_remaining_edges() {
    assert!(!slh_dsa_128f_verify(&[0u8; 32], b"m", &[0u8; 10]));
    assert!(aes256_gcm_decrypt(&[0u8; 32], &[0u8; 12], &[0u8; 15], b"").is_err());
    assert_eq!(hmac_sha512_hex(&[0x41u8; 130], b"data").len(), 128);
    assert_ne!(blake3_hex(&[0x55u8; 4096]), blake3_hex(&[0x55u8; 1024]));

    for flg in [0x08u8, 0x10, 0x02] {
        assert!(
            gzip_decompress(&[
                0x1f, 0x8b, 0x08, flg, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8
            ])
            .is_err()
        );
    }
}

#[test]
fn protocols_and_ui_remaining_edges() {
    assert_eq!(ble_decode_adv("0101").expect("ble").flags, 0);
    for bad in ["30040002fffe", "3004000161ff", "3080"] {
        assert!(mqtt_decode_publish(bad).is_err());
    }
    for n in [12usize, 13, 268, 269] {
        let seg = "a".repeat(n);
        let enc = coap_encode_packet(0, 1, 1, &seg, "").expect("coap");
        assert_eq!(coap_decode_packet(&enc).expect("dec").path, seg);
    }
    assert!(wifi_wpa2_pmk_hex(&"p".repeat(63), "IEEE").is_ok());

    let dt = DesignTokens::from_json(r#"{"$meta":{"$value":"ignored"},"x":{"$value":"{a}b}"}}"#)
        .expect("ui");
    assert!(dt.get("$meta").is_none());
    assert_eq!(dt.resolve_str("x").as_deref(), Some("{a}b}"));
    assert_eq!(strip_ansi("\x1b]0;a\x1b"), "");
}
