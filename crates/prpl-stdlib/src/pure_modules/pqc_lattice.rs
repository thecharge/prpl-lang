#![forbid(unsafe_code)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names
)]
//! Pure-Rust Post-Quantum Cryptography (CNSA 2.0 & NIST FIPS 203/204):
//! - FIPS 203: ML-KEM-768 (`k=3`) and ML-KEM-1024 (`k=4`, CNSA 2.0 Cat-5)
//! - FIPS 204: ML-DSA-65 (`k=6,l=5`) and ML-DSA-87 (`k=8,l=7`, CNSA 2.0 Cat-5) with `ctx`
//! - Re-exports FIPS 202/205, SP 800-208, and SP 800-227 primitives.

pub use super::crypto_ext::{
    X25519_MLKEM768_CT_LEN, X25519_MLKEM768_DK_LEN, X25519_MLKEM768_EK_LEN, p384_mlkem1024_combine,
    p384_mlkem1024_decaps, p384_mlkem1024_encaps, x25519_mlkem768_decaps, x25519_mlkem768_encaps,
    x25519_mlkem768_keygen,
};
pub use super::pqc_slhdsa::{
    LMOTS_SHA256_N24_W4, LMOTS_SHA256_N24_W8, LMS_SHA256_M24_H5, SLH_PK_LEN, SLH_SIG_LEN,
    SLH_SK_LEN, SLH256F_PK_LEN, SLH256F_SIG_LEN, SLH256F_SK_LEN, ct_eq, lms_sha256_192_keygen,
    lms_sha256_192_sign, lms_sha256_192_verify, sha3_256, sha3_512, shake128, shake256,
    slh_dsa_128f_keygen, slh_dsa_128f_sign, slh_dsa_128f_verify, slh_dsa_256f_keygen,
    slh_dsa_256f_sign, slh_dsa_256f_verify, zeroize_bytes, zeroize_i32, zeroize_u16,
};
use super::pqc_slhdsa::{
    bitrev, keccak_sponge, pack_bits, pow_mod, sha3_512_p, shake256_p, unpack_bits,
};

fn ct_select(cond: bool, a: &[u8], b: &[u8]) -> [u8; 32] {
    let m = if cond { 0xffu8 } else { 0 };
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = (a[i] & m) | (b[i] & !m);
    }
    out
}

// ── FIPS 203: ML-KEM-768 (k=3) & ML-KEM-1024 (k=4) ─────────────────────────

pub const MLKEM768_EK_LEN: usize = 1184;
pub const MLKEM768_DK_LEN: usize = 2400;
pub const MLKEM768_CT_LEN: usize = 1088;
pub const MLKEM768_SS_LEN: usize = 32;

pub const MLKEM1024_EK_LEN: usize = 1568;
pub const MLKEM1024_DK_LEN: usize = 3168;
pub const MLKEM1024_CT_LEN: usize = 1568;
pub const MLKEM1024_SS_LEN: usize = 32;

const KEM_Q: u32 = 3329;
type KemPoly = [u16; 256];

#[derive(Clone, Copy)]
struct KemParams {
    k: usize,
    du: usize,
    dv: usize,
    ek_len: usize,
    dk_len: usize,
    ct_len: usize,
}

const KEM768: KemParams = KemParams {
    k: 3,
    du: 10,
    dv: 4,
    ek_len: MLKEM768_EK_LEN,
    dk_len: MLKEM768_DK_LEN,
    ct_len: MLKEM768_CT_LEN,
};

const KEM1024: KemParams = KemParams {
    k: 4,
    du: 11,
    dv: 5,
    ek_len: MLKEM1024_EK_LEN,
    dk_len: MLKEM1024_DK_LEN,
    ct_len: MLKEM1024_CT_LEN,
};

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
    zeroize_bytes(&mut buf);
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

fn kpke_keygen_p(p: KemParams, d: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let mut g = sha3_512_p(&[d, &[p.k as u8]]);
    let (mut rho, mut sigma) = ([0u8; 32], [0u8; 32]);
    rho.copy_from_slice(&g[..32]);
    sigma.copy_from_slice(&g[32..]);
    let mut s = vec![[0u16; 256]; p.k];
    let mut e = vec![[0u16; 256]; p.k];
    for i in 0..p.k {
        s[i] = kem_cbd2(&sigma, i as u8);
        e[i] = kem_cbd2(&sigma, (p.k + i) as u8);
        kem_ntt(&mut s[i]);
        kem_ntt(&mut e[i]);
    }
    let (mut ek, mut dk) = (Vec::with_capacity(p.ek_len), Vec::with_capacity(384 * p.k));
    for i in 0..p.k {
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
    zeroize_bytes(&mut g);
    zeroize_bytes(&mut sigma);
    for poly in &mut s {
        zeroize_u16(poly);
    }
    for poly in &mut e {
        zeroize_u16(poly);
    }
    (ek, dk)
}

fn kpke_encrypt_p(
    p: KemParams,
    ek: &[u8],
    m: &[u8; 32],
    r_seed: &[u8; 32],
) -> Result<Vec<u8>, &'static str> {
    if ek.len() != p.ek_len {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_EK_LEN);
    }
    let mut t_hat = vec![[0u16; 256]; p.k];
    for (i, slot) in t_hat.iter_mut().enumerate() {
        *slot = kem_dec(&ek[384 * i..384 * (i + 1)], 12)?;
    }
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&ek[384 * p.k..]);
    let mut y = vec![[0u16; 256]; p.k];
    for (i, yi) in y.iter_mut().enumerate() {
        *yi = kem_cbd2(r_seed, i as u8);
        kem_ntt(yi);
    }
    let mut ct = Vec::with_capacity(p.ct_len);
    for i in 0..p.k {
        let mut u = [0u16; 256];
        for (j, yj) in y.iter().enumerate() {
            u = kem_add(
                &u,
                &kem_mul_ntt(&kem_sample_ntt(&rho, i as u8, j as u8), yj),
            );
        }
        kem_inv_ntt(&mut u);
        let mut e1 = kem_cbd2(r_seed, (p.k + i) as u8);
        u = kem_add(&u, &e1);
        zeroize_u16(&mut e1);
        for c in &mut u {
            *c = kem_comp(*c, p.du as u32);
        }
        kem_enc(&u, p.du, &mut ct);
    }
    let mut v = [0u16; 256];
    for i in 0..p.k {
        v = kem_add(&v, &kem_mul_ntt(&t_hat[i], &y[i]));
    }
    kem_inv_ntt(&mut v);
    let mut mu = kem_dec(m, 1)?;
    let mut e2 = kem_cbd2(r_seed, (2 * p.k) as u8);
    for i in 0..256 {
        v[i] = kem_comp(
            ((u32::from(v[i]) + u32::from(e2[i]) + u32::from(kem_decomp(mu[i], 1))) % KEM_Q) as u16,
            p.dv as u32,
        );
    }
    kem_enc(&v, p.dv, &mut ct);
    for poly in &mut y {
        zeroize_u16(poly);
    }
    zeroize_u16(&mut mu);
    zeroize_u16(&mut e2);
    Ok(ct)
}

fn kpke_decrypt_p(p: KemParams, dk_pke: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    let stride = 32 * p.du;
    let mut acc = [0u16; 256];
    for i in 0..p.k {
        let mut u = kem_dec(&ct[stride * i..stride * (i + 1)], p.du)?;
        for c in &mut u {
            *c = kem_decomp(*c, p.du as u32);
        }
        kem_ntt(&mut u);
        let mut s_i = kem_dec(&dk_pke[384 * i..384 * (i + 1)], 12)?;
        acc = kem_add(&acc, &kem_mul_ntt(&s_i, &u));
        zeroize_u16(&mut s_i);
    }
    kem_inv_ntt(&mut acc);
    let mut v = kem_dec(&ct[stride * p.k..], p.dv)?;
    for i in 0..256 {
        v[i] = kem_comp(
            ((u32::from(kem_decomp(v[i], p.dv as u32)) + KEM_Q - u32::from(acc[i])) % KEM_Q) as u16,
            1,
        );
    }
    let mut out = Vec::with_capacity(32);
    kem_enc(&v, 1, &mut out);
    let mut m = [0u8; 32];
    m.copy_from_slice(&out);
    zeroize_bytes(&mut out);
    zeroize_u16(&mut acc);
    zeroize_u16(&mut v);
    Ok(m)
}

fn mlkem_keygen_p(p: KemParams, d: &[u8; 32], z: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let (ek, mut dk_pke) = kpke_keygen_p(p, d);
    let mut dk = Vec::with_capacity(p.dk_len);
    dk.extend_from_slice(&dk_pke);
    dk.extend_from_slice(&ek);
    dk.extend_from_slice(&sha3_256(&ek));
    dk.extend_from_slice(z);
    zeroize_bytes(&mut dk_pke);
    (ek, dk)
}

fn mlkem_encaps_p(
    p: KemParams,
    ek: &[u8],
    m: &[u8; 32],
) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    if ek.len() != p.ek_len {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_EK_LEN);
    }
    let mut kr = sha3_512_p(&[m, &sha3_256(ek)]);
    let (mut ss, mut r) = ([0u8; 32], [0u8; 32]);
    ss.copy_from_slice(&kr[..32]);
    r.copy_from_slice(&kr[32..]);
    let ct = kpke_encrypt_p(p, ek, m, &r)?;
    zeroize_bytes(&mut kr);
    zeroize_bytes(&mut r);
    Ok((ct, ss))
}

fn mlkem_decaps_p(p: KemParams, dk: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    if dk.len() != p.dk_len || ct.len() != p.ct_len {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_DK_OR_CT_LEN);
    }
    let dk_pke_end = 384 * p.k;
    let ek_end = dk_pke_end + p.ek_len;
    let h_end = ek_end + 32;
    let mut m_p = kpke_decrypt_p(p, &dk[..dk_pke_end], ct)?;
    let mut kr = sha3_512_p(&[&m_p, &dk[ek_end..h_end]]);
    let mut r_p = [0u8; 32];
    r_p.copy_from_slice(&kr[32..]);
    let mut k_bar = [0u8; 32];
    shake256_p(&[&dk[h_end..p.dk_len], ct], &mut k_bar);
    let ct_p = kpke_encrypt_p(p, &dk[dk_pke_end..ek_end], &m_p, &r_p)?;
    let ss = ct_select(ct_eq(ct, &ct_p), &kr[..32], &k_bar);
    zeroize_bytes(&mut m_p);
    zeroize_bytes(&mut kr);
    zeroize_bytes(&mut r_p);
    zeroize_bytes(&mut k_bar);
    Ok(ss)
}

pub fn mlkem768_keygen(d: &[u8; 32], z: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    mlkem_keygen_p(KEM768, d, z)
}
pub fn mlkem768_encaps(ek: &[u8], m: &[u8; 32]) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    mlkem_encaps_p(KEM768, ek, m)
}
pub fn mlkem768_decaps(dk: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    mlkem_decaps_p(KEM768, dk, ct)
}

pub fn mlkem1024_keygen(d: &[u8; 32], z: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    mlkem_keygen_p(KEM1024, d, z)
}
pub fn mlkem1024_encaps(ek: &[u8], m: &[u8; 32]) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    mlkem_encaps_p(KEM1024, ek, m)
}
pub fn mlkem1024_decaps(dk: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    mlkem_decaps_p(KEM1024, dk, ct)
}

// ── FIPS 204: ML-DSA-65 (k=6,l=5) & ML-DSA-87 (k=8,l=7) + ctx ──────────────

pub const MLDSA65_PK_LEN: usize = 1952;
pub const MLDSA65_SK_LEN: usize = 4032;
pub const MLDSA65_SIG_LEN: usize = 3309;

pub const MLDSA87_PK_LEN: usize = 2592;
pub const MLDSA87_SK_LEN: usize = 4896;
pub const MLDSA87_SIG_LEN: usize = 4627;

const DSA_Q: i64 = 8_380_417;
const DSA_G1: i32 = 1 << 19;
const DSA_G2: i32 = (8_380_417 - 1) / 32;
type DsaPoly = [i32; 256];

#[derive(Clone, Copy)]
struct DsaParams {
    k: usize,
    l: usize,
    eta: i32,
    s_bits: usize,
    s_bytes: usize,
    tau: usize,
    beta: i32,
    omega: usize,
    c_len: usize,
    pk_len: usize,
    sk_len: usize,
    sig_len: usize,
}

const DSA65: DsaParams = DsaParams {
    k: 6,
    l: 5,
    eta: 4,
    s_bits: 4,
    s_bytes: 128,
    tau: 49,
    beta: 196,
    omega: 55,
    c_len: 48,
    pk_len: MLDSA65_PK_LEN,
    sk_len: MLDSA65_SK_LEN,
    sig_len: MLDSA65_SIG_LEN,
};

const DSA87: DsaParams = DsaParams {
    k: 8,
    l: 7,
    eta: 2,
    s_bits: 3,
    s_bytes: 96,
    tau: 60,
    beta: 120,
    omega: 75,
    c_len: 64,
    pk_len: MLDSA87_PK_LEN,
    sk_len: MLDSA87_SK_LEN,
    sig_len: MLDSA87_SIG_LEN,
};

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

fn dsa_expand_s(rho_p: &[u8; 64], nonce: u16, eta: i32) -> DsaPoly {
    let mut buf = [0u8; 272];
    shake256_p(&[rho_p, &nonce.to_le_bytes()], &mut buf);
    let (mut p, mut k) = ([0i32; 256], 0usize);
    let limit = if eta == 2 { 15u8 } else { 9u8 };
    for &b in &buf {
        for nib in [b & 0x0f, b >> 4] {
            if nib < limit && k < 256 {
                let v = if eta == 2 { nib % 5 } else { nib };
                p[k] = dsa_mod(i64::from(eta) - i64::from(v));
                k += 1;
            }
        }
    }
    zeroize_bytes(&mut buf);
    p
}

fn dsa_expand_mask(rho_pp: &[u8; 64], nonce: u16) -> DsaPoly {
    let mut buf = [0u8; 640];
    shake256_p(&[rho_pp, &nonce.to_le_bytes()], &mut buf);
    let vals = unpack_bits(&buf, 256, 20);
    zeroize_bytes(&mut buf);
    let mut p = [0i32; 256];
    for i in 0..256 {
        p[i] = dsa_mod(i64::from(DSA_G1) - i64::from(vals[i]));
    }
    p
}

fn dsa_sample_ball(c_tilde: &[u8], tau: usize) -> DsaPoly {
    let mut buf = [0u8; 272];
    shake256_p(&[c_tilde], &mut buf);
    let mut signs = u64::from_le_bytes(buf[..8].try_into().unwrap_or([0; 8]));
    let (mut c, mut pos) = ([0i32; 256], 8usize);
    for i in (256 - tau)..256 {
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

fn mldsa_keygen_p(dp: DsaParams, seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let mut exp = [0u8; 128];
    shake256_p(&[seed, &[dp.k as u8, dp.l as u8]], &mut exp);
    let (mut rho, mut rho_p) = ([0u8; 32], [0u8; 64]);
    rho.copy_from_slice(&exp[..32]);
    rho_p.copy_from_slice(&exp[32..96]);
    let mut s1 = vec![[0i32; 256]; dp.l];
    let mut s1h = vec![[0i32; 256]; dp.l];
    for i in 0..dp.l {
        s1[i] = dsa_expand_s(&rho_p, i as u16, dp.eta);
        s1h[i] = s1[i];
        dsa_ntt(&mut s1h[i]);
    }
    let mut s2 = vec![[0i32; 256]; dp.k];
    let mut t1 = vec![[0u32; 256]; dp.k];
    let mut t0 = vec![[0i32; 256]; dp.k];
    for i in 0..dp.k {
        s2[i] = dsa_expand_s(&rho_p, (dp.l + i) as u16, dp.eta);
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
    let mut pk = Vec::with_capacity(dp.pk_len);
    pk.extend_from_slice(&rho);
    for row in &t1 {
        pack_bits(row, 10, &mut pk);
    }
    let mut tr = [0u8; 64];
    shake256_p(&[&pk], &mut tr);
    let mut sk = Vec::with_capacity(dp.sk_len);
    sk.extend_from_slice(&rho);
    sk.extend_from_slice(&exp[96..128]);
    sk.extend_from_slice(&tr);
    for p in &s1 {
        dsa_pack_p(p, dp.s_bits, dp.eta, &mut sk);
    }
    for p in &s2 {
        dsa_pack_p(p, dp.s_bits, dp.eta, &mut sk);
    }
    for p in &t0 {
        dsa_pack_p(p, 13, 1 << 12, &mut sk);
    }
    zeroize_bytes(&mut exp);
    zeroize_bytes(&mut rho_p);
    for poly in s1
        .iter_mut()
        .chain(s1h.iter_mut())
        .chain(s2.iter_mut())
        .chain(t0.iter_mut())
    {
        zeroize_i32(poly);
    }
    (pk, sk)
}

fn dsa_enc_w1(w1: &[[u32; 256]]) -> Vec<u8> {
    let mut o = Vec::with_capacity(w1.len() * 128);
    for r in w1 {
        pack_bits(r, 4, &mut o);
    }
    o
}

#[allow(clippy::too_many_arguments)]
fn dsa_try_sign_p(
    dp: DsaParams,
    rho: &[u8; 32],
    mu: &[u8; 64],
    rho_pp: &[u8; 64],
    s1h: &[DsaPoly],
    s2h: &[DsaPoly],
    t0h: &[DsaPoly],
    kappa: u16,
) -> Option<Vec<u8>> {
    let mut y = vec![[0i32; 256]; dp.l];
    let mut yh = vec![[0i32; 256]; dp.l];
    for i in 0..dp.l {
        y[i] = dsa_expand_mask(rho_pp, kappa + i as u16);
        yh[i] = y[i];
        dsa_ntt(&mut yh[i]);
    }
    let mut w = vec![[0i32; 256]; dp.k];
    let mut w1 = vec![[0u32; 256]; dp.k];
    for i in 0..dp.k {
        for (j, yhj) in yh.iter().enumerate() {
            w[i] = dsa_add(&w[i], &dsa_mul(&dsa_expand_a(rho, i as u8, j as u8), yhj));
        }
        dsa_inv_ntt(&mut w[i]);
        for n in 0..256 {
            w1[i][n] = dsa_decomp(w[i][n]).0 as u32;
        }
    }
    let mut c_tilde = vec![0u8; dp.c_len];
    shake256_p(&[mu, &dsa_enc_w1(&w1)], &mut c_tilde);
    let mut ch = dsa_sample_ball(&c_tilde, dp.tau);
    dsa_ntt(&mut ch);
    let mut z = vec![[0i32; 256]; dp.l];
    let mut ok = true;
    for i in 0..dp.l {
        let mut cs1 = dsa_mul(&ch, &s1h[i]);
        dsa_inv_ntt(&mut cs1);
        z[i] = dsa_add(&y[i], &cs1);
        if dsa_inf(&z[i]) >= DSA_G1 - dp.beta {
            ok = false;
            break;
        }
    }
    let mut hints = vec![0u8; dp.omega + dp.k];
    if ok {
        ok = dsa_build_hints(dp, &ch, &w, s2h, t0h, &mut hints);
    }
    for poly in y.iter_mut().chain(yh.iter_mut()) {
        zeroize_i32(poly);
    }
    if !ok {
        return None;
    }
    let mut sig = Vec::with_capacity(dp.sig_len);
    sig.extend_from_slice(&c_tilde);
    for p in &z {
        dsa_pack_p(p, 20, DSA_G1, &mut sig);
    }
    sig.extend_from_slice(&hints);
    Some(sig)
}

fn dsa_build_hints(
    dp: DsaParams,
    ch: &DsaPoly,
    w: &[DsaPoly],
    s2h: &[DsaPoly],
    t0h: &[DsaPoly],
    hints: &mut [u8],
) -> bool {
    let mut hi = 0usize;
    for i in 0..dp.k {
        let (mut cs2, mut ct0) = (dsa_mul(ch, &s2h[i]), dsa_mul(ch, &t0h[i]));
        dsa_inv_ntt(&mut cs2);
        dsa_inv_ntt(&mut ct0);
        if dsa_inf(&ct0) >= DSA_G2 {
            return false;
        }
        let r = dsa_sub(&w[i], &cs2);
        for n in 0..256 {
            let (r1, r0) = dsa_decomp(r[n]);
            if r0.abs() >= DSA_G2 - dp.beta {
                return false;
            }
            if r1 != dsa_decomp(dsa_mod(i64::from(r[n]) + i64::from(ct0[n]))).0 {
                if hi >= dp.omega {
                    return false;
                }
                hints[hi] = n as u8;
                hi += 1;
            }
        }
        hints[dp.omega + i] = hi as u8;
    }
    true
}

fn mldsa_sign_p(dp: DsaParams, sk: &[u8], msg: &[u8], ctx: &[u8]) -> Result<Vec<u8>, &'static str> {
    if sk.len() != dp.sk_len || ctx.len() > 255 {
        return Err(prpl_diag::stdlib::PQC_MLDSA_INVALID_SK_LEN);
    }
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&sk[..32]);
    let mut s1h = vec![[0i32; 256]; dp.l];
    let mut s2h = vec![[0i32; 256]; dp.k];
    let mut t0h = vec![[0i32; 256]; dp.k];
    let mut off = 128usize;
    for p in &mut s1h {
        *p = dsa_unpack_p(&sk[off..off + dp.s_bytes], dp.s_bits, dp.eta);
        dsa_ntt(p);
        off += dp.s_bytes;
    }
    for p in &mut s2h {
        *p = dsa_unpack_p(&sk[off..off + dp.s_bytes], dp.s_bits, dp.eta);
        dsa_ntt(p);
        off += dp.s_bytes;
    }
    for p in &mut t0h {
        *p = dsa_unpack_p(&sk[off..off + 416], 13, 1 << 12);
        dsa_ntt(p);
        off += 416;
    }
    let (mut mu, mut rho_pp) = ([0u8; 64], [0u8; 64]);
    let hdr = [0u8, ctx.len() as u8];
    shake256_p(&[&sk[64..128], &hdr, ctx, msg], &mut mu);
    shake256_p(&[&sk[32..64], &[0u8; 32], &mu], &mut rho_pp);
    let mut res = Err(prpl_diag::stdlib::PQC_MLDSA_REJECTION_EXHAUSTED);
    for att in 0u16..512 {
        if let Some(sig) =
            dsa_try_sign_p(dp, &rho, &mu, &rho_pp, &s1h, &s2h, &t0h, att * dp.l as u16)
        {
            res = Ok(sig);
            break;
        }
    }
    zeroize_bytes(&mut rho_pp);
    for poly in s1h.iter_mut().chain(s2h.iter_mut()).chain(t0h.iter_mut()) {
        zeroize_i32(poly);
    }
    res
}

fn dsa_dec_hints_p(dp: DsaParams, hb: &[u8]) -> Option<Vec<[u8; 256]>> {
    let mut h = vec![[0u8; 256]; dp.k];
    let mut k = 0usize;
    for i in 0..dp.k {
        let end = hb[dp.omega + i] as usize;
        if end < k || end > dp.omega {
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
    if hb[k..dp.omega].iter().any(|&b| b != 0) {
        return None;
    }
    Some(h)
}

fn mldsa_verify_p(dp: DsaParams, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    if pk.len() != dp.pk_len || sig.len() != dp.sig_len || ctx.len() > 255 {
        return false;
    }
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&pk[..32]);
    let c_tilde = &sig[..dp.c_len];
    let Some(hints) = dsa_dec_hints_p(dp, &sig[dp.c_len + dp.l * 640..]) else {
        return false;
    };
    let mut zh = vec![[0i32; 256]; dp.l];
    for i in 0..dp.l {
        zh[i] = dsa_unpack_p(
            &sig[dp.c_len + i * 640..dp.c_len + (i + 1) * 640],
            20,
            DSA_G1,
        );
        if dsa_inf(&zh[i]) >= DSA_G1 - dp.beta {
            return false;
        }
        dsa_ntt(&mut zh[i]);
    }
    let (mut tr, mut mu) = ([0u8; 64], [0u8; 64]);
    let hdr = [0u8, ctx.len() as u8];
    shake256_p(&[pk], &mut tr);
    shake256_p(&[&tr, &hdr, ctx, msg], &mut mu);
    let mut ch = dsa_sample_ball(c_tilde, dp.tau);
    dsa_ntt(&mut ch);
    let mut w1 = vec![[0u32; 256]; dp.k];
    for i in 0..dp.k {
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
    let mut chk = vec![0u8; dp.c_len];
    shake256_p(&[&mu, &dsa_enc_w1(&w1)], &mut chk);
    ct_eq(c_tilde, &chk)
}

pub fn mldsa65_keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    mldsa_keygen_p(DSA65, seed)
}
pub fn mldsa65_sign(sk: &[u8], msg: &[u8]) -> Result<Vec<u8>, &'static str> {
    mldsa_sign_p(DSA65, sk, msg, b"")
}
pub fn mldsa65_sign_ctx(sk: &[u8], msg: &[u8], ctx: &[u8]) -> Result<Vec<u8>, &'static str> {
    mldsa_sign_p(DSA65, sk, msg, ctx)
}
pub fn mldsa65_verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    mldsa_verify_p(DSA65, pk, msg, b"", sig)
}
pub fn mldsa65_verify_ctx(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    mldsa_verify_p(DSA65, pk, msg, ctx, sig)
}

pub fn mldsa87_keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    mldsa_keygen_p(DSA87, seed)
}
pub fn mldsa87_sign(sk: &[u8], msg: &[u8]) -> Result<Vec<u8>, &'static str> {
    mldsa_sign_p(DSA87, sk, msg, b"")
}
pub fn mldsa87_sign_ctx(sk: &[u8], msg: &[u8], ctx: &[u8]) -> Result<Vec<u8>, &'static str> {
    mldsa_sign_p(DSA87, sk, msg, ctx)
}
pub fn mldsa87_verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    mldsa_verify_p(DSA87, pk, msg, b"", sig)
}
pub fn mldsa87_verify_ctx(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    mldsa_verify_p(DSA87, pk, msg, ctx, sig)
}
