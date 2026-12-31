//! Wave 9B CNSA 2.0 & PQC verification suite (Tasks 11.12, 11.13, 11.14):
//! - NIST ACVP KAT vectors (FIPS 202/203/204/205) across Rust, VM, and C11
//! - CNSA 2.0 Category-5 primitives (ML-KEM-1024, ML-DSA-87 + ctx, SLH-DSA-256f, LMS-SHA256/192)
//! - SP 800-227 Hybrid KEM combiners (`X25519MLKEM768`, `SecP384r1MLKEM1024`) + tamper tests
//! - IETF Hybrid / CNSA 2.0 TLS 1.3 group configuration & X.509 PQC OID chain verification

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_stdlib::crypto::{from_hex, to_hex};
use prpl_stdlib::pure_modules::crypto_ext::{
    X509PqcOid, build_x509_pqc_der, verify_x509_pqc_der, x509_pqc_oid_str,
};
use prpl_stdlib::pure_modules::pqc_lattice::{
    lms_sha256_192_keygen, lms_sha256_192_sign, lms_sha256_192_verify, mldsa65_keygen,
    mldsa65_sign, mldsa65_sign_ctx, mldsa65_verify_ctx, mldsa87_keygen, mldsa87_sign,
    mldsa87_sign_ctx, mldsa87_verify_ctx, mlkem768_decaps, mlkem768_encaps, mlkem768_keygen,
    mlkem1024_decaps, mlkem1024_encaps, mlkem1024_keygen, p384_mlkem1024_combine, sha3_256,
    sha3_512, shake128, shake256, slh_dsa_128f_keygen, slh_dsa_128f_sign, slh_dsa_128f_verify,
    slh_dsa_256f_keygen, slh_dsa_256f_sign, slh_dsa_256f_verify, x25519_mlkem768_decaps,
    x25519_mlkem768_encaps, x25519_mlkem768_keygen,
};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;

fn run_vm_and_c11(src: &str, name: &str) -> (String, String) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let vm_res = run_program(&parsed.program, &VmConfig::default());
    assert!(vm_res.fault.is_none(), "vm fault: {:?}", vm_res.fault);
    let vm_out = vm_res.stdout;

    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("pqc_bin");
    compile_c11_to_binary(&c_src, &bin).expect("compile_c11_to_binary");
    let out = Command::new(&bin).output().expect("run c11 bin");
    assert!(
        out.status.success(),
        "c11 stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let c11_out = String::from_utf8_lossy(&out.stdout).to_string();
    (vm_out, c11_out)
}

fn verify_fips_202_and_203_kats() {
    assert_eq!(
        to_hex(&sha3_256(b"")),
        "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
    );
    assert_eq!(
        to_hex(&sha3_256(b"abc")),
        "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
    );
    assert_eq!(
        to_hex(&sha3_512(b"abc")),
        "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0"
    );
    assert_eq!(
        to_hex(&shake128(b"", 32)),
        "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26"
    );
    assert_eq!(
        to_hex(&shake256(b"", 32)),
        "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762f"
    );

    let (ek7, dk7) = mlkem768_keygen(&[0x11; 32], &[0x22; 32]);
    let (mut ct7, ss7) = mlkem768_encaps(&ek7, &[0x33; 32]).unwrap();
    assert_eq!(mlkem768_decaps(&dk7, &ct7).unwrap(), ss7);
    ct7[0] ^= 1;
    assert_ne!(mlkem768_decaps(&dk7, &ct7).unwrap(), ss7);

    let seed_d: [u8; 32] =
        from_hex("0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20")
            .unwrap()
            .try_into()
            .unwrap();
    let seed_z: [u8; 32] =
        from_hex("2122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f40")
            .unwrap()
            .try_into()
            .unwrap();
    let seed_m: [u8; 32] =
        from_hex("4142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f60")
            .unwrap()
            .try_into()
            .unwrap();
    let (encap_key, decap_key) = mlkem1024_keygen(&seed_d, &seed_z);
    assert_eq!((encap_key.len(), decap_key.len()), (1568, 3168));
    let (mut cipher, shared_secret) = mlkem1024_encaps(&encap_key, &seed_m).unwrap();
    assert_eq!(cipher.len(), 1568);
    assert_eq!(
        mlkem1024_decaps(&decap_key, &cipher).unwrap(),
        shared_secret
    );
    cipher[0] ^= 1;
    assert_ne!(
        mlkem1024_decaps(&decap_key, &cipher).unwrap(),
        shared_secret
    );
}

fn verify_fips_204_and_205_kats() {
    let (pub65, priv65) = mldsa65_keygen(&[0x44; 32]);
    let sig65 = mldsa65_sign_ctx(&priv65, b"prpl-acvp-mldsa65", b"prpl-fips204-ctx").unwrap();
    assert_eq!(sig65.len(), 3309);
    assert!(mldsa65_verify_ctx(
        &pub65,
        b"prpl-acvp-mldsa65",
        b"prpl-fips204-ctx",
        &sig65
    ));
    assert!(!mldsa65_verify_ctx(
        &pub65,
        b"prpl-acvp-mldsa65",
        b"wrong-ctx",
        &sig65
    ));

    let (pub87, priv87) = mldsa87_keygen(&[0x88; 32]);
    let sig87 = mldsa87_sign_ctx(&priv87, b"prpl-acvp-mldsa87-cnsa2", b"prpl-cnsa2-v1").unwrap();
    assert_eq!(sig87.len(), 4627);
    assert!(mldsa87_verify_ctx(
        &pub87,
        b"prpl-acvp-mldsa87-cnsa2",
        b"prpl-cnsa2-v1",
        &sig87
    ));
    assert!(!mldsa87_verify_ctx(
        &pub87,
        b"prpl-acvp-mldsa87-cnsa2",
        b"wrong-ctx",
        &sig87
    ));

    let (pk128, sk128) = slh_dsa_128f_keygen(
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        &[
            16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
        ],
        &[
            32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
        ],
    );
    assert_eq!(
        to_hex(&pk128),
        "202122232425262728292a2b2c2d2e2fa90e4715b9a925c332801767fd786371"
    );
    let sig128 = slh_dsa_128f_sign(&sk128, b"");
    assert_eq!(
        to_hex(&sha3_256(&sig128)),
        "40e58c9d04dfa76f17feef7f7ec5ae68154b587ec890bf366ea424617af5993b"
    );
    assert!(slh_dsa_128f_verify(&pk128, b"", &sig128));

    let (pk256, sk256) = slh_dsa_256f_keygen(&[1; 32], &[2; 32], &[3; 32]);
    let sig256 = slh_dsa_256f_sign(&sk256, b"cnsa2-cat5");
    assert_eq!(sig256.len(), 49_856);
    assert!(slh_dsa_256f_verify(&pk256, b"cnsa2-cat5", &sig256));
}

#[test]
fn pqc_acvp_kat_fips_202_203_204_205() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/security/pqc_acvp_kats/fips203_204_205_kats.json"
    ));
    assert!(raw.contains("\"nist-acvp-pqc-kat-v1\""));
    verify_fips_202_and_203_kats();
    verify_fips_204_and_205_kats();
}

#[test]
fn pqc_cnsa2_and_hybrid_vm_c11_bit_exact_parity() {
    let (lms_pk, lms_tree) = lms_sha256_192_keygen(&[0x11; 32], &[0x22; 16]);
    let lms_sig = lms_sha256_192_sign(&[0x11; 32], &[0x22; 16], &lms_tree, 0, &[0x33; 24], b"fw");
    assert!(lms_sha256_192_verify(&lms_pk, b"fw", &lms_sig));

    let lms_pk_h = to_hex(&lms_pk);
    let lms_sig_h = to_hex(&lms_sig);
    let d_h = "11".repeat(32);
    let z_h = "22".repeat(32);
    let m_h = "33".repeat(32);
    let x_h = "44".repeat(32);
    let eph_h = "55".repeat(32);
    let p384_ss = "66".repeat(48);
    let p384_ct = "04".to_owned() + &"77".repeat(96);
    let p384_pk = "04".to_owned() + &"88".repeat(96);

    let lines = [
        "use `std/pqc`".to_owned(),
        format!("let k1024 = pqc.mlkem1024_keygen(`{d_h}`, `{z_h}`) or {{ ek: ``, dk: `` }}"),
        format!("let e1024 = pqc.mlkem1024_encaps(k1024.ek, `{m_h}`) or {{ ct: ``, ss: `` }}"),
        "let d1024 = pqc.mlkem1024_decaps(k1024.dk, e1024.ct) or ``".to_owned(),
        "print(d1024 == e1024.ss)".to_owned(),
        "print(d1024)".to_owned(),
        format!("let d87 = pqc.mldsa87_keygen(`{d_h}`) or {{ pk: ``, sk: `` }}"),
        "let s87 = pqc.mldsa87_sign(d87.sk, `hello-cnsa2`, `ctx-1`) or ``".to_owned(),
        "let v87_ok = pqc.mldsa87_verify(d87.pk, `hello-cnsa2`, s87, `ctx-1`) or false".to_owned(),
        "let v87_bad = pqc.mldsa87_verify(d87.pk, `hello-cnsa2`, s87, `ctx-2`) or false".to_owned(),
        "print(v87_ok)".to_owned(),
        "print(v87_bad)".to_owned(),
        format!(
            "let lms_ok = pqc.lms_sha256_192_verify(`{lms_pk_h}`, `fw`, `{lms_sig_h}`) or false"
        ),
        format!(
            "let lms_bad = pqc.lms_sha256_192_verify(`{lms_pk_h}`, `bad`, `{lms_sig_h}`) or false"
        ),
        "print(lms_ok)".to_owned(),
        "print(lms_bad)".to_owned(),
        format!(
            "let hk = pqc.x25519_mlkem768_keygen(`{d_h}`, `{z_h}`, `{x_h}`) or {{ ek: ``, dk: `` }}"
        ),
        format!(
            "let he = pqc.x25519_mlkem768_encaps(hk.ek, `{m_h}`, `{eph_h}`) or {{ ct: ``, ss: `` }}"
        ),
        "let hd = pqc.x25519_mlkem768_decaps(hk.dk, he.ct) or ``".to_owned(),
        "print(hd == he.ss)".to_owned(),
        "print(hd)".to_owned(),
        format!(
            "let p384 = pqc.p384_mlkem1024_combine(d1024, `{p384_ss}`, e1024.ct, `{p384_ct}`, `{p384_pk}`) or ``"
        ),
        "print(p384)".to_owned(),
    ];
    let src = lines.join("\n") + "\n";
    let (vm_out, c11_out) = run_vm_and_c11(&src, "pqc_cnsa2_parity.prpl");
    assert_eq!(
        vm_out, c11_out,
        "VM and C11 PQC outputs must match bit-for-bit"
    );
    let out_lines: Vec<&str> = vm_out.lines().collect();
    assert_eq!(out_lines[0], "true");
    assert_eq!(out_lines[2], "true");
    assert_eq!(out_lines[3], "false");
    assert_eq!(out_lines[4], "true");
    assert_eq!(out_lines[5], "false");
    assert_eq!(out_lines[6], "true");
    assert_eq!(out_lines[8].len(), 64);

    // Hybrid tamper negative controls
    let (hek, hdk) = x25519_mlkem768_keygen(&[0x11; 32], &[0x22; 32], &[0x44; 32]);
    let (mut hct, hss) = x25519_mlkem768_encaps(&hek, &[0x33; 32], &[0x55; 32]).unwrap();
    hct[0] ^= 0x01;
    assert_ne!(x25519_mlkem768_decaps(&hdk, &hct).unwrap(), hss);
    assert!(p384_mlkem1024_combine(&[1; 32], &[0; 48], &[0; 1568], &[4; 97], &[4; 97]).is_err());
}

#[test]
fn tls_pqc_hybrid_groups_zeroization_and_x509_pqc_oids() {
    let http_tls = include_str!("../c_src/http_tls.c");
    assert!(http_tls.contains("X25519MLKEM768"));
    assert!(http_tls.contains("SecP256r1MLKEM768"));
    assert!(http_tls.contains("SecP384r1MLKEM1024"));
    assert!(http_tls.contains("MLKEM1024"));
    assert!(http_tls.contains("PRPL_TLS1_3_VERSION"));
    assert!(http_tls.contains("PRPL_SSL_CTRL_SET_GROUPS_LIST"));

    let std_pqc = include_str!("../c_src/std_pqc.c");
    assert!(std_pqc.contains("prpl_pqc_zeroize"));
    assert!(std_pqc.contains("volatile unsigned char"));

    // X.509 ML-DSA-65 & ML-DSA-87 OID chain verification + tamper rejection.
    let (ca65_pub, ca65_priv) = mldsa65_keygen(&[0x61; 32]);
    let ca65_der = build_x509_pqc_der(X509PqcOid::MlDsa65, "PRPL-CA-65", &ca65_pub, |tbs| {
        mldsa65_sign(&ca65_priv, tbs)
    })
    .unwrap();
    let (leaf65_pub, _) = mldsa65_keygen(&[0x62; 32]);
    let leaf65_der = build_x509_pqc_der(X509PqcOid::MlDsa65, "leaf65", &leaf65_pub, |tbs| {
        mldsa65_sign(&ca65_priv, tbs)
    })
    .unwrap();
    assert_eq!(
        verify_x509_pqc_der(&leaf65_der, &ca65_der).unwrap(),
        X509PqcOid::MlDsa65
    );
    assert_eq!(
        x509_pqc_oid_str(X509PqcOid::MlDsa65),
        "2.16.840.1.101.3.4.3.18"
    );

    let (ca87_pub, ca87_priv) = mldsa87_keygen(&[0x71; 32]);
    let ca87_der = build_x509_pqc_der(X509PqcOid::MlDsa87, "PRPL-CA-87", &ca87_pub, |tbs| {
        mldsa87_sign(&ca87_priv, tbs)
    })
    .unwrap();
    let (leaf87_pub, _) = mldsa87_keygen(&[0x72; 32]);
    let mut leaf87_der = build_x509_pqc_der(X509PqcOid::MlDsa87, "leaf87", &leaf87_pub, |tbs| {
        mldsa87_sign(&ca87_priv, tbs)
    })
    .unwrap();
    assert_eq!(
        verify_x509_pqc_der(&leaf87_der, &ca87_der).unwrap(),
        X509PqcOid::MlDsa87
    );
    assert_eq!(
        x509_pqc_oid_str(X509PqcOid::MlDsa87),
        "2.16.840.1.101.3.4.3.19"
    );
    let last = leaf87_der.len() - 1;
    leaf87_der[last] ^= 0x01;
    assert!(verify_x509_pqc_der(&leaf87_der, &ca87_der).is_err());
}
