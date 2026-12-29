#![forbid(unsafe_code)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names
)]
//! Pure-Rust Post-Quantum Cryptography (Task 19.8):
//! FIPS 202 (Keccak/SHA3/SHAKE), FIPS 203 (ML-KEM-768), FIPS 204 (ML-DSA-65), FIPS 205 (SLH-DSA-128f).

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (&x, &y)| acc | (x ^ y)) == 0
}

fn ct_select(cond: bool, a: &[u8], b: &[u8]) -> [u8; 32] {
    let m = if cond { 0xffu8 } else { 0 };
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = (a[i] & m) | (b[i] & !m);
    }
    out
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

fn keccak_sponge(rate: usize, ds: u8, parts: &[&[u8]], out: &mut [u8]) {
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
fn sha3_512_p(parts: &[&[u8]]) -> [u8; 64] {
    let mut o = [0u8; 64];
    keccak_sponge(72, 0x06, parts, &mut o);
    o
}

fn bitrev(mut x: usize, bits: usize) -> usize {
    let mut r = 0usize;
    for _ in 0..bits {
        r = (r << 1) | (x & 1);
        x >>= 1;
    }
    r
}

fn pow_mod(mut b: u64, mut e: usize, m: u64) -> u64 {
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

fn pack_bits(vals: &[u32], bits: usize, out: &mut Vec<u8>) {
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

fn unpack_bits(b: &[u8], count: usize, bits: usize) -> Vec<u32> {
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

// ── FIPS 203: ML-KEM-768 ───────────────────────────────────────────────────

pub const MLKEM768_EK_LEN: usize = 1184;
pub const MLKEM768_DK_LEN: usize = 2400;
pub const MLKEM768_CT_LEN: usize = 1088;
pub const MLKEM768_SS_LEN: usize = 32;
const KEM_Q: u32 = 3329;
const KEM_K: usize = 3;
type KemPoly = [u16; 256];

fn kem_ntt(f: &mut KemPoly) {
    let (mut i, mut len) = (1usize, 128usize);
    while len >= 2 {
        let mut start = 0usize;
        while start < 256 {
            let z = pow_mod(17, bitrev(i, 7), u64::from(KEM_Q)) as u32;
            i += 1;
            for j in start..start + len {
                let t = (z * u32::from(f[j + len])) % KEM_Q;
                f[j + len] = ((u32::from(f[j]) + KEM_Q - t) % KEM_Q) as u16;
                f[j] = ((u32::from(f[j]) + t) % KEM_Q) as u16;
            }
            start += 2 * len;
        }
        len >>= 1;
    }
}

fn kem_inv_ntt(f: &mut KemPoly) {
    let (mut i, mut len) = (127usize, 2usize);
    while len <= 128 {
        let mut start = 0usize;
        while start < 256 {
            let z = pow_mod(17, bitrev(i, 7), u64::from(KEM_Q)) as u32;
            i = i.saturating_sub(1);
            for j in start..start + len {
                let t = u32::from(f[j]);
                f[j] = ((t + u32::from(f[j + len])) % KEM_Q) as u16;
                f[j + len] = ((z * (u32::from(f[j + len]) + KEM_Q - t)) % KEM_Q) as u16;
            }
            start += 2 * len;
        }
        len <<= 1;
    }
    for c in f.iter_mut() {
        *c = ((u32::from(*c) * 3303) % KEM_Q) as u16;
    }
}

fn kem_mul_ntt(a: &KemPoly, b: &KemPoly) -> KemPoly {
    let mut out = [0u16; 256];
    for i in 0..128 {
        let g = pow_mod(17, 2 * bitrev(i, 7) + 1, u64::from(KEM_Q)) as u32;
        let (a0, a1, b0, b1) = (
            u32::from(a[2 * i]),
            u32::from(a[2 * i + 1]),
            u32::from(b[2 * i]),
            u32::from(b[2 * i + 1]),
        );
        out[2 * i] = ((a0 * b0 + ((a1 * b1) % KEM_Q) * g) % KEM_Q) as u16;
        out[2 * i + 1] = ((a0 * b1 + a1 * b0) % KEM_Q) as u16;
    }
    out
}

fn kem_add(a: &KemPoly, b: &KemPoly) -> KemPoly {
    let mut r = [0u16; 256];
    for i in 0..256 {
        r[i] = ((u32::from(a[i]) + u32::from(b[i])) % KEM_Q) as u16;
    }
    r
}

fn kem_sample_ntt(rho: &[u8; 32], j: u8, i: u8) -> KemPoly {
    let mut buf = [0u8; 672];
    keccak_sponge(168, 0x1f, &[rho, &[j, i]], &mut buf);
    let (mut p, mut idx, mut k) = ([0u16; 256], 0usize, 0usize);
    while k < 256 && idx + 2 < buf.len() {
        let d1 = u16::from(buf[idx]) | ((u16::from(buf[idx + 1]) & 0x0f) << 8);
        let d2 = (u16::from(buf[idx + 1]) >> 4) | (u16::from(buf[idx + 2]) << 4);
        idx += 3;
        if u32::from(d1) < KEM_Q {
            p[k] = d1;
            k += 1;
        }
        if u32::from(d2) < KEM_Q && k < 256 {
            p[k] = d2;
            k += 1;
        }
    }
    p
}

fn kem_cbd2(seed: &[u8; 32], nonce: u8) -> KemPoly {
    let mut buf = [0u8; 128];
    shake256_p(&[seed, &[nonce]], &mut buf);
    let mut p = [0u16; 256];
    for i in 0..128 {
        let b = buf[i];
        let a0 = u32::from((b & 1) + ((b >> 1) & 1));
        let b0 = u32::from(((b >> 2) & 1) + ((b >> 3) & 1));
        let a1 = u32::from(((b >> 4) & 1) + ((b >> 5) & 1));
        let b1 = u32::from(((b >> 6) & 1) + ((b >> 7) & 1));
        p[2 * i] = ((a0 + KEM_Q - b0) % KEM_Q) as u16;
        p[2 * i + 1] = ((a1 + KEM_Q - b1) % KEM_Q) as u16;
    }
    p
}

fn kem_comp(x: u16, d: u32) -> u16 {
    ((((u32::from(x) << d) + 1664) / KEM_Q) & ((1u32 << d) - 1)) as u16
}
fn kem_decomp(y: u16, d: u32) -> u16 {
    (((u32::from(y) * KEM_Q) + (1u32 << (d - 1))) >> d) as u16
}
fn kem_enc(p: &KemPoly, d: usize, out: &mut Vec<u8>) {
    let vals: Vec<u32> = p.iter().map(|&c| u32::from(c)).collect();
    pack_bits(&vals, d, out);
}

fn kem_dec(b: &[u8], d: usize) -> Result<KemPoly, &'static str> {
    if b.len() < 32 * d {
        return Err(prpl_diag::stdlib::PQC_MLKEM_TRUNCATED);
    }
    let vals = unpack_bits(b, 256, d);
    let mut p = [0u16; 256];
    for i in 0..256 {
        if d == 12 && vals[i] >= KEM_Q {
            return Err(prpl_diag::stdlib::PQC_MLKEM_COEFF_OOB);
        }
        p[i] = vals[i] as u16;
    }
    Ok(p)
}

fn kpke_keygen(d: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let g = sha3_512_p(&[d, &[KEM_K as u8]]);
    let (mut rho, mut sigma) = ([0u8; 32], [0u8; 32]);
    rho.copy_from_slice(&g[..32]);
    sigma.copy_from_slice(&g[32..]);
    let (mut s, mut e) = ([[0u16; 256]; KEM_K], [[0u16; 256]; KEM_K]);
    for i in 0..KEM_K {
        s[i] = kem_cbd2(&sigma, i as u8);
        e[i] = kem_cbd2(&sigma, (KEM_K + i) as u8);
        kem_ntt(&mut s[i]);
        kem_ntt(&mut e[i]);
    }
    let (mut ek, mut dk) = (
        Vec::with_capacity(MLKEM768_EK_LEN),
        Vec::with_capacity(384 * KEM_K),
    );
    for i in 0..KEM_K {
        let mut t = e[i];
        for (j, sj) in s.iter().enumerate() {
            t = kem_add(
                &t,
                &kem_mul_ntt(&kem_sample_ntt(&rho, j as u8, i as u8), sj),
            );
        }
        kem_enc(&t, 12, &mut ek);
        kem_enc(&s[i], 12, &mut dk);
    }
    ek.extend_from_slice(&rho);
    (ek, dk)
}

fn kpke_encrypt(ek: &[u8], m: &[u8; 32], r_seed: &[u8; 32]) -> Result<Vec<u8>, &'static str> {
    if ek.len() != MLKEM768_EK_LEN {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_EK_LEN);
    }
    let mut t_hat = [[0u16; 256]; KEM_K];
    for i in 0..KEM_K {
        t_hat[i] = kem_dec(&ek[384 * i..384 * (i + 1)], 12)?;
    }
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&ek[384 * KEM_K..]);
    let mut y = [[0u16; 256]; KEM_K];
    for (i, yi) in y.iter_mut().enumerate() {
        *yi = kem_cbd2(r_seed, i as u8);
        kem_ntt(yi);
    }
    let mut ct = Vec::with_capacity(MLKEM768_CT_LEN);
    for i in 0..KEM_K {
        let mut u = [0u16; 256];
        for (j, yj) in y.iter().enumerate() {
            u = kem_add(
                &u,
                &kem_mul_ntt(&kem_sample_ntt(&rho, i as u8, j as u8), yj),
            );
        }
        kem_inv_ntt(&mut u);
        u = kem_add(&u, &kem_cbd2(r_seed, (KEM_K + i) as u8));
        for c in &mut u {
            *c = kem_comp(*c, 10);
        }
        kem_enc(&u, 10, &mut ct);
    }
    let mut v = [0u16; 256];
    for i in 0..KEM_K {
        v = kem_add(&v, &kem_mul_ntt(&t_hat[i], &y[i]));
    }
    kem_inv_ntt(&mut v);
    let (mu, e2) = (kem_dec(m, 1)?, kem_cbd2(r_seed, (2 * KEM_K) as u8));
    for i in 0..256 {
        v[i] = kem_comp(
            ((u32::from(v[i]) + u32::from(e2[i]) + u32::from(kem_decomp(mu[i], 1))) % KEM_Q) as u16,
            4,
        );
    }
    kem_enc(&v, 4, &mut ct);
    Ok(ct)
}

fn kpke_decrypt(dk_pke: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    let mut acc = [0u16; 256];
    for i in 0..KEM_K {
        let mut u = kem_dec(&ct[320 * i..320 * (i + 1)], 10)?;
        for c in &mut u {
            *c = kem_decomp(*c, 10);
        }
        kem_ntt(&mut u);
        acc = kem_add(
            &acc,
            &kem_mul_ntt(&kem_dec(&dk_pke[384 * i..384 * (i + 1)], 12)?, &u),
        );
    }
    kem_inv_ntt(&mut acc);
    let mut v = kem_dec(&ct[320 * KEM_K..], 4)?;
    for i in 0..256 {
        v[i] = kem_comp(
            ((u32::from(kem_decomp(v[i], 4)) + KEM_Q - u32::from(acc[i])) % KEM_Q) as u16,
            1,
        );
    }
    let mut out = Vec::with_capacity(32);
    kem_enc(&v, 1, &mut out);
    let mut m = [0u8; 32];
    m.copy_from_slice(&out);
    Ok(m)
}

pub fn mlkem768_keygen(d: &[u8; 32], z: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let (ek, dk_pke) = kpke_keygen(d);
    let mut dk = Vec::with_capacity(MLKEM768_DK_LEN);
    dk.extend_from_slice(&dk_pke);
    dk.extend_from_slice(&ek);
    dk.extend_from_slice(&sha3_256(&ek));
    dk.extend_from_slice(z);
    (ek, dk)
}

pub fn mlkem768_encaps(ek: &[u8], m: &[u8; 32]) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    if ek.len() != MLKEM768_EK_LEN {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_EK_LEN);
    }
    let kr = sha3_512_p(&[m, &sha3_256(ek)]);
    let (mut ss, mut r) = ([0u8; 32], [0u8; 32]);
    ss.copy_from_slice(&kr[..32]);
    r.copy_from_slice(&kr[32..]);
    Ok((kpke_encrypt(ek, m, &r)?, ss))
}

pub fn mlkem768_decaps(dk: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    if dk.len() != MLKEM768_DK_LEN || ct.len() != MLKEM768_CT_LEN {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_DK_OR_CT_LEN);
    }
    let m_p = kpke_decrypt(&dk[..1152], ct)?;
    let kr = sha3_512_p(&[&m_p, &dk[2336..2368]]);
    let mut r_p = [0u8; 32];
    r_p.copy_from_slice(&kr[32..]);
    let mut k_bar = [0u8; 32];
    shake256_p(&[&dk[2368..2400], ct], &mut k_bar);
    let ct_p = kpke_encrypt(&dk[1152..2336], &m_p, &r_p)?;
    Ok(ct_select(ct_eq(ct, &ct_p), &kr[..32], &k_bar))
}

// ── FIPS 204: ML-DSA-65 ────────────────────────────────────────────────────

pub const MLDSA65_PK_LEN: usize = 1952;
pub const MLDSA65_SK_LEN: usize = 4032;
pub const MLDSA65_SIG_LEN: usize = 3309;
const DSA_Q: i64 = 8_380_417;
const DSA_K: usize = 6;
const DSA_L: usize = 5;
const DSA_G1: i32 = 1 << 19;
const DSA_G2: i32 = (8_380_417 - 1) / 32;
const DSA_BETA: i32 = 196;
const DSA_OMEGA: usize = 55;
type DsaPoly = [i32; 256];

fn dsa_mod(x: i64) -> i32 {
    let r = x % DSA_Q;
    (if r < 0 { r + DSA_Q } else { r }) as i32
}
fn dsa_ctr(x: i32) -> i32 {
    let r = dsa_mod(i64::from(x));
    if r > 4_190_208 { r - 8_380_417 } else { r }
}
fn dsa_inf(p: &DsaPoly) -> i32 {
    p.iter().map(|&c| dsa_ctr(c).abs()).max().unwrap_or(0)
}

fn dsa_ntt(f: &mut DsaPoly) {
    let (mut m, mut len) = (0usize, 128usize);
    while len >= 1 {
        let mut start = 0usize;
        while start < 256 {
            m += 1;
            let z = pow_mod(1753, bitrev(m, 8), DSA_Q as u64) as i64;
            for j in start..start + len {
                let t = (z * i64::from(f[j + len])) % DSA_Q;
                f[j + len] = dsa_mod(i64::from(f[j]) - t);
                f[j] = dsa_mod(i64::from(f[j]) + t);
            }
            start += 2 * len;
        }
        len >>= 1;
    }
}

fn dsa_inv_ntt(f: &mut DsaPoly) {
    let (mut m, mut len) = (256usize, 1usize);
    while len < 256 {
        let mut start = 0usize;
        while start < 256 {
            m -= 1;
            let z = DSA_Q - pow_mod(1753, bitrev(m, 8), DSA_Q as u64) as i64;
            for j in start..start + len {
                let t = i64::from(f[j]);
                f[j] = dsa_mod(t + i64::from(f[j + len]));
                f[j + len] = dsa_mod(z * (t - i64::from(f[j + len])));
            }
            start += 2 * len;
        }
        len <<= 1;
    }
    for c in f.iter_mut() {
        *c = dsa_mod(i64::from(*c) * 8_347_681);
    }
}

fn dsa_mul(a: &DsaPoly, b: &DsaPoly) -> DsaPoly {
    let mut r = [0i32; 256];
    for i in 0..256 {
        r[i] = dsa_mod(i64::from(a[i]) * i64::from(b[i]));
    }
    r
}

fn dsa_add(a: &DsaPoly, b: &DsaPoly) -> DsaPoly {
    let mut r = [0i32; 256];
    for i in 0..256 {
        r[i] = dsa_mod(i64::from(a[i]) + i64::from(b[i]));
    }
    r
}

fn dsa_sub(a: &DsaPoly, b: &DsaPoly) -> DsaPoly {
    let mut r = [0i32; 256];
    for i in 0..256 {
        r[i] = dsa_mod(i64::from(a[i]) - i64::from(b[i]));
    }
    r
}

fn dsa_expand_a(rho: &[u8; 32], row: u8, col: u8) -> DsaPoly {
    let mut buf = [0u8; 840];
    keccak_sponge(168, 0x1f, &[rho, &[col, row]], &mut buf);
    let (mut p, mut idx, mut k) = ([0i32; 256], 0usize, 0usize);
    while k < 256 && idx + 2 < buf.len() {
        let v = i32::from(buf[idx])
            | (i32::from(buf[idx + 1]) << 8)
            | ((i32::from(buf[idx + 2]) & 0x7f) << 16);
        idx += 3;
        if v < DSA_Q as i32 {
            p[k] = v;
            k += 1;
        }
    }
    p
}

fn dsa_expand_s(rho_p: &[u8; 64], nonce: u16) -> DsaPoly {
    let mut buf = [0u8; 272];
    shake256_p(&[rho_p, &nonce.to_le_bytes()], &mut buf);
    let (mut p, mut k) = ([0i32; 256], 0usize);
    for &b in &buf {
        if (b & 0x0f) < 9 && k < 256 {
            p[k] = dsa_mod(4 - i64::from(b & 0x0f));
            k += 1;
        }
        if (b >> 4) < 9 && k < 256 {
            p[k] = dsa_mod(4 - i64::from(b >> 4));
            k += 1;
        }
    }
    p
}

fn dsa_expand_mask(rho_pp: &[u8; 64], nonce: u16) -> DsaPoly {
    let mut buf = [0u8; 640];
    shake256_p(&[rho_pp, &nonce.to_le_bytes()], &mut buf);
    let vals = unpack_bits(&buf, 256, 20);
    let mut p = [0i32; 256];
    for i in 0..256 {
        p[i] = dsa_mod(i64::from(DSA_G1) - i64::from(vals[i]));
    }
    p
}

fn dsa_sample_ball(c_tilde: &[u8; 48]) -> DsaPoly {
    let mut buf = [0u8; 272];
    shake256_p(&[c_tilde], &mut buf);
    let mut signs = u64::from_le_bytes(buf[..8].try_into().unwrap_or([0; 8]));
    let (mut c, mut pos) = ([0i32; 256], 8usize);
    for i in (256 - 49)..256 {
        let mut j = buf[pos] as usize;
        pos += 1;
        while j > i && pos < buf.len() {
            j = buf[pos] as usize;
            pos += 1;
        }
        c[i] = c[j];
        c[j] = if signs & 1 == 1 { DSA_Q as i32 - 1 } else { 1 };
        signs >>= 1;
    }
    c
}

fn dsa_p2r(r: i32) -> (i32, i32) {
    let r = dsa_mod(i64::from(r));
    let mut r0 = r & ((1 << 13) - 1);
    if r0 > (1 << 12) {
        r0 -= 1 << 13;
    }
    ((r - r0) >> 13, r0)
}

fn dsa_decomp(r: i32) -> (i32, i32) {
    let r = dsa_mod(i64::from(r));
    let alpha = 2 * DSA_G2;
    let mut r0 = r % alpha;
    if r0 > DSA_G2 {
        r0 -= alpha;
    }
    if r - r0 == DSA_Q as i32 - 1 {
        (0, r0 - 1)
    } else {
        ((r - r0) / alpha, r0)
    }
}

fn dsa_pack_p(p: &DsaPoly, bits: usize, off: i32, out: &mut Vec<u8>) {
    let vals: Vec<u32> = p.iter().map(|&c| (off - dsa_ctr(c)) as u32).collect();
    pack_bits(&vals, bits, out);
}

fn dsa_unpack_p(b: &[u8], bits: usize, off: i32) -> DsaPoly {
    let vals = unpack_bits(b, 256, bits);
    let mut p = [0i32; 256];
    for i in 0..256 {
        p[i] = dsa_mod(i64::from(off) - i64::from(vals[i]));
    }
    p
}

pub fn mldsa65_keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let mut exp = [0u8; 128];
    shake256_p(&[seed, &[DSA_K as u8, DSA_L as u8]], &mut exp);
    let (mut rho, mut rho_p) = ([0u8; 32], [0u8; 64]);
    rho.copy_from_slice(&exp[..32]);
    rho_p.copy_from_slice(&exp[32..96]);
    let (mut s1, mut s1h) = ([[0i32; 256]; DSA_L], [[0i32; 256]; DSA_L]);
    for i in 0..DSA_L {
        s1[i] = dsa_expand_s(&rho_p, i as u16);
        s1h[i] = s1[i];
        dsa_ntt(&mut s1h[i]);
    }
    let (mut s2, mut t1, mut t0) = (
        [[0i32; 256]; DSA_K],
        [[0u32; 256]; DSA_K],
        [[0i32; 256]; DSA_K],
    );
    for i in 0..DSA_K {
        s2[i] = dsa_expand_s(&rho_p, (DSA_L + i) as u16);
        let mut t = [0i32; 256];
        for (j, s1hj) in s1h.iter().enumerate() {
            t = dsa_add(&t, &dsa_mul(&dsa_expand_a(&rho, i as u8, j as u8), s1hj));
        }
        dsa_inv_ntt(&mut t);
        t = dsa_add(&t, &s2[i]);
        for n in 0..256 {
            let (hi, lo) = dsa_p2r(t[n]);
            t1[i][n] = hi as u32;
            t0[i][n] = dsa_mod(i64::from(lo));
        }
    }
    let mut pk = Vec::with_capacity(MLDSA65_PK_LEN);
    pk.extend_from_slice(&rho);
    for row in &t1 {
        pack_bits(row, 10, &mut pk);
    }
    let mut tr = [0u8; 64];
    shake256_p(&[&pk], &mut tr);
    let mut sk = Vec::with_capacity(MLDSA65_SK_LEN);
    sk.extend_from_slice(&rho);
    sk.extend_from_slice(&exp[96..128]);
    sk.extend_from_slice(&tr);
    for p in &s1 {
        dsa_pack_p(p, 4, 4, &mut sk);
    }
    for p in &s2 {
        dsa_pack_p(p, 4, 4, &mut sk);
    }
    for p in &t0 {
        dsa_pack_p(p, 13, 1 << 12, &mut sk);
    }
    (pk, sk)
}

fn dsa_enc_w1(w1: &[[u32; 256]; DSA_K]) -> Vec<u8> {
    let mut o = Vec::with_capacity(DSA_K * 128);
    for r in w1 {
        pack_bits(r, 4, &mut o);
    }
    o
}

fn dsa_try_sign(
    rho: &[u8; 32],
    mu: &[u8; 64],
    rho_pp: &[u8; 64],
    s1h: &[DsaPoly; DSA_L],
    s2h: &[DsaPoly; DSA_K],
    t0h: &[DsaPoly; DSA_K],
    kappa: u16,
) -> Option<Vec<u8>> {
    let (mut y, mut yh) = ([[0i32; 256]; DSA_L], [[0i32; 256]; DSA_L]);
    for i in 0..DSA_L {
        y[i] = dsa_expand_mask(rho_pp, kappa + i as u16);
        yh[i] = y[i];
        dsa_ntt(&mut yh[i]);
    }
    let (mut w, mut w1) = ([[0i32; 256]; DSA_K], [[0u32; 256]; DSA_K]);
    for i in 0..DSA_K {
        for (j, yhj) in yh.iter().enumerate() {
            w[i] = dsa_add(&w[i], &dsa_mul(&dsa_expand_a(rho, i as u8, j as u8), yhj));
        }
        dsa_inv_ntt(&mut w[i]);
        for n in 0..256 {
            w1[i][n] = dsa_decomp(w[i][n]).0 as u32;
        }
    }
    let mut c_tilde = [0u8; 48];
    shake256_p(&[mu, &dsa_enc_w1(&w1)], &mut c_tilde);
    let mut ch = dsa_sample_ball(&c_tilde);
    dsa_ntt(&mut ch);
    let mut z = [[0i32; 256]; DSA_L];
    for i in 0..DSA_L {
        let mut cs1 = dsa_mul(&ch, &s1h[i]);
        dsa_inv_ntt(&mut cs1);
        z[i] = dsa_add(&y[i], &cs1);
        if dsa_inf(&z[i]) >= DSA_G1 - DSA_BETA {
            return None;
        }
    }
    let (mut hints, mut hi) = ([0u8; DSA_OMEGA + DSA_K], 0usize);
    for i in 0..DSA_K {
        let (mut cs2, mut ct0) = (dsa_mul(&ch, &s2h[i]), dsa_mul(&ch, &t0h[i]));
        dsa_inv_ntt(&mut cs2);
        dsa_inv_ntt(&mut ct0);
        if dsa_inf(&ct0) >= DSA_G2 {
            return None;
        }
        let r = dsa_sub(&w[i], &cs2);
        for n in 0..256 {
            let (r1, r0) = dsa_decomp(r[n]);
            if r0.abs() >= DSA_G2 - DSA_BETA {
                return None;
            }
            if r1 != dsa_decomp(dsa_mod(i64::from(r[n]) + i64::from(ct0[n]))).0 {
                if hi >= DSA_OMEGA {
                    return None;
                }
                hints[hi] = n as u8;
                hi += 1;
            }
        }
        hints[DSA_OMEGA + i] = hi as u8;
    }
    let mut sig = Vec::with_capacity(MLDSA65_SIG_LEN);
    sig.extend_from_slice(&c_tilde);
    for p in &z {
        dsa_pack_p(p, 20, DSA_G1, &mut sig);
    }
    sig.extend_from_slice(&hints);
    Some(sig)
}

pub fn mldsa65_sign(sk: &[u8], msg: &[u8]) -> Result<Vec<u8>, &'static str> {
    if sk.len() != MLDSA65_SK_LEN {
        return Err(prpl_diag::stdlib::PQC_MLDSA_INVALID_SK_LEN);
    }
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&sk[..32]);
    let (mut s1h, mut s2h, mut t0h) = (
        [[0i32; 256]; DSA_L],
        [[0i32; 256]; DSA_K],
        [[0i32; 256]; DSA_K],
    );
    let mut off = 128usize;
    for p in &mut s1h {
        *p = dsa_unpack_p(&sk[off..off + 128], 4, 4);
        dsa_ntt(p);
        off += 128;
    }
    for p in &mut s2h {
        *p = dsa_unpack_p(&sk[off..off + 128], 4, 4);
        dsa_ntt(p);
        off += 128;
    }
    for p in &mut t0h {
        *p = dsa_unpack_p(&sk[off..off + 416], 13, 1 << 12);
        dsa_ntt(p);
        off += 416;
    }
    let (mut mu, mut rho_pp) = ([0u8; 64], [0u8; 64]);
    shake256_p(&[&sk[64..128], &[0u8, 0u8], msg], &mut mu);
    shake256_p(&[&sk[32..64], &[0u8; 32], &mu], &mut rho_pp);
    for att in 0u16..512 {
        if let Some(sig) = dsa_try_sign(&rho, &mu, &rho_pp, &s1h, &s2h, &t0h, att * DSA_L as u16) {
            return Ok(sig);
        }
    }
    Err(prpl_diag::stdlib::PQC_MLDSA_REJECTION_EXHAUSTED)
}

fn dsa_dec_hints(hb: &[u8]) -> Option<[[u8; 256]; DSA_K]> {
    let (mut h, mut k) = ([[0u8; 256]; DSA_K], 0usize);
    for i in 0..DSA_K {
        let end = hb[DSA_OMEGA + i] as usize;
        if end < k || end > DSA_OMEGA {
            return None;
        }
        let mut prev = -1i32;
        for &pos in &hb[k..end] {
            if i32::from(pos) <= prev {
                return None;
            }
            h[i][pos as usize] = 1;
            prev = i32::from(pos);
        }
        k = end;
    }
    if hb[k..DSA_OMEGA].iter().any(|&b| b != 0) {
        return None;
    }
    Some(h)
}

pub fn mldsa65_verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    if pk.len() != MLDSA65_PK_LEN || sig.len() != MLDSA65_SIG_LEN {
        return false;
    }
    let (mut rho, mut c_tilde) = ([0u8; 32], [0u8; 48]);
    rho.copy_from_slice(&pk[..32]);
    c_tilde.copy_from_slice(&sig[..48]);
    let Some(hints) = dsa_dec_hints(&sig[48 + DSA_L * 640..]) else {
        return false;
    };
    let mut zh = [[0i32; 256]; DSA_L];
    for i in 0..DSA_L {
        zh[i] = dsa_unpack_p(&sig[48 + i * 640..48 + (i + 1) * 640], 20, DSA_G1);
        if dsa_inf(&zh[i]) >= DSA_G1 - DSA_BETA {
            return false;
        }
        dsa_ntt(&mut zh[i]);
    }
    let (mut tr, mut mu) = ([0u8; 64], [0u8; 64]);
    shake256_p(&[pk], &mut tr);
    shake256_p(&[&tr, &[0u8, 0u8], msg], &mut mu);
    let mut ch = dsa_sample_ball(&c_tilde);
    dsa_ntt(&mut ch);
    let mut w1 = [[0u32; 256]; DSA_K];
    for i in 0..DSA_K {
        let t1v = unpack_bits(&pk[32 + i * 320..32 + (i + 1) * 320], 256, 10);
        let mut t1h = [0i32; 256];
        for n in 0..256 {
            t1h[n] = (t1v[n] as i32) << 13;
        }
        dsa_ntt(&mut t1h);
        let mut acc = [0i32; 256];
        for (j, zhj) in zh.iter().enumerate() {
            acc = dsa_add(&acc, &dsa_mul(&dsa_expand_a(&rho, i as u8, j as u8), zhj));
        }
        acc = dsa_sub(&acc, &dsa_mul(&ch, &t1h));
        dsa_inv_ntt(&mut acc);
        for n in 0..256 {
            let (r1, r0) = dsa_decomp(acc[n]);
            w1[i][n] = (if hints[i][n] == 0 {
                r1
            } else if r0 > 0 {
                (r1 + 1) & 15
            } else {
                (r1 + 15) & 15
            }) as u32;
        }
    }
    let mut chk = [0u8; 48];
    shake256_p(&[&mu, &dsa_enc_w1(&w1)], &mut chk);
    ct_eq(&c_tilde, &chk)
}

// ── FIPS 205: SLH-DSA-SHAKE-128f (re-exported from pqc_slhdsa) ──────────────
pub use super::pqc_slhdsa::{
    SLH_PK_LEN, SLH_SK_LEN, slh_dsa_128f_keygen, slh_dsa_128f_sign, slh_dsa_128f_verify,
};
