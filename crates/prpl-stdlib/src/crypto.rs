//! Pure-MIT, zero-`unsafe` `std/crypto` primitives:
//! FIPS 180-4 SHA-256, RFC 2104 HMAC-SHA256, RFC 5869 HKDF-SHA256,
//! RFC 8439 ChaCha20-Poly1305 AEAD, constant-time comparison, and OS CSPRNG.

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

#[allow(clippy::many_single_char_names)]
fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    for (dst, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *dst = dst.wrapping_add(add);
    }
}

/// Compute the 32-byte FIPS 180-4 SHA-256 digest of `data`.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let mut chunks = data.chunks_exact(64);
    for chunk in &mut chunks {
        let mut blk = [0u8; 64];
        blk.copy_from_slice(chunk);
        sha256_compress(&mut state, &blk);
    }
    let rem = chunks.remainder();
    let mut pad = [0u8; 128];
    pad[..rem.len()].copy_from_slice(rem);
    pad[rem.len()] = 0x80;
    let total_len = if rem.len() < 56 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    pad[total_len - 8..total_len].copy_from_slice(&bit_len.to_be_bytes());
    let mut b0 = [0u8; 64];
    b0.copy_from_slice(&pad[..64]);
    sha256_compress(&mut state, &b0);
    if total_len == 128 {
        let mut b1 = [0u8; 64];
        b1.copy_from_slice(&pad[64..128]);
        sha256_compress(&mut state, &b1);
    }
    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Encode bytes as lowercase hex.
pub fn to_hex(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(data.len() * 2);
    for &b in data {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Decode hex string into raw bytes.
pub fn from_hex(raw: &str) -> Option<Vec<u8>> {
    let s = raw.trim().as_bytes();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for pair in s.chunks_exact(2) {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            b'A'..=b'F' => pair[0] - b'A' + 10,
            _ => return None,
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            b'A'..=b'F' => pair[1] - b'A' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
    }
    Some(out)
}

/// Compute lowercase hex SHA-256 digest of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    to_hex(&sha256_bytes(data))
}

/// Compute 32-byte RFC 2104 HMAC-SHA256.
pub fn hmac_sha256_bytes(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&sha256_bytes(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    for b in k {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha256_bytes(&inner);
    let mut outer = [0u8; 96];
    for (i, b) in k.iter().enumerate() {
        outer[i] = b ^ 0x5c;
    }
    outer[64..96].copy_from_slice(&inner_hash);
    sha256_bytes(&outer)
}

/// Compute lowercase hex RFC 2104 HMAC-SHA256.
pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    to_hex(&hmac_sha256_bytes(key, data))
}

/// Derive a 32-byte key using RFC 2898 PBKDF2-HMAC-SHA256 (used by SCRAM-SHA-256).
pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut salt_blk = Vec::with_capacity(salt.len() + 4);
    salt_blk.extend_from_slice(salt);
    salt_blk.extend_from_slice(&1_u32.to_be_bytes());
    let mut u = hmac_sha256_bytes(password, &salt_blk);
    let mut out = u;
    for _ in 1..iterations.max(1) {
        u = hmac_sha256_bytes(password, &u);
        for i in 0..32 {
            out[i] ^= u[i];
        }
    }
    out
}

/// Derive `out_len` bytes via RFC 5869 HKDF-SHA256 and return lowercase hex.
pub fn hkdf_sha256_hex(
    ikm: &[u8],
    salt: &[u8],
    info: &[u8],
    out_len: usize,
) -> Result<String, &'static str> {
    if out_len == 0 || out_len > 255 * 32 {
        return Err(prpl_diag::native::INVALID_CRYPTO_LEN);
    }
    let zero_salt = [0u8; 32];
    let prk = hmac_sha256_bytes(if salt.is_empty() { &zero_salt } else { salt }, ikm);
    let mut okm = Vec::with_capacity(out_len);
    let mut prev: Vec<u8> = Vec::new();
    let mut counter: u8 = 1;
    while okm.len() < out_len {
        let mut msg = Vec::with_capacity(prev.len() + info.len() + 1);
        msg.extend_from_slice(&prev);
        msg.extend_from_slice(info);
        msg.push(counter);
        let t = hmac_sha256_bytes(&prk, &msg);
        let take = (out_len - okm.len()).min(32);
        okm.extend_from_slice(&t[..take]);
        prev = t.to_vec();
        counter = counter.wrapping_add(1);
    }
    Ok(to_hex(&okm))
}

/// Constant-time byte comparison (returns true iff lengths and every byte match).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = u8::from(a.len() != b.len());
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= std::hint::black_box(x ^ y);
    }
    std::hint::black_box(diff) == 0
}

#[allow(clippy::many_single_char_names)]
fn qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut st = [0u32; 16];
    st[0] = 0x6170_7865;
    st[1] = 0x3320_646e;
    st[2] = 0x7962_2d32;
    st[3] = 0x6b20_6574;
    for i in 0..8 {
        st[4 + i] =
            u32::from_le_bytes([key[i * 4], key[i * 4 + 1], key[i * 4 + 2], key[i * 4 + 3]]);
    }
    st[12] = counter;
    for i in 0..3 {
        st[13 + i] = u32::from_le_bytes([
            nonce[i * 4],
            nonce[i * 4 + 1],
            nonce[i * 4 + 2],
            nonce[i * 4 + 3],
        ]);
    }
    let init = st;
    for _ in 0..10 {
        qr(&mut st, 0, 4, 8, 12);
        qr(&mut st, 1, 5, 9, 13);
        qr(&mut st, 2, 6, 10, 14);
        qr(&mut st, 3, 7, 11, 15);
        qr(&mut st, 0, 5, 10, 15);
        qr(&mut st, 1, 6, 11, 12);
        qr(&mut st, 2, 7, 8, 13);
        qr(&mut st, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        let w = st[i].wrapping_add(init[i]).to_le_bytes();
        out[i * 4..i * 4 + 4].copy_from_slice(&w);
    }
    out
}

fn chacha20_xor(key: &[u8; 32], counter: u32, nonce: &[u8; 12], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for (idx, chunk) in input.chunks(64).enumerate() {
        let blk = chacha20_block(
            key,
            counter.wrapping_add(u32::try_from(idx).unwrap_or(0)),
            nonce,
        );
        for (b, k) in chunk.iter().zip(blk.iter()) {
            out.push(b ^ k);
        }
    }
    out
}

/// RFC 8439 Poly1305 MAC using 26-bit limb arithmetic (zero `u128` overflow, zero `unsafe`).
fn poly1305_mac(otk: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let r0 = u32::from_le_bytes([otk[0], otk[1], otk[2], otk[3]]) & 0x0fff_ffff;
    let r1 = u32::from_le_bytes([otk[4], otk[5], otk[6], otk[7]]) & 0x0fff_fffc;
    let r2 = u32::from_le_bytes([otk[8], otk[9], otk[10], otk[11]]) & 0x0fff_fffc;
    let r3 = u32::from_le_bytes([otk[12], otk[13], otk[14], otk[15]]) & 0x0fff_fffc;
    let r =
        u128::from(r0) | (u128::from(r1) << 32) | (u128::from(r2) << 64) | (u128::from(r3) << 96);
    let s = u128::from_le_bytes([
        otk[16], otk[17], otk[18], otk[19], otk[20], otk[21], otk[22], otk[23], otk[24], otk[25],
        otk[26], otk[27], otk[28], otk[29], otk[30], otk[31],
    ]);
    let mut acc = [0u64; 5]; // 26-bit radix
    let rr = [
        u64::try_from(r & 0x3ff_ffff).unwrap_or(0),
        u64::try_from((r >> 26) & 0x3ff_ffff).unwrap_or(0),
        u64::try_from((r >> 52) & 0x3ff_ffff).unwrap_or(0),
        u64::try_from((r >> 78) & 0x3ff_ffff).unwrap_or(0),
        u64::try_from((r >> 104) & 0x3ff_ffff).unwrap_or(0),
    ];
    let s_r = [rr[1] * 5, rr[2] * 5, rr[3] * 5, rr[4] * 5];
    for chunk in msg.chunks(16) {
        let mut blk = [0u8; 17];
        blk[..chunk.len()].copy_from_slice(chunk);
        blk[chunk.len()] = 1;
        let n = u128::from_le_bytes([
            blk[0], blk[1], blk[2], blk[3], blk[4], blk[5], blk[6], blk[7], blk[8], blk[9],
            blk[10], blk[11], blk[12], blk[13], blk[14], blk[15],
        ]);
        acc[0] += u64::try_from(n & 0x3ff_ffff).unwrap_or(0);
        acc[1] += u64::try_from((n >> 26) & 0x3ff_ffff).unwrap_or(0);
        acc[2] += u64::try_from((n >> 52) & 0x3ff_ffff).unwrap_or(0);
        acc[3] += u64::try_from((n >> 78) & 0x3ff_ffff).unwrap_or(0);
        acc[4] += u64::try_from((n >> 104) | (u128::from(blk[16]) << 24)).unwrap_or(0);
        let d0 =
            acc[0] * rr[0] + acc[1] * s_r[3] + acc[2] * s_r[2] + acc[3] * s_r[1] + acc[4] * s_r[0];
        let d1 =
            acc[0] * rr[1] + acc[1] * rr[0] + acc[2] * s_r[3] + acc[3] * s_r[2] + acc[4] * s_r[1];
        let d2 =
            acc[0] * rr[2] + acc[1] * rr[1] + acc[2] * rr[0] + acc[3] * s_r[3] + acc[4] * s_r[2];
        let d3 =
            acc[0] * rr[3] + acc[1] * rr[2] + acc[2] * rr[1] + acc[3] * rr[0] + acc[4] * s_r[3];
        let d4 = acc[0] * rr[4] + acc[1] * rr[3] + acc[2] * rr[2] + acc[3] * rr[1] + acc[4] * rr[0];
        let mut c = d0 >> 26;
        acc[0] = d0 & 0x3ff_ffff;
        let d1 = d1 + c;
        c = d1 >> 26;
        acc[1] = d1 & 0x3ff_ffff;
        let d2 = d2 + c;
        c = d2 >> 26;
        acc[2] = d2 & 0x3ff_ffff;
        let d3 = d3 + c;
        c = d3 >> 26;
        acc[3] = d3 & 0x3ff_ffff;
        let d4 = d4 + c;
        c = d4 >> 26;
        acc[4] = d4 & 0x3ff_ffff;
        acc[0] += c * 5;
        c = acc[0] >> 26;
        acc[0] &= 0x3ff_ffff;
        acc[1] += c;
    }
    poly1305_finish(acc, s)
}

fn poly1305_finish(mut acc: [u64; 5], s: u128) -> [u8; 16] {
    let mut c = acc[1] >> 26;
    acc[1] &= 0x3ff_ffff;
    acc[2] += c;
    c = acc[2] >> 26;
    acc[2] &= 0x3ff_ffff;
    acc[3] += c;
    c = acc[3] >> 26;
    acc[3] &= 0x3ff_ffff;
    acc[4] += c;
    c = acc[4] >> 26;
    acc[4] &= 0x3ff_ffff;
    acc[0] += c * 5;
    c = acc[0] >> 26;
    acc[0] &= 0x3ff_ffff;
    acc[1] += c;

    let mut g = [0u64; 5];
    g[0] = acc[0] + 5;
    c = g[0] >> 26;
    g[0] &= 0x3ff_ffff;
    g[1] = acc[1] + c;
    c = g[1] >> 26;
    g[1] &= 0x3ff_ffff;
    g[2] = acc[2] + c;
    c = g[2] >> 26;
    g[2] &= 0x3ff_ffff;
    g[3] = acc[3] + c;
    c = g[3] >> 26;
    g[3] &= 0x3ff_ffff;
    g[4] = acc[4].wrapping_add(c).wrapping_sub(1 << 26);

    let mask = (g[4] >> 63).wrapping_sub(1);
    for i in 0..5 {
        acc[i] = (acc[i] & !mask) | (g[i] & mask);
    }
    let val = u128::from(acc[0])
        | (u128::from(acc[1]) << 26)
        | (u128::from(acc[2]) << 52)
        | (u128::from(acc[3]) << 78)
        | (u128::from(acc[4]) << 104);
    val.wrapping_add(s).to_le_bytes()
}

fn poly1305_aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let blk0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&blk0[..32]);
    let pad_aad = (16 - (aad.len() % 16)) % 16;
    let pad_ct = (16 - (ct.len() % 16)) % 16;
    let mut mac_data = Vec::with_capacity(aad.len() + pad_aad + ct.len() + pad_ct + 16);
    mac_data.extend_from_slice(aad);
    mac_data.resize(mac_data.len() + pad_aad, 0);
    mac_data.extend_from_slice(ct);
    mac_data.resize(mac_data.len() + pad_ct, 0);
    mac_data.extend_from_slice(&(aad.len() as u64).to_le_bytes());
    mac_data.extend_from_slice(&(ct.len() as u64).to_le_bytes());
    poly1305_mac(&otk, &mac_data)
}

fn decode_key_nonce(key_hex: &str, nonce_hex: &str) -> Result<([u8; 32], [u8; 12]), &'static str> {
    let k = from_hex(key_hex)
        .filter(|v| v.len() == 32)
        .ok_or(prpl_diag::native::INVALID_CRYPTO_KEY)?;
    let n = from_hex(nonce_hex)
        .filter(|v| v.len() == 12)
        .ok_or(prpl_diag::native::INVALID_CRYPTO_NONCE)?;
    let mut key = [0u8; 32];
    let mut nonce = [0u8; 12];
    key.copy_from_slice(&k);
    nonce.copy_from_slice(&n);
    Ok((key, nonce))
}

/// RFC 8439 ChaCha20-Poly1305 AEAD encrypt (`hex(ciphertext || tag)`).
pub fn encrypt_hex(
    key_hex: &str,
    nonce_hex: &str,
    plaintext: &[u8],
    aad: &[u8],
) -> Result<String, &'static str> {
    let (key, nonce) = decode_key_nonce(key_hex, nonce_hex)?;
    let ct = chacha20_xor(&key, 1, &nonce, plaintext);
    let tag = poly1305_aead_tag(&key, &nonce, aad, &ct);
    let mut out = ct;
    out.extend_from_slice(&tag);
    Ok(to_hex(&out))
}

/// RFC 8439 ChaCha20-Poly1305 AEAD decrypt (constant-time tag check; returns UTF-8 plaintext).
pub fn decrypt_text(
    key_hex: &str,
    nonce_hex: &str,
    sealed_hex: &str,
    aad: &[u8],
) -> Result<String, &'static str> {
    let (key, nonce) = decode_key_nonce(key_hex, nonce_hex)?;
    let raw = from_hex(sealed_hex).ok_or(prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    if raw.len() < 16 {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let (ct, tag) = raw.split_at(raw.len() - 16);
    let expected = poly1305_aead_tag(&key, &nonce, aad, ct);
    if !constant_time_eq(tag, &expected) {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let pt = chacha20_xor(&key, 1, &nonce, ct);
    String::from_utf8(pt).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)
}

/// Generate `byte_len` cryptographically random bytes from the OS CSPRNG as lowercase hex.
pub fn random_hex(byte_len: usize) -> Result<String, &'static str> {
    if byte_len == 0 || byte_len > 1024 {
        return Err(prpl_diag::native::INVALID_CRYPTO_LEN);
    }
    #[cfg(unix)]
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|_| prpl_diag::native::INVALID_CRYPTO_LEN)?;
        let mut buf = vec![0u8; byte_len];
        f.read_exact(&mut buf)
            .map_err(|_| prpl_diag::native::INVALID_CRYPTO_LEN)?;
        Ok(to_hex(&buf))
    }
    #[cfg(not(unix))]
    {
        Err(prpl_diag::native::INVALID_CRYPTO_LEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_vectors_sha256_hmac_hkdf_and_chacha20_poly1305() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hmac_sha256_hex(b"key", b"The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        // RFC 5869 Case 1
        let ikm = [0x0bu8; 22];
        let salt = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
        ];
        let info = [0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9];
        assert_eq!(
            hkdf_sha256_hex(&ikm, &salt, &info, 42).unwrap(),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
        // RFC 8439 Section 2.8.2 AEAD test vector
        let key = "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f";
        let nonce = "070000004041424344454647";
        let aad = from_hex("50515253c0c1c2c3c4c5c6c7").unwrap();
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let sealed = encrypt_hex(key, nonce, pt, &aad).unwrap();
        assert!(sealed.ends_with("1ae10b594f09e26a7e902ecbd0600691"));
        assert_eq!(
            decrypt_text(key, nonce, &sealed, &aad).unwrap(),
            std::str::from_utf8(pt).unwrap()
        );
        // Tamper detection
        assert!(decrypt_text(key, nonce, &sealed, b"wrong-aad").is_err());
    }
}
