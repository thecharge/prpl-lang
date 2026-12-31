#![forbid(unsafe_code)]
#![allow(clippy::cast_possible_truncation, clippy::many_single_char_names)]
//! Pure-Rust NIST FIPS 205 `SLH-DSA-SHAKE-128f` & `SLH-DSA-SHAKE-256f` (CNSA 2.0 Cat-5)
//! and NIST SP 800-208 single-tree `LMS-SHA256/192` signature verification.

use crate::crypto::sha256_bytes;

/// Zeroize a secret byte slice with an optimization barrier.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    let _ = std::hint::black_box(buf);
}

/// Zeroize a secret `u16` polynomial slice with an optimization barrier.
pub fn zeroize_u16(buf: &mut [u16]) {
    for c in buf.iter_mut() {
        *c = 0;
    }
    let _ = std::hint::black_box(buf);
}

/// Zeroize a secret `i32` polynomial slice with an optimization barrier.
pub fn zeroize_i32(buf: &mut [i32]) {
    for c in buf.iter_mut() {
        *c = 0;
    }
    let _ = std::hint::black_box(buf);
}

/// Constant-time equality over byte slices.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (&x, &y)| acc | (x ^ y)) == 0
}

// ── FIPS 202: Keccak-f[1600], SHA3-256, SHA3-512, SHAKE128, SHAKE256 ───────

const K_RC: [u64; 24] = [
    1,
    0x8082,
    0x8000_0000_0000_808a,
    0x8000_0000_8000_8000,
    0x808b,
    0x8000_0001,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8009,
    0x8a,
    0x88,
    0x8000_8009,
    0x8000_000a,
    0x8000_808b,
    0x8000_0000_0000_008b,
    0x8000_0000_0000_8089,
    0x8000_0000_0000_8003,
    0x8000_0000_0000_8002,
    0x8000_0000_0000_0080,
    0x800a,
    0x8000_0000_8000_000a,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8080,
    0x8000_0001,
    0x8000_0000_8000_8008,
];
const K_RHO: [u32; 24] = [
    1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 2, 14, 27, 41, 56, 8, 25, 43, 62, 18, 39, 61, 20, 44,
];
const K_PI: [usize; 24] = [
    10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1,
];

fn keccak_f1600(s: &mut [u64; 25]) {
    for &rc in &K_RC {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = s[x] ^ s[x + 5] ^ s[x + 10] ^ s[x + 15] ^ s[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                s[x + 5 * y] ^= d;
            }
        }
        let mut cur = s[1];
        for i in 0..24 {
            let (j, tmp) = (K_PI[i], s[K_PI[i]]);
            s[j] = cur.rotate_left(K_RHO[i]);
            cur = tmp;
        }
        for y in 0..5 {
            let b = [
                s[5 * y],
                s[5 * y + 1],
                s[5 * y + 2],
                s[5 * y + 3],
                s[5 * y + 4],
            ];
            for x in 0..5 {
                s[5 * y + x] = b[x] ^ ((!b[(x + 1) % 5]) & b[(x + 2) % 5]);
            }
        }
        s[0] ^= rc;
    }
}

fn xor_block(s: &mut [u64; 25], blk: &[u8]) {
    for (i, ch) in blk.chunks(8).enumerate() {
        let mut w = [0u8; 8];
        w[..ch.len()].copy_from_slice(ch);
        s[i] ^= u64::from_le_bytes(w);
    }
}

pub(super) fn keccak_sponge(rate: usize, ds: u8, parts: &[&[u8]], out: &mut [u8]) {
    let (mut s, mut buf, mut pos) = ([0u64; 25], [0u8; 200], 0usize);
    for &p in parts {
        for &b in p {
            buf[pos] = b;
            pos += 1;
            if pos == rate {
                xor_block(&mut s, &buf[..rate]);
                keccak_f1600(&mut s);
                pos = 0;
            }
        }
    }
    buf[pos..rate].fill(0);
    buf[pos] = ds;
    buf[rate - 1] |= 0x80;
    xor_block(&mut s, &buf[..rate]);
    let mut off = 0usize;
    while off < out.len() {
        keccak_f1600(&mut s);
        let take = (out.len() - off).min(rate);
        for i in 0..take {
            out[off + i] = ((s[i / 8] >> (8 * (i % 8))) & 0xff) as u8;
        }
        off += take;
    }
    zeroize_bytes(&mut buf);
    s.fill(0);
    let _ = std::hint::black_box(&s);
}

pub fn sha3_256(data: &[u8]) -> [u8; 32] {
    let mut o = [0u8; 32];
    keccak_sponge(136, 0x06, &[data], &mut o);
    o
}
pub fn sha3_512(data: &[u8]) -> [u8; 64] {
    let mut o = [0u8; 64];
    keccak_sponge(72, 0x06, &[data], &mut o);
    o
}
pub fn shake128(data: &[u8], n: usize) -> Vec<u8> {
    let mut o = vec![0u8; n];
    keccak_sponge(168, 0x1f, &[data], &mut o);
    o
}
pub fn shake256(data: &[u8], n: usize) -> Vec<u8> {
    let mut o = vec![0u8; n];
    keccak_sponge(136, 0x1f, &[data], &mut o);
    o
}
pub(super) fn shake256_p(parts: &[&[u8]], out: &mut [u8]) {
    keccak_sponge(136, 0x1f, parts, out);
}
pub(super) fn sha3_256_p(parts: &[&[u8]]) -> [u8; 32] {
    let mut o = [0u8; 32];
    keccak_sponge(136, 0x06, parts, &mut o);
    o
}
pub(super) fn sha3_512_p(parts: &[&[u8]]) -> [u8; 64] {
    let mut o = [0u8; 64];
    keccak_sponge(72, 0x06, parts, &mut o);
    o
}

pub(super) fn bitrev(mut x: usize, bits: usize) -> usize {
    let mut r = 0usize;
    for _ in 0..bits {
        r = (r << 1) | (x & 1);
        x >>= 1;
    }
    r
}

pub(super) fn pow_mod(mut b: u64, mut e: usize, m: u64) -> u64 {
    let mut a = 1u64;
    while e > 0 {
        if e & 1 == 1 {
            a = (a * b) % m;
        }
        b = (b * b) % m;
        e >>= 1;
    }
    a
}

pub(super) fn pack_bits(vals: &[u32], bits: usize, out: &mut Vec<u8>) {
    let (mut acc, mut nb) = (0u64, 0usize);
    for &v in vals {
        acc |= u64::from(v) << nb;
        nb += bits;
        while nb >= 8 {
            out.push((acc & 0xff) as u8);
            acc >>= 8;
            nb -= 8;
        }
    }
}

pub(super) fn unpack_bits(b: &[u8], count: usize, bits: usize) -> Vec<u32> {
    let (mut out, mut acc, mut nb, mut pos) = (Vec::with_capacity(count), 0u64, 0usize, 0usize);
    let mask = (1u64 << bits) - 1;
    for _ in 0..count {
        while nb < bits {
            acc |= u64::from(b[pos]) << nb;
            pos += 1;
            nb += 8;
        }
        out.push((acc & mask) as u32);
        acc >>= bits;
        nb -= bits;
    }
    out
}

/// `SLH-DSA-SHAKE-128f` key and signature byte lengths.
pub const SLH_PK_LEN: usize = 32;
pub const SLH_SK_LEN: usize = 64;
pub const SLH_SIG_LEN: usize = 17_088;

/// `SLH-DSA-SHAKE-256f` (CNSA 2.0 Category-5) key and signature byte lengths.
pub const SLH256F_PK_LEN: usize = 64;
pub const SLH256F_SK_LEN: usize = 128;
pub const SLH256F_SIG_LEN: usize = 49_856;

const ADRS_WOTS_HASH: u32 = 0;
const ADRS_WOTS_PK: u32 = 1;
const ADRS_TREE: u32 = 2;
const ADRS_FORS_TREE: u32 = 3;
const ADRS_FORS_ROOTS: u32 = 4;
const ADRS_WOTS_PRF: u32 = 5;
const ADRS_FORS_PRF: u32 = 6;

#[derive(Clone, Copy)]
struct SlhParams {
    n: usize,
    wots_len: usize,
    d: u32,
    hp: u32,
    fors_k: usize,
    fors_a: usize,
    m_len: usize,
    md_len: usize,
    tree_mask: u64,
    sig_len: usize,
}

const SLH_128F: SlhParams = SlhParams {
    n: 16,
    wots_len: 35,
    d: 22,
    hp: 3,
    fors_k: 33,
    fors_a: 6,
    m_len: 34,
    md_len: 25,
    tree_mask: (1u64 << 63) - 1,
    sig_len: SLH_SIG_LEN,
};

const SLH_256F: SlhParams = SlhParams {
    n: 32,
    wots_len: 67,
    d: 17,
    hp: 4,
    fors_k: 35,
    fors_a: 9,
    m_len: 49,
    md_len: 40,
    tree_mask: u64::MAX,
    sig_len: SLH256F_SIG_LEN,
};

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

fn slh_h(n: usize, pk_seed: &[u8], adrs: &[u8; 32], inp: &[u8]) -> Vec<u8> {
    let mut o = vec![0u8; n];
    shake256_p(&[pk_seed, adrs, inp], &mut o);
    o
}

fn slh_chain(x: &[u8], s: usize, steps: usize, pk_seed: &[u8], adrs: &mut [u8; 32]) -> Vec<u8> {
    let mut t = x.to_vec();
    for i in s..s + steps {
        adrs[28..32].copy_from_slice(&(i as u32).to_be_bytes());
        t = slh_h(x.len(), pk_seed, adrs, &t);
    }
    t
}

fn wots_digits(msg: &[u8]) -> Vec<u8> {
    let n = msg.len();
    let mut d = vec![0u8; 2 * n + 3];
    let mut cs = 0u32;
    for i in 0..n {
        d[2 * i] = msg[i] >> 4;
        d[2 * i + 1] = msg[i] & 0x0f;
        cs += 30 - u32::from(d[2 * i]) - u32::from(d[2 * i + 1]);
    }
    d[2 * n] = ((cs >> 8) & 0x0f) as u8;
    d[2 * n + 1] = ((cs >> 4) & 0x0f) as u8;
    d[2 * n + 2] = (cs & 0x0f) as u8;
    d
}

fn fors_indices(p: SlhParams, md: &[u8]) -> Vec<u32> {
    let mut out = vec![0u32; p.fors_k];
    let mask = (1u32 << p.fors_a) - 1;
    let (mut bit_in, mut total, mut bits) = (0usize, 0u32, 0usize);
    for slot in &mut out {
        while bits < p.fors_a {
            total = (total << 8) | u32::from(md[bit_in]);
            bit_in += 1;
            bits += 8;
        }
        bits -= p.fors_a;
        *slot = (total >> bits) & mask;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn fors_sign_tree(
    p: SlhParams,
    sk_seed: &[u8],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
    tree_idx: usize,
    leaf_idx: u32,
    sig_out: &mut Vec<u8>,
) -> Vec<u8> {
    let t_leaves = 1usize << p.fors_a;
    let base = (tree_idx * t_leaves) as u32;
    let mut lvl = vec![vec![0u8; p.n]; t_leaves];
    for (i, slot) in lvl.iter_mut().enumerate() {
        let idx = base + i as u32;
        let mut sk_val = slh_h(
            p.n,
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_PRF, kp, 0, idx),
            sk_seed,
        );
        if i as u32 == leaf_idx {
            sig_out.extend_from_slice(&sk_val);
        }
        *slot = slh_h(
            p.n,
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_TREE, kp, 0, idx),
            &sk_val,
        );
        zeroize_bytes(&mut sk_val);
    }
    let (mut cur_len, mut pos, mut base_lvl) = (t_leaves, leaf_idx as usize, base);
    let mut cat = vec![0u8; 2 * p.n];
    for h in 0..p.fors_a {
        sig_out.extend_from_slice(&lvl[pos ^ 1]);
        cur_len >>= 1;
        base_lvl >>= 1;
        for j in 0..cur_len {
            cat[..p.n].copy_from_slice(&lvl[2 * j]);
            cat[p.n..].copy_from_slice(&lvl[2 * j + 1]);
            lvl[j] = slh_h(
                p.n,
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
    lvl[0].clone()
}

fn fors_sign(
    p: SlhParams,
    md: &[u8],
    sk_seed: &[u8],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
    sig_out: &mut Vec<u8>,
) -> Vec<u8> {
    let indices = fors_indices(p, md);
    let mut roots = vec![0u8; p.fors_k * p.n];
    for (i, &idx) in indices.iter().enumerate() {
        let root = fors_sign_tree(p, sk_seed, pk_seed, tree, kp, i, idx, sig_out);
        roots[i * p.n..(i + 1) * p.n].copy_from_slice(&root);
    }
    slh_h(
        p.n,
        pk_seed,
        &slh_adrs(0, tree, ADRS_FORS_ROOTS, kp, 0, 0),
        &roots,
    )
}

fn fors_pk_from_sig(
    p: SlhParams,
    sig_fors: &[u8],
    md: &[u8],
    pk_seed: &[u8],
    tree: u64,
    kp: u32,
) -> Vec<u8> {
    let t_leaves = 1usize << p.fors_a;
    let indices = fors_indices(p, md);
    let mut roots = vec![0u8; p.fors_k * p.n];
    let mut cat = vec![0u8; 2 * p.n];
    let mut off = 0usize;
    for (i, &leaf_idx) in indices.iter().enumerate() {
        let mut idx = (i * t_leaves) as u32 + leaf_idx;
        let mut node = slh_h(
            p.n,
            pk_seed,
            &slh_adrs(0, tree, ADRS_FORS_TREE, kp, 0, idx),
            &sig_fors[off..off + p.n],
        );
        off += p.n;
        for h in 1..=p.fors_a {
            let (l, r) = if ((leaf_idx >> (h - 1)) & 1) == 0 {
                (&node[..], &sig_fors[off..off + p.n])
            } else {
                (&sig_fors[off..off + p.n], &node[..])
            };
            cat[..p.n].copy_from_slice(l);
            cat[p.n..].copy_from_slice(r);
            off += p.n;
            idx >>= 1;
            node = slh_h(
                p.n,
                pk_seed,
                &slh_adrs(0, tree, ADRS_FORS_TREE, kp, h as u32, idx),
                &cat,
            );
        }
        roots[i * p.n..(i + 1) * p.n].copy_from_slice(&node);
    }
    slh_h(
        p.n,
        pk_seed,
        &slh_adrs(0, tree, ADRS_FORS_ROOTS, kp, 0, 0),
        &roots,
    )
}

fn xmss_root(
    p: SlhParams,
    sk_seed: &[u8],
    pk_seed: &[u8],
    layer: u32,
    tree: u64,
) -> (Vec<u8>, Vec<Vec<u8>>) {
    let n_leaves = 1usize << p.hp;
    let mut leaves = vec![vec![0u8; p.n]; n_leaves];
    let mut buf = vec![0u8; p.wots_len * p.n];
    for kp in 0..n_leaves as u32 {
        for i in 0..p.wots_len {
            let mut sk_i = slh_h(
                p.n,
                pk_seed,
                &slh_adrs(layer, tree, ADRS_WOTS_PRF, kp, i as u32, 0),
                sk_seed,
            );
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, kp, i as u32, 0);
            let pk_i = slh_chain(&sk_i, 0, 15, pk_seed, &mut ca);
            buf[i * p.n..(i + 1) * p.n].copy_from_slice(&pk_i);
            zeroize_bytes(&mut sk_i);
        }
        leaves[kp as usize] = slh_h(
            p.n,
            pk_seed,
            &slh_adrs(layer, tree, ADRS_WOTS_PK, kp, 0, 0),
            &buf,
        );
    }
    let mut lvl = leaves.clone();
    let mut cat = vec![0u8; 2 * p.n];
    for h in 1u32..=p.hp {
        let mut next = Vec::with_capacity(lvl.len() / 2);
        for i in 0..lvl.len() / 2 {
            cat[..p.n].copy_from_slice(&lvl[2 * i]);
            cat[p.n..].copy_from_slice(&lvl[2 * i + 1]);
            next.push(slh_h(
                p.n,
                pk_seed,
                &slh_adrs(layer, tree, ADRS_TREE, 0, h, i as u32),
                &cat,
            ));
        }
        lvl = next;
    }
    (lvl[0].clone(), leaves)
}

fn slh_keygen_p(p: SlhParams, sk_seed: &[u8], sk_prf: &[u8], pk_seed: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (root, _) = xmss_root(p, sk_seed, pk_seed, p.d - 1, 0);
    let mut pk = Vec::with_capacity(2 * p.n);
    pk.extend_from_slice(pk_seed);
    pk.extend_from_slice(&root);
    let mut sk = Vec::with_capacity(4 * p.n);
    sk.extend_from_slice(sk_seed);
    sk.extend_from_slice(sk_prf);
    sk.extend_from_slice(pk_seed);
    sk.extend_from_slice(&root);
    (pk, sk)
}

fn slh_sign_p(p: SlhParams, sk: &[u8], msg: &[u8]) -> Vec<u8> {
    let (sk_seed, sk_prf, pk_seed, pk_root) = (
        &sk[..p.n],
        &sk[p.n..2 * p.n],
        &sk[2 * p.n..3 * p.n],
        &sk[3 * p.n..4 * p.n],
    );
    let (mut r, mut dig) = (vec![0u8; p.n], vec![0u8; p.m_len]);
    shake256_p(&[sk_prf, pk_seed, msg], &mut r);
    shake256_p(&[&r, pk_seed, pk_root, msg], &mut dig);
    let md = &dig[..p.md_len];
    let mut tree =
        u64::from_be_bytes(dig[p.md_len..p.md_len + 8].try_into().unwrap_or([0; 8])) & p.tree_mask;
    let leaf_mask = (1u32 << p.hp) - 1;
    let mut leaf = u32::from(dig[p.md_len + 8]) & leaf_mask;

    let mut sig = Vec::with_capacity(p.sig_len);
    sig.extend_from_slice(&r);
    let mut cur = fors_sign(p, md, sk_seed, pk_seed, tree, leaf, &mut sig);
    let mut cat = vec![0u8; 2 * p.n];

    for layer in 0u32..p.d {
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let mut sk_i = slh_h(
                p.n,
                pk_seed,
                &slh_adrs(layer, tree, ADRS_WOTS_PRF, leaf, i as u32, 0),
                sk_seed,
            );
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, leaf, i as u32, 0);
            sig.extend_from_slice(&slh_chain(&sk_i, 0, d as usize, pk_seed, &mut ca));
            zeroize_bytes(&mut sk_i);
        }
        let (root, leaves) = xmss_root(p, sk_seed, pk_seed, layer, tree);
        let (mut lvl, mut idx) = (leaves, leaf as usize);
        for h in 0u32..p.hp {
            sig.extend_from_slice(&lvl[idx ^ 1]);
            let mut next = Vec::with_capacity(lvl.len() / 2);
            for j in 0..lvl.len() / 2 {
                cat[..p.n].copy_from_slice(&lvl[2 * j]);
                cat[p.n..].copy_from_slice(&lvl[2 * j + 1]);
                next.push(slh_h(
                    p.n,
                    pk_seed,
                    &slh_adrs(layer, tree, ADRS_TREE, 0, h + 1, j as u32),
                    &cat,
                ));
            }
            lvl = next;
            idx >>= 1;
        }
        cur = root;
        leaf = (tree as u32) & leaf_mask;
        tree >>= p.hp;
    }
    sig
}

fn slh_verify_p(p: SlhParams, pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    if pk.len() != 2 * p.n || sig.len() != p.sig_len {
        return false;
    }
    let (pk_seed, pk_root) = (&pk[..p.n], &pk[p.n..2 * p.n]);
    let mut dig = vec![0u8; p.m_len];
    shake256_p(&[&sig[..p.n], pk_seed, pk_root, msg], &mut dig);
    let md = &dig[..p.md_len];
    let mut tree =
        u64::from_be_bytes(dig[p.md_len..p.md_len + 8].try_into().unwrap_or([0; 8])) & p.tree_mask;
    let leaf_mask = (1u32 << p.hp) - 1;
    let mut leaf = u32::from(dig[p.md_len + 8]) & leaf_mask;

    let fors_bytes = p.fors_k * (1 + p.fors_a) * p.n;
    let mut cur = fors_pk_from_sig(p, &sig[p.n..p.n + fors_bytes], md, pk_seed, tree, leaf);
    let mut off = p.n + fors_bytes;
    let mut wbuf = vec![0u8; p.wots_len * p.n];
    let mut cat = vec![0u8; 2 * p.n];

    for layer in 0u32..p.d {
        for (i, &d) in wots_digits(&cur).iter().enumerate() {
            let s_i = &sig[off..off + p.n];
            off += p.n;
            let mut ca = slh_adrs(layer, tree, ADRS_WOTS_HASH, leaf, i as u32, 0);
            let end_i = slh_chain(s_i, d as usize, 15 - d as usize, pk_seed, &mut ca);
            wbuf[i * p.n..(i + 1) * p.n].copy_from_slice(&end_i);
        }
        let mut node = slh_h(
            p.n,
            pk_seed,
            &slh_adrs(layer, tree, ADRS_WOTS_PK, leaf, 0, 0),
            &wbuf,
        );
        let mut idx = leaf;
        for h in 1u32..=p.hp {
            let (l, r) = if idx & 1 == 0 {
                (&node[..], &sig[off..off + p.n])
            } else {
                (&sig[off..off + p.n], &node[..])
            };
            cat[..p.n].copy_from_slice(l);
            cat[p.n..].copy_from_slice(r);
            off += p.n;
            idx >>= 1;
            node = slh_h(
                p.n,
                pk_seed,
                &slh_adrs(layer, tree, ADRS_TREE, 0, h, idx),
                &cat,
            );
        }
        cur = node;
        leaf = (tree as u32) & leaf_mask;
        tree >>= p.hp;
    }
    ct_eq(&cur, pk_root)
}

/// FIPS 205 `slh_keygen_internal` for `SLH-DSA-SHAKE-128f`.
pub fn slh_dsa_128f_keygen(
    sk_seed: &[u8; 16],
    sk_prf: &[u8; 16],
    pk_seed: &[u8; 16],
) -> ([u8; 32], [u8; 64]) {
    let (pk_v, sk_v) = slh_keygen_p(SLH_128F, sk_seed, sk_prf, pk_seed);
    let (mut pk, mut sk) = ([0u8; 32], [0u8; 64]);
    pk.copy_from_slice(&pk_v);
    sk.copy_from_slice(&sk_v);
    (pk, sk)
}

/// FIPS 205 `slh_sign_internal` for `SLH-DSA-SHAKE-128f`.
pub fn slh_dsa_128f_sign(sk: &[u8; SLH_SK_LEN], msg: &[u8]) -> Vec<u8> {
    slh_sign_p(SLH_128F, sk, msg)
}

/// FIPS 205 `slh_verify_internal` for `SLH-DSA-SHAKE-128f`.
pub fn slh_dsa_128f_verify(pk: &[u8; SLH_PK_LEN], msg: &[u8], sig: &[u8]) -> bool {
    slh_verify_p(SLH_128F, pk, msg, sig)
}

/// FIPS 205 `slh_keygen_internal` for `SLH-DSA-SHAKE-256f` (CNSA 2.0 Category-5).
pub fn slh_dsa_256f_keygen(
    sk_seed: &[u8; 32],
    sk_prf: &[u8; 32],
    pk_seed: &[u8; 32],
) -> ([u8; SLH256F_PK_LEN], [u8; SLH256F_SK_LEN]) {
    let (pk_v, sk_v) = slh_keygen_p(SLH_256F, sk_seed, sk_prf, pk_seed);
    let (mut pk, mut sk) = ([0u8; SLH256F_PK_LEN], [0u8; SLH256F_SK_LEN]);
    pk.copy_from_slice(&pk_v);
    sk.copy_from_slice(&sk_v);
    (pk, sk)
}

/// FIPS 205 `slh_sign_internal` for `SLH-DSA-SHAKE-256f` (CNSA 2.0 Category-5).
pub fn slh_dsa_256f_sign(sk: &[u8; SLH256F_SK_LEN], msg: &[u8]) -> Vec<u8> {
    slh_sign_p(SLH_256F, sk, msg)
}

/// FIPS 205 `slh_verify_internal` for `SLH-DSA-SHAKE-256f` (CNSA 2.0 Category-5).
pub fn slh_dsa_256f_verify(pk: &[u8; SLH256F_PK_LEN], msg: &[u8], sig: &[u8]) -> bool {
    slh_verify_p(SLH_256F, pk, msg, sig)
}

// ── NIST SP 800-208: Single-Tree LMS-SHA256/192 (RFC 8554) ─────────────────

pub const LMS_SHA256_M24_H5: u32 = 0x0000_000a;
pub const LMOTS_SHA256_N24_W4: u32 = 0x0000_0007;
pub const LMOTS_SHA256_N24_W8: u32 = 0x0000_0008;

const LMS_N: usize = 24;
const D_PBLC: [u8; 2] = [0x80, 0x80];
const D_MESG: [u8; 2] = [0x81, 0x81];
const D_LEAF: [u8; 2] = [0x82, 0x82];
const D_INTR: [u8; 2] = [0x83, 0x83];

fn lms_h24(parts: &[&[u8]]) -> [u8; LMS_N] {
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut buf = Vec::with_capacity(total);
    for p in parts {
        buf.extend_from_slice(p);
    }
    let full = sha256_bytes(&buf);
    let mut out = [0u8; LMS_N];
    out.copy_from_slice(&full[..LMS_N]);
    out
}

fn lms_height(lms_type: u32) -> Option<usize> {
    match lms_type {
        0x0000_000a => Some(5),
        0x0000_000b => Some(10),
        0x0000_000c => Some(15),
        0x0000_000d => Some(20),
        0x0000_000e => Some(25),
        _ => None,
    }
}

fn lmots_params(lmots_type: u32) -> Option<(usize, usize, usize, usize)> {
    // Returns (w, u, p, ls) for N=24 (192-bit)
    match lmots_type {
        0x0000_0005 => Some((1, 192, 200, 7)),
        0x0000_0006 => Some((2, 96, 101, 6)),
        0x0000_0007 => Some((4, 48, 51, 4)),
        0x0000_0008 => Some((8, 24, 26, 0)),
        _ => None,
    }
}

fn lms_coef(s: &[u8], i: usize, w: usize) -> u8 {
    let per_byte = 8 / w;
    let byte = s[i / per_byte];
    let shift = 8 - w * ((i % per_byte) + 1);
    (byte >> shift) & ((1u8 << w) - 1)
}

fn lms_checksum(q: &[u8; LMS_N], w: usize, u: usize, ls: usize) -> u16 {
    let max_d = (1u16 << w) - 1;
    let mut sum = 0u16;
    for i in 0..u {
        sum = sum.wrapping_add(max_d - u16::from(lms_coef(q, i, w)));
    }
    sum << ls
}

/// Verify a NIST SP 800-208 single-tree `LMS-SHA256/192` signature.
/// Public key (48 B): `u32be(lms_type) || u32be(lmots_type) || I[16] || T1[24]`.
pub fn lms_sha256_192_verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    if pk.len() != 48 || sig.len() < 12 + LMS_N {
        return false;
    }
    let pk_lms = u32::from_be_bytes([pk[0], pk[1], pk[2], pk[3]]);
    let pk_ots = u32::from_be_bytes([pk[4], pk[5], pk[6], pk[7]]);
    let id = &pk[8..24];
    let root_expected = &pk[24..48];
    let (Some(h), Some((w, u, p, ls))) = (lms_height(pk_lms), lmots_params(pk_ots)) else {
        return false;
    };
    let expected_sig_len = 4 + 4 + LMS_N + p * LMS_N + 4 + h * LMS_N;
    if sig.len() != expected_sig_len {
        return false;
    }
    let q = u32::from_be_bytes([sig[0], sig[1], sig[2], sig[3]]);
    let sig_ots = u32::from_be_bytes([sig[4], sig[5], sig[6], sig[7]]);
    let sig_lms_off = 8 + LMS_N + p * LMS_N;
    let sig_lms = u32::from_be_bytes([
        sig[sig_lms_off],
        sig[sig_lms_off + 1],
        sig[sig_lms_off + 2],
        sig[sig_lms_off + 3],
    ]);
    if sig_ots != pk_ots || sig_lms != pk_lms || u64::from(q) >= (1u64 << h) {
        return false;
    }
    let q_be = q.to_be_bytes();
    let c_rand = &sig[8..8 + LMS_N];
    let q_hash = lms_h24(&[id, &q_be, &D_MESG, c_rand, msg]);
    let cksm = lms_checksum(&q_hash, w, u, ls).to_be_bytes();
    let mut q_full = [0u8; LMS_N + 2];
    q_full[..LMS_N].copy_from_slice(&q_hash);
    q_full[LMS_N..].copy_from_slice(&cksm);
    let max_step = (1u8 << w) - 1;
    let mut kc_in = Vec::with_capacity(16 + 4 + 2 + p * LMS_N);
    kc_in.extend_from_slice(id);
    kc_in.extend_from_slice(&q_be);
    kc_in.extend_from_slice(&D_PBLC);
    for i in 0..p {
        let off = 8 + LMS_N + i * LMS_N;
        let mut tmp = [0u8; LMS_N];
        tmp.copy_from_slice(&sig[off..off + LMS_N]);
        let a = lms_coef(&q_full, i, w);
        let i_be = (i as u16).to_be_bytes();
        for j in a..max_step {
            tmp = lms_h24(&[id, &q_be, &i_be, &[j], &tmp]);
        }
        kc_in.extend_from_slice(&tmp);
    }
    let kc = lms_h24(&[&kc_in]);
    let mut node_num = (1u32 << h) + q;
    let mut node = lms_h24(&[id, &node_num.to_be_bytes(), &D_LEAF, &kc]);
    let path_base = sig_lms_off + 4;
    for lvl in 0..h {
        let sib = &sig[path_base + lvl * LMS_N..path_base + (lvl + 1) * LMS_N];
        let parent = node_num >> 1;
        let p_be = parent.to_be_bytes();
        node = if node_num & 1 == 1 {
            lms_h24(&[id, &p_be, &D_INTR, sib, &node])
        } else {
            lms_h24(&[id, &p_be, &D_INTR, &node, sib])
        };
        node_num = parent;
    }
    ct_eq(&node, root_expected)
}

fn lmots_priv_i(seed: &[u8; 32], id: &[u8; 16], q: u32, i: u16) -> [u8; LMS_N] {
    lms_h24(&[id, &q.to_be_bytes(), &i.to_be_bytes(), &[0xff], seed])
}

/// Deterministic `LMS_SHA256_M24_H5` (`LMOTS_SHA256_N24_W4`) keygen for firmware/test signing.
pub fn lms_sha256_192_keygen(seed: &[u8; 32], id: &[u8; 16]) -> ([u8; 48], Vec<[u8; LMS_N]>) {
    let (h, p, max_step) = (5usize, 51usize, 15u8);
    let n_leaves = 1usize << h;
    let mut tree = vec![[0u8; LMS_N]; 2 * n_leaves];
    for q in 0..n_leaves as u32 {
        let q_be = q.to_be_bytes();
        let mut kc_in = Vec::with_capacity(16 + 4 + 2 + p * LMS_N);
        kc_in.extend_from_slice(id);
        kc_in.extend_from_slice(&q_be);
        kc_in.extend_from_slice(&D_PBLC);
        for i in 0..p {
            let mut x = lmots_priv_i(seed, id, q, i as u16);
            let i_be = (i as u16).to_be_bytes();
            for j in 0..max_step {
                x = lms_h24(&[id, &q_be, &i_be, &[j], &x]);
            }
            kc_in.extend_from_slice(&x);
            zeroize_bytes(&mut x);
        }
        let kc = lms_h24(&[&kc_in]);
        let r = (n_leaves as u32) + q;
        tree[r as usize] = lms_h24(&[id, &r.to_be_bytes(), &D_LEAF, &kc]);
    }
    for r in (1..n_leaves).rev() {
        tree[r] = lms_h24(&[
            id,
            &(r as u32).to_be_bytes(),
            &D_INTR,
            &tree[2 * r],
            &tree[2 * r + 1],
        ]);
    }
    let mut pk = [0u8; 48];
    pk[0..4].copy_from_slice(&LMS_SHA256_M24_H5.to_be_bytes());
    pk[4..8].copy_from_slice(&LMOTS_SHA256_N24_W4.to_be_bytes());
    pk[8..24].copy_from_slice(id);
    pk[24..48].copy_from_slice(&tree[1]);
    (pk, tree)
}

/// Deterministic `LMS_SHA256_M24_H5` (`LMOTS_SHA256_N24_W4`) sign for leaf index `q < 32`.
pub fn lms_sha256_192_sign(
    seed: &[u8; 32],
    id: &[u8; 16],
    tree: &[[u8; LMS_N]],
    q: u32,
    c_rand: &[u8; LMS_N],
    msg: &[u8],
) -> Vec<u8> {
    let (h, w, u, p, ls) = (5usize, 4usize, 48usize, 51usize, 4usize);
    let q_be = q.to_be_bytes();
    let q_hash = lms_h24(&[id, &q_be, &D_MESG, c_rand, msg]);
    let cksm = lms_checksum(&q_hash, w, u, ls).to_be_bytes();
    let mut q_full = [0u8; LMS_N + 2];
    q_full[..LMS_N].copy_from_slice(&q_hash);
    q_full[LMS_N..].copy_from_slice(&cksm);
    let mut sig = Vec::with_capacity(12 + (1 + p + h) * LMS_N);
    sig.extend_from_slice(&q_be);
    sig.extend_from_slice(&LMOTS_SHA256_N24_W4.to_be_bytes());
    sig.extend_from_slice(c_rand);
    for i in 0..p {
        let mut x = lmots_priv_i(seed, id, q, i as u16);
        let a = lms_coef(&q_full, i, w);
        let i_be = (i as u16).to_be_bytes();
        for j in 0..a {
            x = lms_h24(&[id, &q_be, &i_be, &[j], &x]);
        }
        sig.extend_from_slice(&x);
        zeroize_bytes(&mut x);
    }
    sig.extend_from_slice(&LMS_SHA256_M24_H5.to_be_bytes());
    let mut r = (1usize << h) + (q as usize);
    for _ in 0..h {
        sig.extend_from_slice(&tree[r ^ 1]);
        r >>= 1;
    }
    sig
}

#[cfg(test)]
mod tests {
    use super::super::pqc_lattice::*;

    #[test]
    fn pqc_cnsa2_and_hybrid_smoke() {
        let (ek, dk) = mlkem1024_keygen(&[0x11; 32], &[0x22; 32]);
        let (ct, ss) = mlkem1024_encaps(&ek, &[0x33; 32]).unwrap();
        assert_eq!(mlkem1024_decaps(&dk, &ct).unwrap(), ss);
        let (pk, sk) = mldsa87_keygen(&[0x44; 32]);
        let sig = mldsa87_sign_ctx(&sk, b"cnsa2", b"ctx-v1").unwrap();
        assert!(mldsa87_verify_ctx(&pk, b"cnsa2", b"ctx-v1", &sig));
        assert!(!mldsa87_verify_ctx(&pk, b"cnsa2", b"ctx-v2", &sig));
        let (sp, ss_k) = slh_dsa_256f_keygen(&[1; 32], &[2; 32], &[3; 32]);
        let slh_sig = slh_dsa_256f_sign(&ss_k, b"cat5");
        assert!(slh_dsa_256f_verify(&sp, b"cat5", &slh_sig));
        let (lpk, ltree) = lms_sha256_192_keygen(&[7; 32], &[8; 16]);
        let lsig = lms_sha256_192_sign(&[7; 32], &[8; 16], &ltree, 0, &[9; 24], b"fw");
        assert!(lms_sha256_192_verify(&lpk, b"fw", &lsig));
        let (hek, hdk) = x25519_mlkem768_keygen(&[1; 32], &[2; 32], &[3; 32]);
        let (hct, hss) = x25519_mlkem768_encaps(&hek, &[4; 32], &[5; 32]).unwrap();
        assert_eq!(x25519_mlkem768_decaps(&hdk, &hct).unwrap(), hss);
    }
}
