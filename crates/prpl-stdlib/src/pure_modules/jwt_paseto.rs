#![forbid(unsafe_code)]
//! Pure-Rust Asymmetric `EdDSA` JWT (RFC 8037), JWKS (RFC 7517), and PASETO v4 (v4.public & v4.local).
//! Zero external dependencies; compiles standalone with `rustc --edition 2021 --test`.

// ── Constant-Time & Base64url (No Padding) ─────────────────────────────────

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (&x, &y)| acc | (x ^ y)) == 0
}

const B64U: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64u_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(B64U[((n >> 18) & 63) as usize] as char);
        out.push(B64U[((n >> 12) & 63) as usize] as char);
        if c.len() > 1 {
            out.push(B64U[((n >> 6) & 63) as usize] as char);
        }
        if c.len() > 2 {
            out.push(B64U[(n & 63) as usize] as char);
        }
    }
    out
}

fn b64u_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some(u32::from(b - b'A')),
        b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

#[allow(clippy::cast_possible_truncation)]
pub fn b64u_decode(s: &str) -> Result<Vec<u8>, &'static str> {
    let b = s.as_bytes();
    if b.len() % 4 == 1 {
        return Err(prpl_diag::stdlib::B64U_INVALID_LEN);
    }
    let mut out = Vec::with_capacity((b.len() * 3) / 4);
    for c in b.chunks(4) {
        let v0 = b64u_val(c[0]).ok_or(prpl_diag::stdlib::B64U_BAD_CHAR)?;
        let v1 = b64u_val(c[1]).ok_or(prpl_diag::stdlib::B64U_BAD_CHAR)?;
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if let Some(&c2) = c.get(2) {
            let v2 = b64u_val(c2).ok_or(prpl_diag::stdlib::B64U_BAD_CHAR)?;
            out.push((((v1 & 0x0f) << 4) | (v2 >> 2)) as u8);
            if let Some(&c3) = c.get(3) {
                let v3 = b64u_val(c3).ok_or(prpl_diag::stdlib::B64U_BAD_CHAR)?;
                out.push((((v2 & 0x03) << 6) | v3) as u8);
            }
        }
    }
    Ok(out)
}

// ── FIPS 180-4 SHA-512 ─────────────────────────────────────────────────────

const SHA512_K: [u64; 80] = [
    0x428a_2f98_d728_ae22,
    0x7137_4491_23ef_65cd,
    0xb5c0_fbcf_ec4d_3b2f,
    0xe9b5_dba5_8189_dbbc,
    0x3956_c25b_f348_b538,
    0x59f1_11f1_b605_d019,
    0x923f_82a4_af19_4f9b,
    0xab1c_5ed5_da6d_8118,
    0xd807_aa98_a303_0242,
    0x1283_5b01_4570_6fbe,
    0x2431_85be_4ee4_b28c,
    0x550c_7dc3_d5ff_b4e2,
    0x72be_5d74_f27b_896f,
    0x80de_b1fe_3b16_96b1,
    0x9bdc_06a7_25c7_1235,
    0xc19b_f174_cf69_2694,
    0xe49b_69c1_9ef1_4ad2,
    0xefbe_4786_384f_25e3,
    0x0fc1_9dc6_8b8c_d5b5,
    0x240c_a1cc_77ac_9c65,
    0x2de9_2c6f_592b_0275,
    0x4a74_84aa_6ea6_e483,
    0x5cb0_a9dc_bd41_fbd4,
    0x76f9_88da_8311_53b5,
    0x983e_5152_ee66_dfab,
    0xa831_c66d_2db4_3210,
    0xb003_27c8_98fb_213f,
    0xbf59_7fc7_beef_0ee4,
    0xc6e0_0bf3_3da8_8fc2,
    0xd5a7_9147_930a_a725,
    0x06ca_6351_e003_826f,
    0x1429_2967_0a0e_6e70,
    0x27b7_0a85_46d2_2ffc,
    0x2e1b_2138_5c26_c926,
    0x4d2c_6dfc_5ac4_2aed,
    0x5338_0d13_9d95_b3df,
    0x650a_7354_8baf_63de,
    0x766a_0abb_3c77_b2a8,
    0x81c2_c92e_47ed_aee6,
    0x9272_2c85_1482_353b,
    0xa2bf_e8a1_4cf1_0364,
    0xa81a_664b_bc42_3001,
    0xc24b_8b70_d0f8_9791,
    0xc76c_51a3_0654_be30,
    0xd192_e819_d6ef_5218,
    0xd699_0624_5565_a910,
    0xf40e_3585_5771_202a,
    0x106a_a070_32bb_d1b8,
    0x19a4_c116_b8d2_d0c8,
    0x1e37_6c08_5141_ab53,
    0x2748_774c_df8e_eb99,
    0x34b0_bcb5_e19b_48a8,
    0x391c_0cb3_c5c9_5a63,
    0x4ed8_aa4a_e341_8acb,
    0x5b9c_ca4f_7763_e373,
    0x682e_6ff3_d6b2_b8a3,
    0x748f_82ee_5def_b2fc,
    0x78a5_636f_4317_2f60,
    0x84c8_7814_a1f0_ab72,
    0x8cc7_0208_1a64_39ec,
    0x90be_fffa_2363_1e28,
    0xa450_6ceb_de82_bde9,
    0xbef9_a3f7_b2c6_7915,
    0xc671_78f2_e372_532b,
    0xca27_3ece_ea26_619c,
    0xd186_b8c7_21c0_c207,
    0xeada_7dd6_cde0_eb1e,
    0xf57d_4f7f_ee6e_d178,
    0x06f0_67aa_7217_6fba,
    0x0a63_7dc5_a2c8_98a6,
    0x113f_9804_bef9_0dae,
    0x1b71_0b35_131c_471b,
    0x28db_77f5_2304_7d84,
    0x32ca_ab7b_40c7_2493,
    0x3c9e_be0a_15c9_bebc,
    0x431d_67c4_9c10_0d4c,
    0x4cc5_d4be_cb3e_42b6,
    0x597f_299c_fc65_7e2a,
    0x5fcb_6fab_3ad6_faec,
    0x6c44_198c_4a47_5817,
];

fn sha512(data: &[u8]) -> [u8; 64] {
    let mut h: [u64; 8] = [
        0x6a09_e667_f3bc_c908,
        0xbb67_ae85_84ca_a73b,
        0x3c6e_f372_fe94_f82b,
        0xa54f_f53a_5f1d_36f1,
        0x510e_527f_ade6_82d1,
        0x9b05_688c_2b3e_6c1f,
        0x1f83_d9ab_fb41_bd6b,
        0x5be0_cd19_137e_2179,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 128 != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u128) * 8).to_be_bytes());
    for blk in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes(blk[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut s = h;
        for i in 0..80 {
            let s1 = s[4].rotate_right(14) ^ s[4].rotate_right(18) ^ s[4].rotate_right(41);
            let ch = (s[4] & s[5]) ^ ((!s[4]) & s[6]);
            let t1 = s[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA512_K[i])
                .wrapping_add(w[i]);
            let s0 = s[0].rotate_right(28) ^ s[0].rotate_right(34) ^ s[0].rotate_right(39);
            let maj = (s[0] & s[1]) ^ (s[0] & s[2]) ^ (s[1] & s[2]);
            let t2 = s0.wrapping_add(maj);
            s = [
                t1.wrapping_add(t2),
                s[0],
                s[1],
                s[2],
                s[3].wrapping_add(t1),
                s[4],
                s[5],
                s[6],
            ];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(s[i]);
        }
    }
    let mut out = [0u8; 64];
    for i in 0..8 {
        out[i * 8..i * 8 + 8].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

// ── RFC 8032 Ed25519 ───────────────────────────────────────────────────────

type Fe = [i64; 16];
const FE_0: Fe = [0; 16];
const FE_1: Fe = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const ED_D: Fe = [
    0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079, 0x8cc7,
    0xfe73, 0x2b6f, 0x6cee, 0x5203,
];
const ED_D2: Fe = [
    0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2, 0x198e,
    0xfce7, 0x56df, 0xd9dc, 0x2406,
];
const ED_X: Fe = [
    0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231, 0xc0a4,
    0x53fe, 0xcd6e, 0x36d3, 0x2169,
];
const ED_Y: Fe = [
    0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
    0x6666, 0x6666, 0x6666, 0x6666,
];
const ED_I: Fe = [
    0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099, 0x2b4d,
    0xdf0b, 0x4fc1, 0x2480, 0x2b83,
];
const ED_L: [i64; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

fn fe_car(o: &mut Fe) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        if i < 15 {
            o[i + 1] += c - 1;
        } else {
            o[0] += 38 * (c - 1);
        }
        o[i] -= c << 16;
    }
}

fn fe_add(a: Fe, b: Fe) -> Fe {
    let mut o = [0; 16];
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}
fn fe_sub(a: Fe, b: Fe) -> Fe {
    let mut o = [0; 16];
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}
fn fe_mul(a: Fe, b: Fe) -> Fe {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a[i] * b[j];
        }
    }
    let mut o = [0i64; 16];
    for i in 0..15 {
        o[i] = t[i] + 38 * t[i + 16];
    }
    o[15] = t[15];
    fe_car(&mut o);
    fe_car(&mut o);
    o
}
fn fe_sq(a: Fe) -> Fe {
    fe_mul(a, a)
}
fn fe_inv(a: Fe) -> Fe {
    let mut c = a;
    for i in (0..254).rev() {
        c = fe_sq(c);
        if i != 2 && i != 4 {
            c = fe_mul(c, a);
        }
    }
    c
}
fn fe_pow2523(a: Fe) -> Fe {
    let mut c = a;
    for i in (0..251).rev() {
        c = fe_sq(c);
        if i != 1 {
            c = fe_mul(c, a);
        }
    }
    c
}

#[allow(clippy::cast_sign_loss)]
fn fe_pack(mut t: Fe) -> [u8; 32] {
    fe_car(&mut t);
    fe_car(&mut t);
    fe_car(&mut t);
    let mut m = [0i64; 16];
    for _ in 0..2 {
        m[0] = t[0] - 0xffed;
        for i in 1..15 {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        let mask = ((m[15] >> 16) & 1) - 1;
        m[14] &= 0xffff;
        for i in 0..16 {
            t[i] ^= mask & (t[i] ^ m[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..16 {
        out[2 * i] = (t[i] & 0xff) as u8;
        out[2 * i + 1] = ((t[i] >> 8) & 0xff) as u8;
    }
    out
}

fn fe_unpack(b: &[u8; 32]) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = i64::from(b[2 * i]) + (i64::from(b[2 * i + 1]) << 8);
    }
    o[15] &= 0x7fff;
    o
}

#[allow(clippy::many_single_char_names)]
fn ed_add(p: &[Fe; 4], q: &[Fe; 4]) -> [Fe; 4] {
    let a = fe_mul(fe_sub(p[1], p[0]), fe_sub(q[1], q[0]));
    let b = fe_mul(fe_add(p[1], p[0]), fe_add(q[1], q[0]));
    let c = fe_mul(fe_mul(p[3], q[3]), ED_D2);
    let d = fe_mul(fe_mul(p[2], q[2]), fe_add(FE_1, FE_1));
    let (e, f, g, h) = (fe_sub(b, a), fe_sub(d, c), fe_add(d, c), fe_add(b, a));
    [fe_mul(e, f), fe_mul(g, h), fe_mul(f, g), fe_mul(e, h)]
}

fn ed_smult(base: &[Fe; 4], s: &[u8; 32]) -> [Fe; 4] {
    let mut p = [FE_0, FE_1, FE_1, FE_0];
    let mut q = *base;
    for i in (0..256).rev() {
        let bit = i64::from((s[i / 8] >> (i & 7)) & 1);
        let mask = -bit;
        for k in 0..4 {
            for j in 0..16 {
                let d = mask & (p[k][j] ^ q[k][j]);
                p[k][j] ^= d;
                q[k][j] ^= d;
            }
        }
        q = ed_add(&q, &p);
        p = ed_add(&p, &p);
        for k in 0..4 {
            for j in 0..16 {
                let d = mask & (p[k][j] ^ q[k][j]);
                p[k][j] ^= d;
                q[k][j] ^= d;
            }
        }
    }
    p
}

fn ed_base(s: &[u8; 32]) -> [Fe; 4] {
    ed_smult(&[ED_X, ED_Y, FE_1, fe_mul(ED_X, ED_Y)], s)
}

fn ed_pack(p: &[Fe; 4]) -> [u8; 32] {
    let zi = fe_inv(p[2]);
    let tx = fe_mul(p[0], zi);
    let mut r = fe_pack(fe_mul(p[1], zi));
    r[31] ^= (fe_pack(tx)[0] & 1) << 7;
    r
}

fn ed_unpack(b: &[u8; 32]) -> Option<[Fe; 4]> {
    let y = fe_unpack(b);
    let num = fe_sub(fe_sq(y), FE_1);
    let den = fe_add(fe_mul(fe_sq(y), ED_D), FE_1);
    let d2 = fe_sq(den);
    let d4 = fe_sq(d2);
    let mut x = fe_mul(
        fe_mul(num, fe_mul(d2, den)),
        fe_pow2523(fe_mul(num, fe_mul(d4, fe_mul(d2, den)))),
    );
    let chk = fe_mul(fe_sq(x), den);
    if !ct_eq(&fe_pack(chk), &fe_pack(num)) {
        x = fe_mul(x, ED_I);
    }
    if !ct_eq(&fe_pack(fe_mul(fe_sq(x), den)), &fe_pack(num)) {
        return None;
    }
    if (fe_pack(x)[0] & 1) != (b[31] >> 7) {
        x = fe_sub(FE_0, x);
    }
    Some([x, y, FE_1, fe_mul(x, y)])
}

#[allow(clippy::cast_sign_loss)]
fn ed_mod_l(x: &mut [i64; 64]) -> [u8; 32] {
    for i in (32..64).rev() {
        let mut carry = 0i64;
        for j in (i - 32)..(i - 12) {
            x[j] += carry - 16 * x[i] * ED_L[j - (i - 32)];
            carry = (x[j] + 128) >> 8;
            x[j] -= carry << 8;
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    let mut carry = 0i64;
    for j in 0..32 {
        x[j] += carry - (x[31] >> 4) * ED_L[j];
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for j in 0..32 {
        x[j] -= carry * ED_L[j];
    }
    let mut r = [0u8; 32];
    for i in 0..32 {
        x[i + 1] += x[i] >> 8;
        r[i] = (x[i] & 255) as u8;
    }
    r
}

fn ed_reduce(h: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for i in 0..64 {
        x[i] = i64::from(h[i]);
    }
    ed_mod_l(&mut x)
}

pub fn ed25519_pubkey(seed: &[u8; 32]) -> [u8; 32] {
    let mut d = sha512(seed);
    d[0] &= 0xf8;
    d[31] = (d[31] & 0x7f) | 0x40;
    let mut s = [0u8; 32];
    s.copy_from_slice(&d[..32]);
    ed_pack(&ed_base(&s))
}

pub fn ed25519_sign(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let mut d = sha512(seed);
    d[0] &= 0xf8;
    d[31] = (d[31] & 0x7f) | 0x40;
    let mut s = [0u8; 32];
    s.copy_from_slice(&d[..32]);
    let pk = ed_pack(&ed_base(&s));
    let mut buf = Vec::with_capacity(64 + msg.len());
    buf.extend_from_slice(&d[32..]);
    buf.extend_from_slice(msg);
    let r_red = ed_reduce(&sha512(&buf));
    let r_enc = ed_pack(&ed_base(&r_red));
    buf.clear();
    buf.extend_from_slice(&r_enc);
    buf.extend_from_slice(&pk);
    buf.extend_from_slice(msg);
    let k_red = ed_reduce(&sha512(&buf));
    let mut x = [0i64; 64];
    for i in 0..32 {
        x[i] = i64::from(r_red[i]);
    }
    for i in 0..32 {
        for j in 0..32 {
            x[i + j] += i64::from(k_red[i]) * i64::from(d[j]);
        }
    }
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_enc);
    sig[32..].copy_from_slice(&ed_mod_l(&mut x));
    sig
}

pub fn ed25519_verify(pk: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let Some(mut a) = ed_unpack(pk) else {
        return false;
    };
    let mut buf = Vec::with_capacity(64 + msg.len());
    buf.extend_from_slice(&sig[..32]);
    buf.extend_from_slice(pk);
    buf.extend_from_slice(msg);
    let h_red = ed_reduce(&sha512(&buf));
    a[0] = fe_sub(FE_0, a[0]);
    a[3] = fe_sub(FE_0, a[3]);
    let mut s = [0u8; 32];
    s.copy_from_slice(&sig[32..]);
    let chk = ed_pack(&ed_add(&ed_smult(&a, &h_red), &ed_base(&s)));
    ct_eq(&chk, &sig[..32])
}

// ── RFC 7693 Keyed BLAKE2b & XChaCha20 (for PASETO v4.local) ──────────────

const B2B_IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];
const B2B_SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

#[allow(clippy::many_single_char_names)]
fn b2b_g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

#[allow(clippy::many_single_char_names, clippy::cast_possible_truncation)]
fn b2b_compress(h: &mut [u64; 8], blk: &[u8; 128], t: u128, last: bool) {
    let mut m = [0u64; 16];
    for i in 0..16 {
        m[i] = u64::from_le_bytes(blk[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
    }
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&B2B_IV);
    v[12] ^= t as u64;
    v[13] ^= (t >> 64) as u64;
    if last {
        v[14] = !v[14];
    }
    for r in 0..12 {
        let s = &B2B_SIGMA[r % 10];
        b2b_g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        b2b_g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        b2b_g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        b2b_g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        b2b_g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        b2b_g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        b2b_g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        b2b_g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

pub fn blake2b_keyed(key: &[u8], data: &[u8], out_len: usize) -> Vec<u8> {
    let mut h = B2B_IV;
    h[0] ^= 0x0101_0000 ^ ((key.len() as u64) << 8) ^ (out_len as u64);
    let mut buf = Vec::with_capacity(if key.is_empty() {
        data.len()
    } else {
        128 + data.len()
    });
    if !key.is_empty() {
        buf.extend_from_slice(key);
        buf.resize(128, 0);
    }
    buf.extend_from_slice(data);
    let mut pos = 0usize;
    while pos + 128 < buf.len() {
        let mut blk = [0u8; 128];
        blk.copy_from_slice(&buf[pos..pos + 128]);
        pos += 128;
        b2b_compress(&mut h, &blk, pos as u128, false);
    }
    let mut last = [0u8; 128];
    let rem = buf.len() - pos;
    last[..rem].copy_from_slice(&buf[pos..]);
    b2b_compress(&mut h, &last, buf.len() as u128, true);
    let mut full = [0u8; 64];
    for i in 0..8 {
        full[i * 8..i * 8 + 8].copy_from_slice(&h[i].to_le_bytes());
    }
    full[..out_len].to_vec()
}

#[allow(clippy::many_single_char_names)]
fn cc_qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn cc_rounds(s: &mut [u32; 16]) {
    for _ in 0..10 {
        cc_qr(s, 0, 4, 8, 12);
        cc_qr(s, 1, 5, 9, 13);
        cc_qr(s, 2, 6, 10, 14);
        cc_qr(s, 3, 7, 11, 15);
        cc_qr(s, 0, 5, 10, 15);
        cc_qr(s, 1, 6, 11, 12);
        cc_qr(s, 2, 7, 8, 13);
        cc_qr(s, 3, 4, 9, 14);
    }
}

#[allow(clippy::cast_possible_truncation)]
fn xchacha20_xor(key: &[u8; 32], nonce: &[u8; 24], data: &[u8]) -> Vec<u8> {
    let mut hs = [
        0x6170_7865_u32,
        0x3320_646e,
        0x7962_2d32,
        0x6b20_6574,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    for i in 0..8 {
        hs[4 + i] = u32::from_le_bytes(key[i * 4..i * 4 + 4].try_into().unwrap_or([0; 4]));
    }
    for i in 0..4 {
        hs[12 + i] = u32::from_le_bytes(nonce[i * 4..i * 4 + 4].try_into().unwrap_or([0; 4]));
    }
    cc_rounds(&mut hs);
    let mut base = [
        0x6170_7865_u32,
        0x3320_646e,
        0x7962_2d32,
        0x6b20_6574,
        hs[0],
        hs[1],
        hs[2],
        hs[3],
        hs[12],
        hs[13],
        hs[14],
        hs[15],
        0,
        0,
        u32::from_le_bytes(nonce[16..20].try_into().unwrap_or([0; 4])),
        u32::from_le_bytes(nonce[20..24].try_into().unwrap_or([0; 4])),
    ];
    let mut out = data.to_vec();
    for (bi, chunk) in out.chunks_mut(64).enumerate() {
        base[12] = bi as u32;
        let mut st = base;
        cc_rounds(&mut st);
        for i in 0..16 {
            st[i] = st[i].wrapping_add(base[i]);
        }
        for (i, b) in chunk.iter_mut().enumerate() {
            *b ^= ((st[i / 4] >> (8 * (i % 4))) & 0xff) as u8;
        }
    }
    out
}

// ── RFC 8037 EdDSA JWT & RFC 7517 JWKS ─────────────────────────────────────

pub fn jwt_eddsa_sign(payload_json: &str, seed: &[u8; 32]) -> String {
    jwt_eddsa_sign_with_header(r#"{"alg":"EdDSA","typ":"JWT"}"#, payload_json, seed)
}

pub fn jwt_eddsa_sign_with_header(header_json: &str, payload: &str, seed: &[u8; 32]) -> String {
    let signing_input = format!(
        "{}.{}",
        b64u_encode(header_json.as_bytes()),
        b64u_encode(payload.as_bytes())
    );
    let sig = ed25519_sign(seed, signing_input.as_bytes());
    format!("{signing_input}.{}", b64u_encode(&sig))
}

fn json_extract_str<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let pos = json.find(&pat)? + pat.len();
    let rest = json[pos..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    Some(&rest[..rest.find('"')?])
}

fn json_extract_u64(json: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let pos = json.find(&pat)? + pat.len();
    let rest = json[pos..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub fn jwt_eddsa_verify(token: &str, pk: &[u8; 32], now_unix: u64) -> Result<String, &'static str> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(prpl_diag::stdlib::JWT_INVALID_STRUCTURE);
    }
    let hdr = String::from_utf8(b64u_decode(parts[0])?)
        .map_err(|_| prpl_diag::stdlib::JWT_INVALID_HEADER_UTF8)?;
    if json_extract_str(&hdr, "alg") != Some("EdDSA") {
        return Err(prpl_diag::stdlib::JWT_UNSUPPORTED_ALG);
    }
    let sig_vec = b64u_decode(parts[2])?;
    if sig_vec.len() != 64 {
        return Err(prpl_diag::stdlib::JWT_INVALID_SIG_LEN);
    }
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_vec);
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    if !ed25519_verify(pk, signing_input.as_bytes(), &sig) {
        return Err(prpl_diag::stdlib::JWT_SIG_VERIFY_FAILED);
    }
    let payload = String::from_utf8(b64u_decode(parts[1])?)
        .map_err(|_| prpl_diag::stdlib::JWT_INVALID_PAYLOAD_UTF8)?;
    if now_unix > 0
        && let Some(exp) = json_extract_u64(&payload, "exp")
        && now_unix >= exp
    {
        return Err(prpl_diag::stdlib::JWT_TOKEN_EXPIRED);
    }
    Ok(payload)
}

pub fn jwks_export_ed25519(kid: &str, pk: &[u8; 32]) -> String {
    format!(
        "{{\"keys\":[{{\"kty\":\"OKP\",\"crv\":\"Ed25519\",\"alg\":\"EdDSA\",\"use\":\"sig\",\"kid\":\"{kid}\",\"x\":\"{}\"}}]}}",
        b64u_encode(pk)
    )
}

pub fn jwks_lookup_ed25519(jwks_json: &str, kid: &str) -> Result<[u8; 32], &'static str> {
    let needle = format!("\"kid\":\"{kid}\"");
    let pos = jwks_json
        .find(&needle)
        .ok_or(prpl_diag::stdlib::JWKS_KID_NOT_FOUND)?;
    let start = jwks_json[..pos]
        .rfind('{')
        .ok_or(prpl_diag::stdlib::JWKS_MALFORMED_KEY_OBJ)?;
    let end = jwks_json[pos..]
        .find('}')
        .ok_or(prpl_diag::stdlib::JWKS_MALFORMED_KEY_OBJ)?
        + pos
        + 1;
    let obj = &jwks_json[start..end];
    if json_extract_str(obj, "kty") != Some("OKP")
        || json_extract_str(obj, "crv") != Some("Ed25519")
    {
        return Err(prpl_diag::stdlib::JWKS_NOT_OKP_ED25519);
    }
    let raw = b64u_decode(json_extract_str(obj, "x").ok_or(prpl_diag::stdlib::JWKS_MISSING_X)?)?;
    if raw.len() != 32 {
        return Err(prpl_diag::stdlib::JWKS_INVALID_X_LEN);
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&raw);
    Ok(pk)
}

pub fn jwks_verify_jwt(
    jwks_json: &str,
    kid: &str,
    token: &str,
    now_unix: u64,
) -> Result<String, &'static str> {
    let pk = jwks_lookup_ed25519(jwks_json, kid)?;
    jwt_eddsa_verify(token, &pk, now_unix)
}

// ── PASETO v4 (v4.public. & v4.local.) ─────────────────────────────────────

pub fn pae(pieces: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(pieces.len() as u64).to_le_bytes());
    for &p in pieces {
        out.extend_from_slice(&(p.len() as u64).to_le_bytes());
        out.extend_from_slice(p);
    }
    out
}

fn paseto_split(token: &str, header: &str) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
    let rest = token
        .strip_prefix(header)
        .ok_or(prpl_diag::stdlib::PASETO_INVALID_HEADER)?;
    let (body_b64, ftr) = match rest.split_once('.') {
        Some((b, f)) => (b, b64u_decode(f)?),
        None => (rest, Vec::new()),
    };
    Ok((b64u_decode(body_b64)?, ftr))
}

fn paseto_format(header: &str, body: &[u8], footer: &[u8]) -> String {
    if footer.is_empty() {
        format!("{header}{}", b64u_encode(body))
    } else {
        format!("{header}{}.{}", b64u_encode(body), b64u_encode(footer))
    }
}

pub fn paseto_v4_public_sign(
    seed: &[u8; 32],
    msg: &[u8],
    footer: &[u8],
    implicit: &[u8],
) -> String {
    let m2 = pae(&[b"v4.public.", msg, footer, implicit]);
    let sig = ed25519_sign(seed, &m2);
    let mut body = Vec::with_capacity(msg.len() + 64);
    body.extend_from_slice(msg);
    body.extend_from_slice(&sig);
    paseto_format("v4.public.", &body, footer)
}

pub fn paseto_v4_public_verify(
    pk: &[u8; 32],
    token: &str,
    implicit: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
    let (body, footer) = paseto_split(token, "v4.public.")?;
    if body.len() < 64 {
        return Err(prpl_diag::stdlib::PASETO_TRUNCATED_BODY);
    }
    let (msg, sig_s) = body.split_at(body.len() - 64);
    let mut sig = [0u8; 64];
    sig.copy_from_slice(sig_s);
    let m2 = pae(&[b"v4.public.", msg, &footer, implicit]);
    if !ed25519_verify(pk, &m2, &sig) {
        return Err(prpl_diag::stdlib::PASETO_INVALID_SIG);
    }
    Ok((msg.to_vec(), footer))
}

fn paseto_local_keys(key: &[u8; 32], nonce: &[u8; 32]) -> ([u8; 32], [u8; 24], [u8; 32]) {
    let mut enc_in = b"paseto-encryption-key".to_vec();
    enc_in.extend_from_slice(nonce);
    let tmp = blake2b_keyed(key, &enc_in, 56);
    let mut auth_in = b"paseto-auth-key-for-aead".to_vec();
    auth_in.extend_from_slice(nonce);
    let ak_v = blake2b_keyed(key, &auth_in, 32);
    let (mut ek, mut n2, mut ak) = ([0u8; 32], [0u8; 24], [0u8; 32]);
    ek.copy_from_slice(&tmp[..32]);
    n2.copy_from_slice(&tmp[32..56]);
    ak.copy_from_slice(&ak_v);
    (ek, n2, ak)
}

pub fn paseto_v4_local_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 32],
    msg: &[u8],
    footer: &[u8],
    implicit: &[u8],
) -> String {
    let (ek, n2, ak) = paseto_local_keys(key, nonce);
    let ct = xchacha20_xor(&ek, &n2, msg);
    let tag = blake2b_keyed(&ak, &pae(&[b"v4.local.", nonce, &ct, footer, implicit]), 32);
    let mut body = Vec::with_capacity(32 + ct.len() + 32);
    body.extend_from_slice(nonce);
    body.extend_from_slice(&ct);
    body.extend_from_slice(&tag);
    paseto_format("v4.local.", &body, footer)
}

pub fn paseto_v4_local_decrypt(
    key: &[u8; 32],
    token: &str,
    implicit: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
    let (body, footer) = paseto_split(token, "v4.local.")?;
    if body.len() < 64 {
        return Err(prpl_diag::stdlib::PASETO_TRUNCATED_BODY);
    }
    let mut nonce = [0u8; 32];
    nonce.copy_from_slice(&body[..32]);
    let ct = &body[32..body.len() - 32];
    let tag = &body[body.len() - 32..];
    let (ek, n2, ak) = paseto_local_keys(key, &nonce);
    let expected = blake2b_keyed(
        &ak,
        &pae(&[b"v4.local.", &nonce, ct, &footer, implicit]),
        32,
    );
    if !ct_eq(tag, &expected) {
        return Err(prpl_diag::stdlib::PASETO_AUTH_FAILED);
    }
    Ok((xchacha20_xor(&ek, &n2, ct), footer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc8037_official_eddsa_vector_and_jwks() {
        let seed_v = b64u_decode("nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A").unwrap();
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&seed_v);
        let pk = ed25519_pubkey(&seed);
        assert_eq!(
            b64u_encode(&pk),
            "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"
        );
        let tok =
            jwt_eddsa_sign_with_header(r#"{"alg":"EdDSA"}"#, "Example of Ed25519 signing", &seed);
        assert_eq!(
            tok,
            "eyJhbGciOiJFZERTQSJ9.RXhhbXBsZSBvZiBFZDI1NTE5IHNpZ25pbmc.hgyY0il_MGCjP0JzlnLWG1PPOt7-09PGcvMg3AIbQR6dWbhijcNR4ki4iylGjg5BhVsPt9g7sVvpAr_MuM0KAg"
        );
        assert_eq!(
            jwt_eddsa_verify(&tok, &pk, 0).unwrap(),
            "Example of Ed25519 signing"
        );
        let jwt = jwt_eddsa_sign(r#"{"sub":"alice","exp":2000}"#, &seed);
        let jwks = jwks_export_ed25519("k1", &pk);
        assert_eq!(
            jwks_verify_jwt(&jwks, "k1", &jwt, 1000).unwrap(),
            r#"{"sub":"alice","exp":2000}"#
        );
        assert!(jwks_verify_jwt(&jwks, "k1", &jwt, 2000).is_err());
        assert!(jwks_verify_jwt(&jwks, "missing", &jwt, 1000).is_err());
    }

    #[test]
    fn paseto_v4_public_and_local_roundtrip_and_tamper() {
        let (seed, key, nonce) = ([0x11u8; 32], [0x22u8; 32], [0x33u8; 32]);
        let pk = ed25519_pubkey(&seed);
        let ptok = paseto_v4_public_sign(&seed, b"{\"sub\":\"bob\"}", b"kid:1", b"ctx");
        assert!(ptok.starts_with("v4.public."));
        assert_eq!(
            paseto_v4_public_verify(&pk, &ptok, b"ctx").unwrap(),
            (b"{\"sub\":\"bob\"}".to_vec(), b"kid:1".to_vec())
        );
        assert!(paseto_v4_public_verify(&pk, &ptok, b"wrong").is_err());

        let ltok = paseto_v4_local_encrypt(&key, &nonce, b"secret-msg", b"ftr", b"imp");
        assert!(ltok.starts_with("v4.local."));
        assert_eq!(
            paseto_v4_local_decrypt(&key, &ltok, b"imp").unwrap(),
            (b"secret-msg".to_vec(), b"ftr".to_vec())
        );
        assert!(paseto_v4_local_decrypt(&key, &ltok, b"bad").is_err());
        let mut bad = ltok.into_bytes();
        bad[15] ^= 0x01;
        assert!(paseto_v4_local_decrypt(&key, &String::from_utf8(bad).unwrap(), b"imp").is_err());
    }
}
