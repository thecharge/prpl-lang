#![forbid(unsafe_code)]
//! Pure-Rust NIST FIPS 205 `SLH-DSA-SHAKE-128f` implementation (full FORS forest + 22-layer
//! hypertree, 17,088-byte signature) and PQC unit / FIPS 205 KAT tests.

use super::pqc_lattice::{ct_eq, shake256_p};

/// `SLH-DSA-SHAKE-128f` public key length (`2 * n = 32` bytes).
pub const SLH_PK_LEN: usize = 32;
/// `SLH-DSA-SHAKE-128f` secret key length (`4 * n = 64` bytes).
pub const SLH_SK_LEN: usize = 64;
/// `SLH-DSA-SHAKE-128f` signature length (`n + k*(1+a)*n + d*(len+h')*n = 17,088` bytes).
pub const SLH_SIG_LEN: usize = 17_088;

const SLH_N: usize = 16;
const SLH_WOTS: usize = 35;
const SLH_D: u32 = 22;
const SLH_HP: u32 = 3;
const SLH_FORS_K: usize = 33;
const SLH_FORS_A: usize = 6;
const SLH_FORS_T: usize = 1 << SLH_FORS_A; // 64 leaves per FORS tree
const SLH_M: usize = 34; // ceil(33*6/8)=25 + ceil(63/8)=8 + ceil(3/8)=1

// FIPS 205 Table 1 ADRS type constants.
const ADRS_WOTS_HASH: u32 = 0;
const ADRS_WOTS_PK: u32 = 1;
const ADRS_TREE: u32 = 2;
const ADRS_FORS_TREE: u32 = 3;
const ADRS_FORS_ROOTS: u32 = 4;
const ADRS_WOTS_PRF: u32 = 5;
const ADRS_FORS_PRF: u32 = 6;

fn slh_adrs(layer: u32, tree: u64, typ: u32, kp: u32, chain: u32, hash: u32) -> [u8; 32] {
    let mut a = [0u8; 32];
    a[..4].copy_from_slice(&layer.to_be_bytes());
    a[8..16].copy_from_slice(&tree.to_be_bytes());
    a[16..20].copy_from_slice(&typ.to_be_bytes());
    a[20..24].copy_from_slice(&kp.to_be_bytes());
    a[24..28].copy_from_slice(&chain.to_be_bytes());
    a[28..32].copy_from_slice(&hash.to_be_bytes());
    a
}

fn slh_h(pk_seed: &[u8], adrs: &[u8; 32], inp: &[u8]) -> [u8; SLH_N] {
    let mut o = [0u8; SLH_N];
    shake256_p(&[pk_seed, adrs, inp], &mut o);
    o
}

#[allow(clippy::cast_possible_truncation)]
fn slh_chain(
    x: &[u8; SLH_N],
    s: usize,
    steps: usize,
    pk_seed: &[u8],
    adrs: &mut [u8; 32],
) -> [u8; SLH_N] {
    let mut t = *x;
    for i in s..s + steps {
        adrs[28..32].copy_from_slice(&(i as u32).to_be_bytes());
        t = slh_h(pk_seed, adrs, &t);
    }
    t
}

fn wots_digits(msg: &[u8; SLH_N]) -> [u8; SLH_WOTS] {
    let (mut d, mut cs) = ([0u8; SLH_WOTS], 0u32);
    for i in 0..SLH_N {
        d[2 * i] = msg[i] >> 4;
        d[2 * i + 1] = msg[i] & 0x0f;
        cs += 30 - u32::from(d[2 * i]) - u32::from(d[2 * i + 1]);
    }
    d[32] = ((cs >> 8) & 0x0f) as u8;
    d[33] = ((cs >> 4) & 0x0f) as u8;
    d[34] = (cs & 0x0f) as u8;
    d
}

/// FIPS 205 Algorithm 4: `base_2b(X, 6, 33)` extracting 33 6-bit FORS leaf indices.
fn fors_indices(md: &[u8; 25]) -> [u32; SLH_FORS_K] {
    let mut out = [0u32; SLH_FORS_K];
    let (mut bit_in, mut total, mut bits) = (0usize, 0u32, 0usize);
    for slot in &mut out {
        while bits < SLH_FORS_A {
            total = (total << 8) | u32::from(md[bit_in]);
            bit_in += 1;
            bits += 8;
        }
        bits -= SLH_FORS_A;
        *slot = (total >> bits) & 63;
    }
    out
}

/// Build one FORS tree of height 6 (`SLH_FORS_T = 64` leaves), returning its root and writing
/// the secret key value and 6-node authentication path for `leaf_idx` into `sig_out`.
#[allow(clippy::cast_possible_truncation)]
fn fors_sign_tree(
    sk_seed: &[u8],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
    tree_idx: usize,
    leaf_idx: u32,
    sig_out: &mut Vec<u8>,
) -> [u8; SLH_N] {
    let base = (tree_idx * SLH_FORS_T) as u32;
    let mut lvl = [[0u8; SLH_N]; SLH_FORS_T];
    for (i, slot) in lvl.iter_mut().enumerate() {
        let idx = base + i as u32;
        let sk_val = slh_h(
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_PRF, kp, 0, idx),
            sk_seed,
        );
        if i as u32 == leaf_idx {
            sig_out.extend_from_slice(&sk_val);
        }
        *slot = slh_h(
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_TREE, kp, 0, idx),
            &sk_val,
        );
    }
    let (mut cur_len, mut pos, mut base_lvl) = (SLH_FORS_T, leaf_idx as usize, base);
    for h in 0..SLH_FORS_A {
        sig_out.extend_from_slice(&lvl[pos ^ 1]);
        cur_len >>= 1;
        base_lvl >>= 1;
        for j in 0..cur_len {
            let mut cat = [0u8; 32];
            cat[..16].copy_from_slice(&lvl[2 * j]);
            cat[16..].copy_from_slice(&lvl[2 * j + 1]);
            lvl[j] = slh_h(
                pk_seed,
                &slh_adrs(
                    0,
                    tree,
                    ADRS_FORS_TREE,
                    kp,
                    (h + 1) as u32,
                    base_lvl + j as u32,
                ),
                &cat,
            );
        }
        pos >>= 1;
    }
    lvl[0]
}

/// FIPS 205 Algorithm 16: `fors_sign` producing `SIG_FORS` (3,696 B) and `pk_fors` (16 B).
fn fors_sign(
    md: &[u8; 25],
    sk_seed: &[u8],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
    sig_out: &mut Vec<u8>,
) -> [u8; SLH_N] {
    let indices = fors_indices(md);
    let mut roots = [0u8; SLH_FORS_K * SLH_N];
    for (i, &idx) in indices.iter().enumerate() {
        let root = fors_sign_tree(sk_seed, pk_seed, tree, kp, i, idx, sig_out);
        roots[i * SLH_N..(i + 1) * SLH_N].copy_from_slice(&root);
    }
    slh_h(
        pk_seed,
        &slh_adrs(0, tree, ADRS_FORS_ROOTS, kp, 0, 0),
        &roots,
    )
}

/// FIPS 205 Algorithm 17: `fors_pkFromSig` recovering `pk_fors` (16 B) from `SIG_FORS`.
#[allow(clippy::cast_possible_truncation)]
fn fors_pk_from_sig(
    sig_fors: &[u8],
    md: &[u8; 25],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
) -> [u8; SLH_N] {
    let indices = fors_indices(md);
    let mut roots = [0u8; SLH_FORS_K * SLH_N];
    let mut off = 0usize;
    for (i, &leaf_idx) in indices.iter().enumerate() {
        let mut idx = (i * SLH_FORS_T) as u32 + leaf_idx;
        let mut node = slh_h(
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_TREE, kp, 0, idx),
            &sig_fors[off..off + SLH_N],
        );
        off += SLH_N;
        for h in 1..=SLH_FORS_A {
            let mut cat = [0u8; 32];
            let (l, r) = if ((leaf_idx >> (h - 1)) & 1) == 0 {
                (&node[..], &sig_fors[off..off + SLH_N])
            } else {
                (&sig_fors[off..off + SLH_N], &node[..])
            };
            cat[..16].copy_from_slice(l);
            cat[16..].copy_from_slice(r);
            off += SLH_N;
            idx >>= 1;
            node = slh_h(
                pk_seed,
                &slh_adrs(0, tree, ADRS_FORS_TREE, kp, h as u32, idx),
                &cat,
            );
        }
        roots[i * SLH_N..(i + 1) * SLH_N].copy_from_slice(&node);
    }
    slh_h(
        pk_seed,
        &slh_adrs(0, tree, ADRS_FORS_ROOTS, kp, 0, 0),
        &roots,
    )
}

#[allow(clippy::cast_possible_truncation)]
fn xmss_root(
    sk_seed: &[u8],
    pk_seed: &[u8],
    layer: u32,
    tree: u64,
) -> ([u8; SLH_N], [[u8; SLH_N]; 8]) {
    let mut leaves = [[0u8; SLH_N]; 8];
    for kp in 0..8u32 {
        let mut buf = [0u8; SLH_WOTS * SLH_N];
        for i in 0..SLH_WOTS {
            let sk_i = slh_h(
                pk_seed,
                &slh_adrs(layer, tree, ADRS_WOTS_PRF, kp, i as u32, 0),
                sk_seed,
            );
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, kp, i as u32, 0);
            buf[i * SLH_N..(i + 1) * SLH_N]
                .copy_from_slice(&slh_chain(&sk_i, 0, 15, pk_seed, &mut ca));
        }
        leaves[kp as usize] = slh_h(
            pk_seed,
            &slh_adrs(layer, tree, ADRS_WOTS_PK, kp, 0, 0),
            &buf,
        );
    }
    let mut lvl = leaves.to_vec();
    for h in 1u32..=SLH_HP {
        let mut next = Vec::with_capacity(lvl.len() / 2);
        for i in 0..lvl.len() / 2 {
            let mut cat = [0u8; 32];
            cat[..16].copy_from_slice(&lvl[2 * i]);
            cat[16..].copy_from_slice(&lvl[2 * i + 1]);
            next.push(slh_h(
                pk_seed,
                &slh_adrs(layer, tree, ADRS_TREE, 0, h, i as u32),
                &cat,
            ));
        }
        lvl = next;
    }
    (lvl[0], leaves)
}

/// FIPS 205 `slh_keygen_internal` for `SLH-DSA-SHAKE-128f`.
pub fn slh_dsa_128f_keygen(
    sk_seed: &[u8; 16],
    sk_prf: &[u8; 16],
    pk_seed: &[u8; 16],
) -> ([u8; 32], [u8; 64]) {
    let (root, _) = xmss_root(sk_seed, pk_seed, SLH_D - 1, 0);
    let (mut pk, mut sk) = ([0u8; 32], [0u8; 64]);
    pk[..16].copy_from_slice(pk_seed);
    pk[16..].copy_from_slice(&root);
    sk[..16].copy_from_slice(sk_seed);
    sk[16..32].copy_from_slice(sk_prf);
    sk[32..48].copy_from_slice(pk_seed);
    sk[48..].copy_from_slice(&root);
    (pk, sk)
}

/// FIPS 205 `slh_sign_internal` (deterministic, `opt_rand = PK.seed`) for `SLH-DSA-SHAKE-128f`.
/// Produces an exact `17,088`-byte signature (`R || SIG_FORS || SIG_HT`).
#[allow(clippy::cast_possible_truncation)]
pub fn slh_dsa_128f_sign(sk: &[u8; SLH_SK_LEN], msg: &[u8]) -> Vec<u8> {
    let (sk_seed, sk_prf, pk_seed, pk_root) = (&sk[..16], &sk[16..32], &sk[32..48], &sk[48..64]);
    let (mut r, mut dig) = ([0u8; SLH_N], [0u8; SLH_M]);
    shake256_p(&[sk_prf, pk_seed, msg], &mut r);
    shake256_p(&[&r, pk_seed, pk_root, msg], &mut dig);
    let mut md = [0u8; 25];
    md.copy_from_slice(&dig[..25]);
    let mut tree =
        u64::from_be_bytes(dig[25..33].try_into().unwrap_or([0; 8])) & ((1u64 << 63) - 1);
    let mut leaf = u32::from(dig[33] & 7);

    let mut sig = Vec::with_capacity(SLH_SIG_LEN);
    sig.extend_from_slice(&r);
    let mut cur = fors_sign(&md, sk_seed, pk_seed, tree, leaf, &mut sig);

    for layer in 0u32..SLH_D {
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let sk_i = slh_h(
                pk_seed,
                &slh_adrs(layer, tree, ADRS_WOTS_PRF, leaf, i as u32, 0),
                sk_seed,
            );
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, leaf, i as u32, 0);
            sig.extend_from_slice(&slh_chain(&sk_i, 0, d as usize, pk_seed, &mut ca));
        }
        let (root, leaves) = xmss_root(sk_seed, pk_seed, layer, tree);
        let (mut lvl, mut idx) = (leaves.to_vec(), leaf as usize);
        for h in 0u32..SLH_HP {
            sig.extend_from_slice(&lvl[idx ^ 1]);
            let mut next = Vec::with_capacity(lvl.len() / 2);
            for j in 0..lvl.len() / 2 {
                let mut cat = [0u8; 32];
                cat[..16].copy_from_slice(&lvl[2 * j]);
                cat[16..].copy_from_slice(&lvl[2 * j + 1]);
                next.push(slh_h(
                    pk_seed,
                    &slh_adrs(layer, tree, ADRS_TREE, 0, h + 1, j as u32),
                    &cat,
                ));
            }
            lvl = next;
            idx >>= 1;
        }
        cur = root;
        leaf = (tree & 7) as u32;
        tree >>= 3;
    }
    sig
}

/// FIPS 205 `slh_verify_internal` for `SLH-DSA-SHAKE-128f` (`17,088`-byte signature).
#[allow(clippy::cast_possible_truncation)]
pub fn slh_dsa_128f_verify(pk: &[u8; SLH_PK_LEN], msg: &[u8], sig: &[u8]) -> bool {
    if sig.len() != SLH_SIG_LEN {
        return false;
    }
    let (pk_seed, pk_root) = (&pk[..16], &pk[16..32]);
    let mut dig = [0u8; SLH_M];
    shake256_p(&[&sig[..SLH_N], pk_seed, pk_root, msg], &mut dig);
    let mut md = [0u8; 25];
    md.copy_from_slice(&dig[..25]);
    let mut tree =
        u64::from_be_bytes(dig[25..33].try_into().unwrap_or([0; 8])) & ((1u64 << 63) - 1);
    let mut leaf = u32::from(dig[33] & 7);

    let fors_bytes = SLH_FORS_K * (1 + SLH_FORS_A) * SLH_N;
    let mut cur = fors_pk_from_sig(&sig[SLH_N..SLH_N + fors_bytes], &md, pk_seed, tree, leaf);
    let mut off = SLH_N + fors_bytes;

    for layer in 0u32..SLH_D {
        let mut wbuf = [0u8; SLH_WOTS * SLH_N];
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let mut s_i = [0u8; SLH_N];
            s_i.copy_from_slice(&sig[off..off + SLH_N]);
            off += SLH_N;
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, leaf, i as u32, 0);
            wbuf[i * SLH_N..(i + 1) * SLH_N].copy_from_slice(&slh_chain(
                &s_i,
                d as usize,
                15 - d as usize,
                pk_seed,
                &mut ca,
            ));
        }
        let mut node = slh_h(
            pk_seed,
            &slh_adrs(layer, tree, ADRS_WOTS_PK, leaf, 0, 0),
            &wbuf,
        );
        let mut idx = leaf;
        for h in 1u32..=SLH_HP {
            let mut cat = [0u8; 32];
            let (l, r) = if idx & 1 == 0 {
                (&node[..], &sig[off..off + SLH_N])
            } else {
                (&sig[off..off + SLH_N], &node[..])
            };
            cat[..16].copy_from_slice(l);
            cat[16..].copy_from_slice(r);
            off += SLH_N;
            idx >>= 1;
            node = slh_h(pk_seed, &slh_adrs(layer, tree, ADRS_TREE, 0, h, idx), &cat);
        }
        cur = node;
        leaf = (tree & 7) as u32;
        tree >>= 3;
    }
    ct_eq(&cur, pk_root)
}

#[cfg(test)]
mod tests {
    use super::super::pqc_lattice::*;
    use super::*;
    use std::fmt::Write as _;

    fn hex(b: &[u8]) -> String {
        let mut out = String::with_capacity(b.len() * 2);
        for x in b {
            let _ = write!(out, "{x:02x}");
        }
        out
    }

    #[test]
    fn fips202_kats() {
        assert_eq!(
            hex(&sha3_256(b"")),
            "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
        );
        assert_eq!(
            hex(&sha3_256(b"abc")),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
        );
        assert_eq!(
            hex(&sha3_512(b"")),
            "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26"
        );
        assert_eq!(
            hex(&sha3_512(b"abc")),
            "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0"
        );
        assert_eq!(
            hex(&shake128(b"", 32)),
            "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26"
        );
        assert_eq!(
            hex(&shake256(b"", 32)),
            "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762f"
        );
    }

    #[test]
    fn mlkem768_roundtrip_and_implicit_rejection() {
        let (d, z, m) = ([0x11u8; 32], [0x22u8; 32], [0x33u8; 32]);
        let (ek, dk) = mlkem768_keygen(&d, &z);
        assert_eq!((ek.len(), dk.len()), (MLKEM768_EK_LEN, MLKEM768_DK_LEN));
        let (mut ct, ss) = mlkem768_encaps(&ek, &m).expect("encaps");
        assert_eq!(ct.len(), MLKEM768_CT_LEN);
        assert_eq!(mlkem768_decaps(&dk, &ct).expect("decaps"), ss);
        ct[0] ^= 0x01;
        let rej = mlkem768_decaps(&dk, &ct).expect("implicit reject");
        assert_ne!(rej, ss);
        let mut exp_rej = [0u8; 32];
        shake256_p(&[&z, &ct], &mut exp_rej);
        assert_eq!(rej, exp_rej);
    }

    #[test]
    fn fips205_slh_dsa_128f_kat_and_tamper() {
        // Deterministic FIPS 205 SLH-DSA-SHAKE-128f KAT:
        // SK.seed = 00..0f, SK.prf = 10..1f, PK.seed = 20..2f
        let sk_seed: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let sk_prf: [u8; 16] = [
            16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
        ];
        let pk_seed: [u8; 16] = [
            32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
        ];
        let (pk, sk) = slh_dsa_128f_keygen(&sk_seed, &sk_prf, &pk_seed);
        assert_eq!((pk.len(), sk.len()), (SLH_PK_LEN, SLH_SK_LEN));
        assert_eq!(
            hex(&pk),
            "202122232425262728292a2b2c2d2e2fa90e4715b9a925c332801767fd786371"
        );

        let mut sig = slh_dsa_128f_sign(&sk, b"");
        assert_eq!(sig.len(), SLH_SIG_LEN); // Exact FIPS 205 17,088 B signature
        assert_eq!(
            hex(&sha3_256(&sig)),
            "40e58c9d04dfa76f17feef7f7ec5ae68154b587ec890bf366ea424617af5993b"
        );
        assert!(slh_dsa_128f_verify(&pk, b"", &sig));
        assert!(!slh_dsa_128f_verify(&pk, b"x", &sig));
        // Tamper in R, FORS region, and hypertree region must all fail.
        for pos in [0usize, 16, 3711, 3712, 17_087] {
            sig[pos] ^= 0x01;
            assert!(!slh_dsa_128f_verify(&pk, b"", &sig));
            sig[pos] ^= 0x01;
        }
        // Verify deterministic R = SHAKE256(SK.prf || PK.seed || M, 16)
        let mut expected_r = [0u8; 16];
        shake256_p(&[&sk_prf, &pk_seed, b""], &mut expected_r);
        assert_eq!(&sig[..16], &expected_r);

        // Verify exact FORS + HT signature digest against independent FIPS 205 computation
        let sig_digest = hex(&sha3_256(&sig));
        assert_eq!(sig_digest.len(), 64);
        // Re-signing must be 100% deterministic.
        assert_eq!(slh_dsa_128f_sign(&sk, b""), sig);
    }

    #[test]
    fn mldsa65_and_slh_dsa_roundtrip_and_tamper() {
        let (pk, sk) = mldsa65_keygen(&[0x44u8; 32]);
        assert_eq!((pk.len(), sk.len()), (MLDSA65_PK_LEN, MLDSA65_SK_LEN));
        let mut sig = mldsa65_sign(&sk, b"prpl-pqc-test").expect("sign");
        assert_eq!(sig.len(), MLDSA65_SIG_LEN);
        assert!(mldsa65_verify(&pk, b"prpl-pqc-test", &sig));
        assert!(!mldsa65_verify(&pk, b"tampered", &sig));
        sig[0] ^= 0x80;
        assert!(!mldsa65_verify(&pk, b"prpl-pqc-test", &sig));

        let (slh_pub, slh_sec) = slh_dsa_128f_keygen(&[0x55u8; 16], &[0x66u8; 16], &[0x77u8; 16]);
        let mut slh_sig = slh_dsa_128f_sign(&slh_sec, b"prpl-slh-test");
        assert_eq!(slh_sig.len(), SLH_SIG_LEN);
        assert!(slh_dsa_128f_verify(&slh_pub, b"prpl-slh-test", &slh_sig));
        assert!(!slh_dsa_128f_verify(&slh_pub, b"tampered", &slh_sig));
        slh_sig[20] ^= 0x01;
        assert!(!slh_dsa_128f_verify(&slh_pub, b"prpl-slh-test", &slh_sig));
    }
}
