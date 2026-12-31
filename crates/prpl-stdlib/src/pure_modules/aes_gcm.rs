//! Pure-Rust FIPS 197 AES-256 and NIST SP 800-38D AES-256-GCM AEAD.

use crate::crypto::constant_time_eq;

const RCON: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

const fn xtime(a: u8) -> u8 {
    let mask = 0u8.wrapping_sub(a >> 7);
    (a << 1) ^ (0x1b & mask)
}

const fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    let mut i = 0;
    while i < 8 {
        p ^= a & 0u8.wrapping_sub(b & 1);
        a = xtime(a);
        b >>= 1;
        i += 1;
    }
    p
}

const fn sbox_ct(x: u8) -> u8 {
    let x2 = gf_mul(x, x);
    let x3 = gf_mul(x2, x);
    let x6 = gf_mul(x3, x3);
    let x12 = gf_mul(x6, x6);
    let x14 = gf_mul(x12, x2);
    let x15 = gf_mul(x14, x);
    let x30 = gf_mul(x15, x15);
    let x60 = gf_mul(x30, x30);
    let x120 = gf_mul(x60, x60);
    let x240 = gf_mul(x120, x120);
    let inv = gf_mul(x240, x14);
    inv ^ inv.rotate_left(1) ^ inv.rotate_left(2) ^ inv.rotate_left(3) ^ inv.rotate_left(4) ^ 0x63
}

fn zeroize_slice(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    let _ = std::hint::black_box(buf);
}

fn zeroize_round_keys(rk: &mut [[u8; 16]; 15]) {
    for row in rk.iter_mut() {
        zeroize_slice(row);
    }
}

fn expand_key_256(key: &[u8; 32]) -> [[u8; 16]; 15] {
    let mut w = [[0u8; 4]; 60];
    for i in 0..8 {
        w[i] = [key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]];
    }
    for i in 8..60 {
        let mut t = w[i - 1];
        if i % 8 == 0 {
            t = [
                sbox_ct(t[1]) ^ RCON[i / 8 - 1],
                sbox_ct(t[2]),
                sbox_ct(t[3]),
                sbox_ct(t[0]),
            ];
        } else if i % 8 == 4 {
            t = [sbox_ct(t[0]), sbox_ct(t[1]), sbox_ct(t[2]), sbox_ct(t[3])];
        }
        w[i] = [
            w[i - 8][0] ^ t[0],
            w[i - 8][1] ^ t[1],
            w[i - 8][2] ^ t[2],
            w[i - 8][3] ^ t[3],
        ];
    }
    let mut rk = [[0u8; 16]; 15];
    for r in 0..15 {
        for c in 0..4 {
            rk[r][4 * c..4 * c + 4].copy_from_slice(&w[4 * r + c]);
        }
    }
    for row in &mut w {
        zeroize_slice(row);
    }
    rk
}

fn add_round_key(s: &mut [u8; 16], rk: &[u8; 16]) {
    for i in 0..16 {
        s[i] ^= rk[i];
    }
}

fn sub_shift(s: &mut [u8; 16]) {
    let mut t = [0u8; 16];
    for i in 0..16 {
        t[i] = sbox_ct(s[i]);
    }
    *s = [
        t[0], t[5], t[10], t[15], t[4], t[9], t[14], t[3], t[8], t[13], t[2], t[7], t[12], t[1],
        t[6], t[11],
    ];
    zeroize_slice(&mut t);
}

fn mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = 4 * c;
        let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
        let x = a0 ^ a1 ^ a2 ^ a3;
        s[i] ^= x ^ xtime(a0 ^ a1);
        s[i + 1] ^= x ^ xtime(a1 ^ a2);
        s[i + 2] ^= x ^ xtime(a2 ^ a3);
        s[i + 3] ^= x ^ xtime(a3 ^ a0);
    }
}

fn aes256_encrypt_block(rk: &[[u8; 16]; 15], block: &[u8; 16]) -> [u8; 16] {
    let mut s = *block;
    add_round_key(&mut s, &rk[0]);
    for round in &rk[1..14] {
        sub_shift(&mut s);
        mix_columns(&mut s);
        add_round_key(&mut s, round);
    }
    sub_shift(&mut s);
    add_round_key(&mut s, &rk[14]);
    s
}

fn gf128_mul(x: u128, y: u128) -> u128 {
    let mut z = 0u128;
    let mut v = y;
    for i in 0..128 {
        let bit_mask = 0u128.wrapping_sub((x >> (127 - i)) & 1);
        z ^= v & bit_mask;
        let lsb_mask = 0u128.wrapping_sub(v & 1);
        v = (v >> 1) ^ (0xe100_0000_0000_0000_0000_0000_0000_0000 & lsb_mask);
    }
    z
}

fn ghash_update(h: u128, y: &mut u128, data: &[u8]) {
    for chunk in data.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        *y = gf128_mul(*y ^ u128::from_be_bytes(block), h);
    }
}

fn gctr(rk: &[[u8; 16]; 15], icb: &[u8; 16], input: &[u8]) -> Vec<u8> {
    let mut cb = *icb;
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(16) {
        let mut ks = aes256_encrypt_block(rk, &cb);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        zeroize_slice(&mut ks);
        let ctr = u32::from_be_bytes([cb[12], cb[13], cb[14], cb[15]]).wrapping_add(1);
        cb[12..16].copy_from_slice(&ctr.to_be_bytes());
    }
    zeroize_slice(&mut cb);
    out
}

fn compute_tag(rk: &[[u8; 16]; 15], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut h_blk = aes256_encrypt_block(rk, &[0u8; 16]);
    let h = u128::from_be_bytes(h_blk);
    zeroize_slice(&mut h_blk);
    let mut y = 0u128;
    ghash_update(h, &mut y, aad);
    ghash_update(h, &mut y, ct);
    let mut lengths = [0u8; 16];
    lengths[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    lengths[8..16].copy_from_slice(&((ct.len() as u64) * 8).to_be_bytes());
    y = gf128_mul(y ^ u128::from_be_bytes(lengths), h);
    zeroize_slice(&mut lengths);
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;
    let mut s_blk = aes256_encrypt_block(rk, &j0);
    let s = u128::from_be_bytes(s_blk);
    zeroize_slice(&mut j0);
    zeroize_slice(&mut s_blk);
    (y ^ s).to_be_bytes()
}

/// Encrypt `plaintext` with AES-256-GCM, returning `ciphertext || 16-byte tag`.
pub fn aes256_gcm_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    plaintext: &[u8],
    aad: &[u8],
) -> Vec<u8> {
    let mut rk = expand_key_256(key);
    let mut icb = [0u8; 16];
    icb[..12].copy_from_slice(nonce);
    icb[15] = 2;
    let mut ct = gctr(&rk, &icb, plaintext);
    let tag = compute_tag(&rk, nonce, aad, &ct);
    zeroize_slice(&mut icb);
    zeroize_round_keys(&mut rk);
    ct.extend_from_slice(&tag);
    ct
}

/// Decrypt AES-256-GCM `ciphertext || 16-byte tag` with constant-time tag verification.
pub fn aes256_gcm_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    sealed: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, &'static str> {
    if sealed.len() < 16 {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let mut rk = expand_key_256(key);
    let (ct, tag) = sealed.split_at(sealed.len() - 16);
    let mut expected = compute_tag(&rk, nonce, aad, ct);
    let ok = constant_time_eq(tag, &expected);
    zeroize_slice(&mut expected);
    if !ok {
        zeroize_round_keys(&mut rk);
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let mut icb = [0u8; 16];
    icb[..12].copy_from_slice(nonce);
    icb[15] = 2;
    let pt = gctr(&rk, &icb, ct);
    zeroize_slice(&mut icb);
    zeroize_round_keys(&mut rk);
    Ok(pt)
}
