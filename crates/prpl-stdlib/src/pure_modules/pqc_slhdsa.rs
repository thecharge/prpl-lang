#![forbid(unsafe_code)]
//! Pure-Rust NIST FIPS 205 SLH-DSA-SHAKE-128f implementation and PQC unit tests.

use super::pqc_lattice::{ct_eq, shake256_p};

pub const SLH_PK_LEN: usize = 32;
pub const SLH_SK_LEN: usize = 64;
const SLH_N: usize = 16;
const SLH_WOTS: usize = 35;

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
            let sk_i = slh_h(pk_seed, &slh_adrs(layer, tree, 6, kp, i as u32, 0), sk_seed);
            let mut ca = slh_adrs(layer, tree, 0, kp, i as u32, 0);
            buf[i * SLH_N..(i + 1) * SLH_N]
                .copy_from_slice(&slh_chain(&sk_i, 0, 15, pk_seed, &mut ca));
        }
        leaves[kp as usize] = slh_h(pk_seed, &slh_adrs(layer, tree, 1, kp, 0, 0), &buf);
    }
    let mut lvl = leaves.to_vec();
    for h in 1u32..=3 {
        let mut next = Vec::with_capacity(lvl.len() / 2);
        for i in 0..lvl.len() / 2 {
            let mut cat = [0u8; 32];
            cat[..16].copy_from_slice(&lvl[2 * i]);
            cat[16..].copy_from_slice(&lvl[2 * i + 1]);
            next.push(slh_h(
                pk_seed,
                &slh_adrs(layer, tree, 2, 0, h, i as u32),
                &cat,
            ));
        }
        lvl = next;
    }
    (lvl[0], leaves)
}

pub fn slh_dsa_128f_keygen(
    sk_seed: &[u8; 16],
    sk_prf: &[u8; 16],
    pk_seed: &[u8; 16],
) -> ([u8; 32], [u8; 64]) {
    let (root, _) = xmss_root(sk_seed, pk_seed, 21, 0);
    let (mut pk, mut sk) = ([0u8; 32], [0u8; 64]);
    pk[..16].copy_from_slice(pk_seed);
    pk[16..].copy_from_slice(&root);
    sk[..16].copy_from_slice(sk_seed);
    sk[16..32].copy_from_slice(sk_prf);
    sk[32..48].copy_from_slice(pk_seed);
    sk[48..].copy_from_slice(&root);
    (pk, sk)
}

#[allow(clippy::cast_possible_truncation)]
pub fn slh_dsa_128f_sign(sk: &[u8; SLH_SK_LEN], msg: &[u8]) -> Vec<u8> {
    let (sk_seed, sk_prf, pk_seed, pk_root) = (&sk[..16], &sk[16..32], &sk[32..48], &sk[48..64]);
    let (mut r, mut dig, mut cur) = ([0u8; SLH_N], [0u8; 32], [0u8; SLH_N]);
    shake256_p(&[sk_prf, pk_seed, msg], &mut r);
    shake256_p(&[&r, pk_seed, pk_root, msg], &mut dig);
    cur.copy_from_slice(&dig[..SLH_N]);
    let mut tree =
        u64::from_be_bytes(dig[16..24].try_into().unwrap_or([0; 8])) & ((1u64 << 63) - 1);
    let mut leaf = u32::from(dig[24] & 7);
    let mut sig = Vec::with_capacity(SLH_N + 22 * (SLH_WOTS + 3) * SLH_N);
    sig.extend_from_slice(&r);
    for layer in 0u32..22 {
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let sk_i = slh_h(
                pk_seed,
                &slh_adrs(layer, tree, 6, leaf, i as u32, 0),
                sk_seed,
            );
            let mut ca = slh_adrs(layer, tree, 0, leaf, i as u32, 0);
            sig.extend_from_slice(&slh_chain(&sk_i, 0, d as usize, pk_seed, &mut ca));
        }
        let (root, leaves) = xmss_root(sk_seed, pk_seed, layer, tree);
        let (mut lvl, mut idx) = (leaves.to_vec(), leaf as usize);
        for h in 0u32..3 {
            sig.extend_from_slice(&lvl[idx ^ 1]);
            let mut next = Vec::with_capacity(lvl.len() / 2);
            for j in 0..lvl.len() / 2 {
                let mut cat = [0u8; 32];
                cat[..16].copy_from_slice(&lvl[2 * j]);
                cat[16..].copy_from_slice(&lvl[2 * j + 1]);
                next.push(slh_h(
                    pk_seed,
                    &slh_adrs(layer, tree, 2, 0, h + 1, j as u32),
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

#[allow(clippy::cast_possible_truncation)]
pub fn slh_dsa_128f_verify(pk: &[u8; SLH_PK_LEN], msg: &[u8], sig: &[u8]) -> bool {
    if sig.len() != SLH_N + 22 * (SLH_WOTS + 3) * SLH_N {
        return false;
    }
    let (pk_seed, pk_root) = (&pk[..16], &pk[16..32]);
    let (mut dig, mut cur) = ([0u8; 32], [0u8; SLH_N]);
    shake256_p(&[&sig[..SLH_N], pk_seed, pk_root, msg], &mut dig);
    cur.copy_from_slice(&dig[..SLH_N]);
    let mut tree =
        u64::from_be_bytes(dig[16..24].try_into().unwrap_or([0; 8])) & ((1u64 << 63) - 1);
    let (mut leaf, mut off) = (u32::from(dig[24] & 7), SLH_N);
    for layer in 0u32..22 {
        let mut wbuf = [0u8; SLH_WOTS * SLH_N];
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let mut s_i = [0u8; SLH_N];
            s_i.copy_from_slice(&sig[off..off + SLH_N]);
            off += SLH_N;
            let mut ca = slh_adrs(layer, tree, 0, leaf, i as u32, 0);
            wbuf[i * SLH_N..(i + 1) * SLH_N].copy_from_slice(&slh_chain(
                &s_i,
                d as usize,
                15 - d as usize,
                pk_seed,
                &mut ca,
            ));
        }
        let mut node = slh_h(pk_seed, &slh_adrs(layer, tree, 1, leaf, 0, 0), &wbuf);
        let mut idx = leaf;
        for h in 1u32..=3 {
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
            node = slh_h(pk_seed, &slh_adrs(layer, tree, 2, 0, h, idx), &cat);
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
        assert!(slh_dsa_128f_verify(&slh_pub, b"prpl-slh-test", &slh_sig));
        assert!(!slh_dsa_128f_verify(&slh_pub, b"tampered", &slh_sig));
        slh_sig[20] ^= 0x01;
        assert!(!slh_dsa_128f_verify(&slh_pub, b"prpl-slh-test", &slh_sig));
    }
}
