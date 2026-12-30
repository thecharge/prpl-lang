//! Comprehensive unit tests for `compress.rs`, `iso_ext.rs`, and `cert.rs`.

use super::cert::{
    create_csr, fingerprint_sha256, generate_self_signed, inspect, is_valid_at, parse_der,
    parse_pem, sign_csr, verify_chain, verify_hostname,
};
use super::compress::{
    deflate_compress, deflate_decompress, gzip_compress, gzip_decompress, xxh64, zstd_compress,
    zstd_decompress,
};
use super::iso_ext::{
    IsoDuration, cidr_contains, ip_canonical, iso8601_duration_format, iso8601_duration_parse,
    iso8601_ordinal_date, iso8601_week_date, language, languages, mod97_check, mod97_compute,
    semver_satisfies, subdivision, subdivisions, ulid_from_parts, uuid_v5,
};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn compress_deflate_stored_fixed_and_errors() {
    let stored = [0x01u8, 0x05, 0x00, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
    assert_eq!(deflate_decompress(&stored).expect("ok"), b"hello");

    let multi = [
        0x00u8, 0x02, 0x00, 0xFD, 0xFF, b'a', b'b', 0x01, 0x02, 0x00, 0xFD, 0xFF, b'c', b'd',
    ];
    assert_eq!(deflate_decompress(&multi).expect("ok"), b"abcd");

    let mut mixed: Vec<u8> = (0u16..300)
        .map(|i| u8::try_from(i % 256).expect("byte"))
        .collect();
    mixed.extend_from_slice(&mixed.clone());
    mixed.extend_from_slice(&[0xFEu8; 300]);
    let comp = deflate_compress(&mixed);
    assert_eq!(deflate_decompress(&comp).expect("ok"), mixed);

    for bad in [
        &[0x07u8][..],
        &[],
        &[0x01, 0x05, 0x00, 0x00, 0x00],
        &[0x01, 0x05, 0x00, 0xFA, 0xFF, b'a'],
    ] {
        assert!(deflate_decompress(bad).is_err());
    }
}

#[test]
fn compress_gzip_optional_headers_xxh64_and_zstd_variants() {
    let raw = b"hello gzip flags!";
    let def = deflate_compress(raw);
    let mut gz = vec![0x1f, 0x8b, 0x08, 0x1e, 0, 0, 0, 0, 0, 0xff];
    gz.extend_from_slice(&[0x02, 0x00, b'X', b'Y']);
    gz.extend_from_slice(b"file.txt\0comment\0");
    gz.extend_from_slice(&[0x12, 0x34]);
    gz.extend_from_slice(&def);
    gz.extend_from_slice(&crate::encoding::crc32(raw).to_le_bytes());
    let raw_len = u32::try_from(raw.len()).expect("u32");
    gz.extend_from_slice(&raw_len.to_le_bytes());
    assert_eq!(gzip_decompress(&gz).expect("ok"), raw);

    let mut bad_isize = gzip_compress(b"abc");
    let n = bad_isize.len();
    bad_isize[n - 1] ^= 1;
    for bad in [
        &b"not_gzip_at_all_123456"[..],
        &[
            0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0,
        ],
        &bad_isize,
    ] {
        assert!(gzip_decompress(bad).is_err());
    }

    for (input, want) in [
        (&b""[..], 0xef46_db37_51d8_e999u64),
        (b"a", 0xd24e_c4f1_a98c_6e5b),
        (b"abcd", 0xde03_27b0_d25d_92cc),
        (b"abcdefgh", 0x3ad3_5177_5b46_34b7),
    ] {
        assert_eq!(xxh64(input), want);
    }
    let seq64: Vec<u8> = (0..64u8).collect();
    assert_ne!(xxh64(&seq64), xxh64(&seq64[..63]));

    let mut mix = b"hello".to_vec();
    mix.extend_from_slice(&[b'X'; 16]);
    mix.extend_from_slice(b"world");
    assert_eq!(zstd_decompress(&zstd_compress(&mix)).expect("ok"), mix);

    let f_no_fcs = [
        0x28u8, 0xb5, 0x2f, 0xfd, 0x00, 0x00, 0x19, 0x00, 0x00, b'a', b'b', b'c',
    ];
    let f_fcs1 = [
        0x28u8, 0xb5, 0x2f, 0xfd, 0x20, 0x02, 0x11, 0x00, 0x00, b'x', b'y',
    ];
    assert_eq!(zstd_decompress(&f_no_fcs).expect("ok"), b"abc");
    assert_eq!(zstd_decompress(&f_fcs1).expect("ok"), b"xy");
    for bad in [
        &[0u8, 0, 0, 0, 0][..],
        &[0x28, 0xb5, 0x2f, 0xfd, 0x20],
        &[0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x01, 0x05, 0x00, 0x00],
        &[0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x05, 0x09, 0x00, 0x00, b'a'],
    ] {
        assert!(zstd_decompress(bad).is_err());
    }
}

#[test]
fn iso_ext_durations_dates_and_ids() {
    let d_pos = iso8601_duration_parse("+P1Y2M3W4DT5H6M7S").expect("ok");
    assert!(!d_pos.negative && d_pos.weeks == 3);
    assert_eq!(iso8601_duration_format(&d_pos), "P1Y2M3W4DT5H6M7S");

    let d_neg = iso8601_duration_parse("-PT10S").expect("ok");
    assert!(d_neg.negative && iso8601_duration_format(&d_neg) == "-PT10S");
    assert_eq!(
        iso8601_duration_format(&IsoDuration {
            negative: true,
            ..IsoDuration::default()
        }),
        "PT0S"
    );
    for bad in ["1Y", "P", "P12", "P1T2H", "PT1HT2M", "P1X", "PT1Y"] {
        assert!(iso8601_duration_parse(bad).is_err());
    }

    for (y, m, d, want) in [
        (2000, 12, 31, "2000-366"),
        (1900, 12, 31, "1900-365"),
        (2023, 2, 28, "2023-059"),
    ] {
        assert_eq!(iso8601_ordinal_date(y, m, d).expect("ok"), want);
    }
    for (y, m, d) in [(2023, 2, 29), (2024, 0, 1), (2024, 13, 1), (2024, 4, 31)] {
        assert!(iso8601_ordinal_date(y, m, d).is_err());
    }
    assert_eq!(iso8601_week_date(2019, 12, 30).expect("ok"), "2020-W01-1");
    assert_eq!(iso8601_week_date(2023, 1, 1).expect("ok"), "2022-W52-7");
}

#[test]
fn iso_ext_subdivisions_languages_mod97_and_ids() {
    assert_eq!(subdivision(" de-by ").expect("ok"), "DE-BY");
    for bad in ["US", "U-CA", "12-CA", "US-", "US-ABCD", "US-C!"] {
        assert!(subdivision(bad).is_err());
    }
    assert!(subdivisions("ZZ").is_empty() && language("zzz").is_err() && !languages().is_empty());

    let c = mod97_compute("GB 12 AB").expect("ok");
    assert!(mod97_check(&format!("GB 12 AB {c:02}")));
    assert!(!mod97_check("   ") && !mod97_check("") && mod97_compute("12!34").is_err());

    assert!(uuid_v5("short", "a").is_err());
    assert!(uuid_v5("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz", "a").is_err());
    assert_eq!(ulid_from_parts(0, [0u8; 10]), "00000000000000000000000000");
    assert_eq!(
        ulid_from_parts(0x0000_FFFF_FFFF_FFFF, [0xFFu8; 10]),
        "7ZZZZZZZZZZZZZZZZZZZZZZZZZ"
    );
}

#[test]
fn iso_ext_net_cidr_and_semver_edges() {
    assert!(ip_canonical("not-an-ip").is_err());
    for (cidr, ip, want) in [
        ("0.0.0.0/0", "1.2.3.4", true),
        ("10.0.0.1/32", "10.0.0.1", true),
        ("10.0.0.1/32", "10.0.0.2", false),
        ("::/0", "2001:db8::1", true),
        ("2001:db8::1/128", "2001:db8::1", true),
        ("10.0.0.0/8", "::1", false),
    ] {
        assert_eq!(cidr_contains(cidr, ip).expect("ok"), want);
    }
    for (cidr, ip) in [
        ("10.0.0.0", "10.0.0.1"),
        ("10.0.0.0/33", "10.0.0.1"),
        ("::/129", "::1"),
        ("bad/8", "10.0.0.1"),
        ("10.0.0.0/8", "bad"),
        ("10.0.0.0/xx", "10.0.0.1"),
    ] {
        assert!(cidr_contains(cidr, ip).is_err());
    }

    for (ver, range, want) in [
        ("v1.2.3-rc1+build", "*", true),
        ("1.2.3", "=1.2.3", true),
        ("1.2.3", "<=1.2.3", true),
        ("1.2.4", "<=1.2.3", false),
        ("1.2.4", ">1.2.3", true),
        ("1.2.3", ">1.2.3", false),
        ("0.2.5", "^0.2.3", true),
        ("0.3.0", "^0.2.3", false),
        ("0.0.3", "^0.0.3", true),
        ("0.0.4", "^0.0.3", false),
        ("1.3.0", "~1.2.3", false),
        ("1.0.0", "1", true),
        ("1.2.0", "1.2", true),
    ] {
        assert_eq!(semver_satisfies(ver, range).expect("ok"), want);
    }
    for bad in ["1.2.3.4", "a.2.3", "1.b.3", "1.2.c"] {
        assert!(semver_satisfies(bad, "*").is_err());
    }
}

#[test]
fn cert_full_lifecycle_wildcards_ipv6_and_error_paths() {
    assert!(generate_self_signed("", &[], 10).is_err());
    assert!(generate_self_signed("cn", &[], 0).is_err());
    assert!(create_csr("  ", &[]).is_err());

    let (ca_pem, ca_key) = generate_self_signed("RootCA", &[], 30).expect("ok");
    let ca = parse_pem(&ca_pem).expect("ok");
    assert_eq!(ca, parse_der(&ca.raw_der).expect("ok"));
    let info = inspect(&ca);
    assert_eq!(
        (info.subject_o.as_str(), info.issuer_o.as_str()),
        ("PRPL", "PRPL")
    );
    assert!(!info.serial_hex.is_empty() && fingerprint_sha256(&ca).len() == 64);
    assert!(
        verify_hostname(&ca, "rootca.")
            && !verify_hostname(&ca, "")
            && !verify_hostname(&ca, "other")
    );

    let (csr_pem, _) = create_csr(
        "svc.test",
        &["*.example.com", "127.0.0.1", "2001:db8::1", "*.com"],
    )
    .expect("ok");
    let leaf_pem = sign_csr(&csr_pem, &ca_pem, &ca_key, 10).expect("ok");
    let leaf = parse_pem(&leaf_pem).expect("ok");
    for (host, want) in [
        ("API.EXAMPLE.COM.", true),
        ("127.0.0.1", true),
        ("2001:0db8::1", true),
        ("foo.com", false),
        ("10.0.0.1", false),
    ] {
        assert_eq!(verify_hostname(&leaf, host), want);
    }

    let (csr_nosan, _) = create_csr("plain.test", &[]).expect("ok");
    let leaf_nosan = sign_csr(&csr_nosan, &ca_pem, &ca_key, 5).expect("ok");
    let ln = parse_pem(&leaf_nosan).expect("ok");
    assert!(ln.sans.is_empty() && verify_hostname(&ln, "plain.test"));

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("ok")
        .as_secs()
        .cast_signed();
    assert!(is_valid_at(&leaf, leaf.not_before) && is_valid_at(&leaf, leaf.not_after));
    assert!(!is_valid_at(&leaf, leaf.not_before - 1) && !is_valid_at(&leaf, leaf.not_after + 1));
    check_cert_chain_and_errors(&csr_pem, &ca_pem, &ca_key, &leaf_pem, leaf.not_before, now);
}

fn check_cert_chain_and_errors(
    csr_pem: &str,
    ca_pem: &str,
    ca_key: &str,
    leaf_pem: &str,
    not_before: i64,
    now: i64,
) {
    assert!(verify_chain(leaf_pem, ca_pem, now).is_ok());
    assert!(verify_chain(leaf_pem, ca_pem, not_before - 10).is_err());
    assert!(verify_chain(leaf_pem, leaf_pem, now).is_err());
    assert!(sign_csr(csr_pem, ca_pem, ca_key, 0).is_err());
    assert!(sign_csr(csr_pem, leaf_pem, ca_key, 10).is_err());
    let (_, other_key) = generate_self_signed("Other", &[], 10).expect("ok");
    assert!(sign_csr(csr_pem, ca_pem, &other_key, 10).is_err());
    assert!(parse_pem("not a pem").is_err() && parse_der(&[0x30, 0x00]).is_err());
}
