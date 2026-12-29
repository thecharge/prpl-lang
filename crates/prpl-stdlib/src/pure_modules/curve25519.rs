//! Pure-Rust RFC 7748 X25519 and RFC 8032 Ed25519 over $\mathbb{F}_{2^{255}-19}$.

use super::crypto_ext::sha512_bytes;

#[derive(Clone, Copy, Debug)]
struct Fe([i64; 16]);

const FE_ZERO: Fe = Fe([0; 16]);
const FE_ONE: Fe = Fe([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
const FE_121665: Fe = Fe([0xdb41, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
const ED_D: Fe = Fe([
    0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079, 0x8cc7,
    0xfe73, 0x2b6f, 0x6cee, 0x5203,
]);
const ED_D2: Fe = Fe([
    0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2, 0x198e,
    0xfce7, 0x56df, 0xd9dc, 0x2406,
]);
const ED_X: Fe = Fe([
    0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231, 0xc0a4,
    0x53fe, 0xcd6e, 0x36d3, 0x2169,
]);
const ED_Y: Fe = Fe([
    0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
    0x6666, 0x6666, 0x6666, 0x6666,
]);
const SQRT_M1: Fe = Fe([
    0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099, 0x2b4d,
    0xdf0b, 0x4fc1, 0x2480, 0x2b83,
]);

const ED_L: [i64; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

fn fe_carry(o: &mut [i64; 16]) {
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

fn fe_from_bytes(b: &[u8; 32]) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = i64::from(b[2 * i]) + (i64::from(b[2 * i + 1]) << 8);
    }
    o[15] &= 0x7fff;
    Fe(o)
}

fn fe_to_bytes(a: Fe) -> [u8; 32] {
    let mut t = a.0;
    fe_carry(&mut t);
    fe_carry(&mut t);
    fe_carry(&mut t);
    let mut m = [0i64; 16];
    for _ in 0..2 {
        m[0] = t[0] - 0xffed;
        for i in 1..15 {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        let borrow = (m[15] >> 16) & 1;
        m[14] &= 0xffff;
        let mask = borrow - 1;
        for i in 0..16 {
            let diff = mask & (t[i] ^ m[i]);
            t[i] ^= diff;
        }
    }
    let mut out = [0u8; 32];
    for i in 0..16 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            out[2 * i] = (t[i] & 0xff) as u8;
            out[2 * i + 1] = ((t[i] >> 8) & 0xff) as u8;
        }
    }
    out
}

fn fe_add(a: Fe, b: Fe) -> Fe {
    let mut o = [0i64; 16];
    for (i, slot) in o.iter_mut().enumerate() {
        *slot = a.0[i] + b.0[i];
    }
    Fe(o)
}

fn fe_sub(a: Fe, b: Fe) -> Fe {
    let mut o = [0i64; 16];
    for (i, slot) in o.iter_mut().enumerate() {
        *slot = a.0[i] - b.0[i];
    }
    Fe(o)
}

fn fe_mul(a: Fe, b: Fe) -> Fe {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a.0[i] * b.0[j];
        }
    }
    let mut o = [0i64; 16];
    for i in 0..15 {
        o[i] = t[i] + 38 * t[i + 16];
    }
    o[15] = t[15];
    fe_carry(&mut o);
    fe_carry(&mut o);
    Fe(o)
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

fn fe_cswap(a: &mut Fe, b: &mut Fe, bit: u8) {
    let mask = -(i64::from(bit));
    for i in 0..16 {
        let t = mask & (a.0[i] ^ b.0[i]);
        a.0[i] ^= t;
        b.0[i] ^= t;
    }
}

/// RFC 7748 X25519 scalar multiplication on Curve25519.
#[allow(clippy::many_single_char_names)]
pub fn x25519_scalarmult(scalar: &[u8; 32], u_bytes: &[u8; 32]) -> [u8; 32] {
    let mut e = *scalar;
    e[0] &= 0xf8;
    e[31] &= 0x7f;
    e[31] |= 0x40;
    let x1 = fe_from_bytes(u_bytes);
    let mut x2 = FE_ONE;
    let mut z2 = FE_ZERO;
    let mut x3 = x1;
    let mut z3 = FE_ONE;
    let mut swap = 0u8;
    for t in (0..255).rev() {
        let kt = (e[t / 8] >> (t & 7)) & 1;
        swap ^= kt;
        fe_cswap(&mut x2, &mut x3, swap);
        fe_cswap(&mut z2, &mut z3, swap);
        swap = kt;
        let a = fe_add(x2, z2);
        let aa = fe_sq(a);
        let b = fe_sub(x2, z2);
        let bb = fe_sq(b);
        let diff = fe_sub(aa, bb);
        let c = fe_add(x3, z3);
        let d = fe_sub(x3, z3);
        let da = fe_mul(d, a);
        let cb = fe_mul(c, b);
        x3 = fe_sq(fe_add(da, cb));
        z3 = fe_mul(x1, fe_sq(fe_sub(da, cb)));
        x2 = fe_mul(aa, bb);
        z2 = fe_mul(diff, fe_add(aa, fe_mul(FE_121665, diff)));
    }
    fe_cswap(&mut x2, &mut x3, swap);
    fe_cswap(&mut z2, &mut z3, swap);
    fe_to_bytes(fe_mul(x2, fe_inv(z2)))
}

/// Derive X25519 public key from 32-byte private key.
pub fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    let mut base = [0u8; 32];
    base[0] = 9;
    x25519_scalarmult(secret, &base)
}

#[derive(Clone, Copy)]
struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

const POINT_ID: Point = Point {
    x: FE_ZERO,
    y: FE_ONE,
    z: FE_ONE,
    t: FE_ZERO,
};

fn point_base() -> Point {
    Point {
        x: ED_X,
        y: ED_Y,
        z: FE_ONE,
        t: fe_mul(ED_X, ED_Y),
    }
}

#[allow(clippy::many_single_char_names, clippy::trivially_copy_pass_by_ref)]
fn point_add(p: &Point, q: &Point) -> Point {
    let a = fe_mul(fe_sub(p.y, p.x), fe_sub(q.y, q.x));
    let b = fe_mul(fe_add(p.y, p.x), fe_add(q.y, q.x));
    let c = fe_mul(fe_mul(p.t, q.t), ED_D2);
    let d = fe_mul(fe_add(p.z, p.z), q.z);
    let e = fe_sub(b, a);
    let f = fe_sub(d, c);
    let g = fe_add(d, c);
    let h = fe_add(b, a);
    Point {
        x: fe_mul(e, f),
        y: fe_mul(g, h),
        z: fe_mul(f, g),
        t: fe_mul(e, h),
    }
}

fn point_cswap(p: &mut Point, q: &mut Point, bit: u8) {
    fe_cswap(&mut p.x, &mut q.x, bit);
    fe_cswap(&mut p.y, &mut q.y, bit);
    fe_cswap(&mut p.z, &mut q.z, bit);
    fe_cswap(&mut p.t, &mut q.t, bit);
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn point_scalarmult(q_in: &Point, s: &[u8; 32]) -> Point {
    let mut p = POINT_ID;
    let mut q = *q_in;
    for i in (0..256).rev() {
        let bit = (s[i / 8] >> (i & 7)) & 1;
        point_cswap(&mut p, &mut q, bit);
        q = point_add(&q, &p);
        p = point_add(&p, &p);
        point_cswap(&mut p, &mut q, bit);
    }
    p
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn point_pack(p: &Point) -> [u8; 32] {
    let zi = fe_inv(p.z);
    let tx = fe_to_bytes(fe_mul(p.x, zi));
    let mut ty = fe_to_bytes(fe_mul(p.y, zi));
    ty[31] ^= (tx[0] & 1) << 7;
    ty
}

fn point_unpack_neg(bytes: &[u8; 32]) -> Option<Point> {
    let y = fe_from_bytes(bytes);
    let y2 = fe_sq(y);
    let num = fe_sub(y2, FE_ONE);
    let den = fe_add(fe_mul(y2, ED_D), FE_ONE);
    let den2 = fe_sq(den);
    let den4 = fe_sq(den2);
    let den6 = fe_mul(den4, den2);
    let t = fe_mul(fe_mul(num, den6), den);
    let mut x = fe_mul(fe_mul(num, fe_mul(den2, den)), fe_pow2523(t));
    let check = fe_sub(fe_mul(fe_sq(x), den), num);
    if fe_to_bytes(check) != [0u8; 32] {
        x = fe_mul(x, SQRT_M1);
        let check2 = fe_sub(fe_mul(fe_sq(x), den), num);
        if fe_to_bytes(check2) != [0u8; 32] {
            return None;
        }
    }
    let xb = fe_to_bytes(x);
    if (xb[0] & 1) == (bytes[31] >> 7) {
        x = fe_sub(FE_ZERO, x);
    }
    Some(Point {
        x,
        y,
        z: FE_ONE,
        t: fe_mul(x, y),
    })
}

fn scalar_reduce(r: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for i in 0..64 {
        x[i] = i64::from(r[i]);
    }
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
    let mut out = [0u8; 32];
    for i in 0..32 {
        if i + 1 < 32 {
            x[i + 1] += x[i] >> 8;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            out[i] = (x[i] & 255) as u8;
        }
    }
    out
}

/// Derive the 32-byte Ed25519 public key from a 32-byte secret seed (RFC 8032).
pub fn ed25519_public(seed: &[u8; 32]) -> [u8; 32] {
    let mut h = sha512_bytes(seed);
    h[0] &= 0xf8;
    h[31] &= 0x3f;
    h[31] |= 0x40;
    let mut s = [0u8; 32];
    s.copy_from_slice(&h[..32]);
    let base = point_base();
    point_pack(&point_scalarmult(&base, &s))
}

/// Sign `msg` using RFC 8032 Ed25519 with a 32-byte secret seed.
pub fn ed25519_sign_raw(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let mut az = sha512_bytes(seed);
    az[0] &= 0xf8;
    az[31] &= 0x3f;
    az[31] |= 0x40;
    let mut a = [0u8; 32];
    a.copy_from_slice(&az[..32]);
    let base = point_base();
    let pk = point_pack(&point_scalarmult(&base, &a));
    let mut r_in = Vec::with_capacity(32 + msg.len());
    r_in.extend_from_slice(&az[32..64]);
    r_in.extend_from_slice(msg);
    let r = scalar_reduce(&sha512_bytes(&r_in));
    let big_r = point_pack(&point_scalarmult(&base, &r));
    let mut k_in = Vec::with_capacity(64 + msg.len());
    k_in.extend_from_slice(&big_r);
    k_in.extend_from_slice(&pk);
    k_in.extend_from_slice(msg);
    let hram = scalar_reduce(&sha512_bytes(&k_in));
    let mut s_acc = [0i64; 64];
    for i in 0..32 {
        s_acc[i] = i64::from(r[i]);
    }
    for i in 0..32 {
        for j in 0..32 {
            s_acc[i + j] += i64::from(hram[i]) * i64::from(a[j]);
        }
    }
    let mut s_bytes = [0u8; 64];
    let mut carry = 0i64;
    for i in 0..64 {
        let v = s_acc[i] + carry;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            s_bytes[i] = (v & 0xff) as u8;
        }
        carry = v >> 8;
    }
    let s = scalar_reduce(&s_bytes);
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&big_r);
    sig[32..64].copy_from_slice(&s);
    sig
}

/// Verify an RFC 8032 Ed25519 signature over `msg`.
pub fn ed25519_verify_raw(pk: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    if sig[63] & 0xe0 != 0 {
        return false;
    }
    let Some(neg_a) = point_unpack_neg(pk) else {
        return false;
    };
    let mut k_in = Vec::with_capacity(64 + msg.len());
    k_in.extend_from_slice(&sig[..32]);
    k_in.extend_from_slice(pk);
    k_in.extend_from_slice(msg);
    let hram = scalar_reduce(&sha512_bytes(&k_in));
    let mut s = [0u8; 32];
    s.copy_from_slice(&sig[32..64]);
    let base = point_base();
    let sb = point_scalarmult(&base, &s);
    let ha = point_scalarmult(&neg_a, &hram);
    let r_check = point_pack(&point_add(&sb, &ha));
    crate::crypto::constant_time_eq(&r_check, &sig[..32])
}
