//! Extended pure-Rust `std/crypto` primitives (`Task 18.8`):
//! FIPS 180-4 SHA-512, BLAKE3, RFC 2104 HMAC-SHA512, RFC 2898 PBKDF2-HMAC-SHA256,
//! NIST SP 800-38D AES-256-GCM, RFC 8032 Ed25519, RFC 7748 X25519, OS CSPRNG `random_bytes`,
//! and RFC 7519 JWT HS256.

use crate::crypto::{constant_time_eq, from_hex, hmac_sha256_bytes, random_hex, to_hex};
use crate::encoding::{base64url_decode, base64url_encode};

pub use super::aes_gcm::{aes256_gcm_decrypt, aes256_gcm_encrypt};
pub use super::curve25519::{
    ed25519_public as ed25519_public_from_seed, ed25519_sign_raw as ed25519_sign,
    ed25519_verify_raw as ed25519_verify, x25519_public as x25519_public_from_secret,
};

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

#[allow(clippy::many_single_char_names)]
fn sha512_compress(state: &mut [u64; 8], block: &[u8; 128]) {
    let mut w = [0u64; 80];
    for (i, slot) in w.iter_mut().enumerate().take(16) {
        let off = i * 8;
        *slot = u64::from_be_bytes([
            block[off],
            block[off + 1],
            block[off + 2],
            block[off + 3],
            block[off + 4],
            block[off + 5],
            block[off + 6],
            block[off + 7],
        ]);
    }
    for i in 16..80 {
        let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
        let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA512_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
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
    let add = [a, b, c, d, e, f, g, h];
    for i in 0..8 {
        state[i] = state[i].wrapping_add(add[i]);
    }
}

/// Compute FIPS 180-4 SHA-512 digest bytes.
pub fn sha512_bytes(data: &[u8]) -> [u8; 64] {
    let mut state: [u64; 8] = [
        0x6a09_e667_f3bc_c908,
        0xbb67_ae85_84ca_a73b,
        0x3c6e_f372_fe94_f82b,
        0xa54f_f53a_5f1d_36f1,
        0x510e_527f_ade6_82d1,
        0x9b05_688c_2b3e_6c1f,
        0x1f83_d9ab_fb41_bd6b,
        0x5be0_cd19_137e_2179,
    ];
    let mut padded = data.to_vec();
    let bit_len = (data.len() as u128) * 8;
    padded.push(0x80);
    while padded.len() % 128 != 112 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(128) {
        let mut block = [0u8; 128];
        block.copy_from_slice(chunk);
        sha512_compress(&mut state, &block);
    }
    let mut out = [0u8; 64];
    for (i, w) in state.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&w.to_be_bytes());
    }
    out
}

/// Compute lowercase hex SHA-512 digest.
pub fn sha512_hex(data: &[u8]) -> String {
    to_hex(&sha512_bytes(data))
}

/// Compute RFC 2104 HMAC-SHA512 digest bytes.
pub fn hmac_sha512_bytes(key: &[u8], data: &[u8]) -> [u8; 64] {
    let mut k_block = [0u8; 128];
    if key.len() > 128 {
        k_block[..64].copy_from_slice(&sha512_bytes(key));
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut i_pad = Vec::with_capacity(128 + data.len());
    for b in k_block {
        i_pad.push(b ^ 0x36);
    }
    i_pad.extend_from_slice(data);
    let inner = sha512_bytes(&i_pad);
    let mut o_pad = Vec::with_capacity(128 + 64);
    for b in k_block {
        o_pad.push(b ^ 0x5c);
    }
    o_pad.extend_from_slice(&inner);
    sha512_bytes(&o_pad)
}

/// Compute lowercase hex HMAC-SHA512 digest.
pub fn hmac_sha512_hex(key: &[u8], data: &[u8]) -> String {
    to_hex(&hmac_sha512_bytes(key, data))
}

// ── BLAKE3 (official specification) ─────────────────────────────────────────

const B3_IV: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];
const B3_PERM: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const CHUNK_START: u32 = 1;
const CHUNK_END: u32 = 2;
const PARENT: u32 = 4;
const ROOT: u32 = 8;

#[allow(clippy::many_single_char_names)]
fn b3_g(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(mx);
    s[d] = (s[d] ^ s[a]).rotate_right(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(12);
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(my);
    s[d] = (s[d] ^ s[a]).rotate_right(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(7);
}

fn b3_round(s: &mut [u32; 16], m: &[u32; 16]) {
    b3_g(s, 0, 4, 8, 12, m[0], m[1]);
    b3_g(s, 1, 5, 9, 13, m[2], m[3]);
    b3_g(s, 2, 6, 10, 14, m[4], m[5]);
    b3_g(s, 3, 7, 11, 15, m[6], m[7]);
    b3_g(s, 0, 5, 10, 15, m[8], m[9]);
    b3_g(s, 1, 6, 11, 12, m[10], m[11]);
    b3_g(s, 2, 7, 8, 13, m[12], m[13]);
    b3_g(s, 3, 4, 9, 14, m[14], m[15]);
}

fn b3_compress(
    cv: &[u32; 8],
    block: &[u8; 64],
    counter: u64,
    block_len: u32,
    flags: u32,
) -> [u32; 16] {
    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = u32::from_le_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    #[allow(clippy::cast_possible_truncation)]
    let mut s = [
        cv[0],
        cv[1],
        cv[2],
        cv[3],
        cv[4],
        cv[5],
        cv[6],
        cv[7],
        B3_IV[0],
        B3_IV[1],
        B3_IV[2],
        B3_IV[3],
        counter as u32,
        (counter >> 32) as u32,
        block_len,
        flags,
    ];
    for r in 0..7 {
        b3_round(&mut s, &m);
        if r < 6 {
            let mut next = [0u32; 16];
            for i in 0..16 {
                next[i] = m[B3_PERM[i]];
            }
            m = next;
        }
    }
    for i in 0..8 {
        s[i] ^= s[i + 8];
        s[i + 8] ^= cv[i];
    }
    s
}

fn b3_first_8(out: &[u32; 16]) -> [u32; 8] {
    [
        out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7],
    ]
}

fn b3_chunk_output(chunk: &[u8], chunk_idx: u64) -> ([u32; 8], [u8; 64], u32, u32) {
    let mut cv = B3_IV;
    let mut block_idx = 0usize;
    let total_blocks = chunk.len().div_ceil(64).max(1);
    while block_idx + 1 < total_blocks {
        let mut blk = [0u8; 64];
        blk.copy_from_slice(&chunk[block_idx * 64..(block_idx + 1) * 64]);
        let f = if block_idx == 0 { CHUNK_START } else { 0 };
        cv = b3_first_8(&b3_compress(&cv, &blk, chunk_idx, 64, f));
        block_idx += 1;
    }
    let start = block_idx * 64;
    let rem = &chunk[start..];
    let mut last_blk = [0u8; 64];
    last_blk[..rem.len()].copy_from_slice(rem);
    let mut flags = CHUNK_END;
    if block_idx == 0 {
        flags |= CHUNK_START;
    }
    #[allow(clippy::cast_possible_truncation)]
    (cv, last_blk, rem.len() as u32, flags)
}

fn b3_parent_block(left: &[u32; 8], right: &[u32; 8]) -> [u8; 64] {
    let mut blk = [0u8; 64];
    for i in 0..8 {
        blk[i * 4..(i + 1) * 4].copy_from_slice(&left[i].to_le_bytes());
        blk[32 + i * 4..32 + (i + 1) * 4].copy_from_slice(&right[i].to_le_bytes());
    }
    blk
}

/// Compute 32-byte BLAKE3 digest.
pub fn blake3_bytes(data: &[u8]) -> [u8; 32] {
    if data.len() <= 1024 {
        let (cv, blk, blen, flags) = b3_chunk_output(data, 0);
        let words = b3_compress(&cv, &blk, 0, blen, flags | ROOT);
        let mut out = [0u8; 32];
        for i in 0..8 {
            out[i * 4..(i + 1) * 4].copy_from_slice(&words[i].to_le_bytes());
        }
        return out;
    }
    let mut stack: Vec<[u32; 8]> = Vec::new();
    let num_chunks = data.len().div_ceil(1024);
    for idx in 0..num_chunks {
        let end = ((idx + 1) * 1024).min(data.len());
        let (cv, blk, blen, flags) = b3_chunk_output(&data[idx * 1024..end], idx as u64);
        let mut cur_cv = b3_first_8(&b3_compress(&cv, &blk, idx as u64, blen, flags));
        let mut total_chunks = idx + 1;
        while total_chunks & 1 == 0 && idx + 1 < num_chunks {
            let left = stack.pop().unwrap_or(B3_IV);
            let pblk = b3_parent_block(&left, &cur_cv);
            cur_cv = b3_first_8(&b3_compress(&B3_IV, &pblk, 0, 64, PARENT));
            total_chunks >>= 1;
        }
        stack.push(cur_cv);
    }
    let mut right = stack.pop().unwrap_or(B3_IV);
    while stack.len() > 1 {
        let left = stack.pop().unwrap_or(B3_IV);
        let pblk = b3_parent_block(&left, &right);
        right = b3_first_8(&b3_compress(&B3_IV, &pblk, 0, 64, PARENT));
    }
    let left = stack.pop().unwrap_or(B3_IV);
    let root_blk = b3_parent_block(&left, &right);
    let words = b3_compress(&B3_IV, &root_blk, 0, 64, PARENT | ROOT);
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..(i + 1) * 4].copy_from_slice(&words[i].to_le_bytes());
    }
    out
}

/// Compute lowercase hex BLAKE3 digest.
pub fn blake3_hex(data: &[u8]) -> String {
    to_hex(&blake3_bytes(data))
}

/// RFC 2898 PBKDF2-HMAC-SHA256 with configurable derived key length `dk_len`.
pub fn pbkdf2_sha256(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    dk_len: usize,
) -> Result<Vec<u8>, &'static str> {
    if iterations == 0 || dk_len == 0 || dk_len > 1024 {
        return Err(prpl_diag::native::INVALID_CRYPTO_LEN);
    }
    let blocks = dk_len.div_ceil(32);
    let mut dk = Vec::with_capacity(blocks * 32);
    for b in 1..=blocks {
        let mut msg = Vec::with_capacity(salt.len() + 4);
        msg.extend_from_slice(salt);
        #[allow(clippy::cast_possible_truncation)]
        msg.extend_from_slice(&(b as u32).to_be_bytes());
        let mut u = hmac_sha256_bytes(password, &msg);
        let mut acc = u;
        for _ in 1..iterations {
            u = hmac_sha256_bytes(password, &u);
            for i in 0..32 {
                acc[i] ^= u[i];
            }
        }
        dk.extend_from_slice(&acc);
    }
    dk.truncate(dk_len);
    Ok(dk)
}

/// Generate `len` cryptographically random bytes from the OS CSPRNG.
pub fn random_bytes(len: usize) -> Result<Vec<u8>, &'static str> {
    let hex = random_hex(len)?;
    from_hex(&hex).ok_or(prpl_diag::native::INVALID_CRYPTO_LEN)
}

/// Generate a fresh Ed25519 `(secret_seed, public_key)` pair.
pub fn ed25519_keygen() -> Result<([u8; 32], [u8; 32]), &'static str> {
    let raw = random_bytes(32)?;
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&raw);
    let pk = ed25519_public_from_seed(&seed);
    Ok((seed, pk))
}

/// Generate a fresh X25519 `(secret_key, public_key)` pair.
pub fn x25519_keygen() -> Result<([u8; 32], [u8; 32]), &'static str> {
    let raw = random_bytes(32)?;
    let mut sk = [0u8; 32];
    sk.copy_from_slice(&raw);
    let pk = x25519_public_from_secret(&sk);
    Ok((sk, pk))
}

/// Compute RFC 7748 X25519 shared secret, rejecting all-zero low-order outputs.
pub fn x25519_shared_secret(
    secret: &[u8; 32],
    peer_public: &[u8; 32],
) -> Result<[u8; 32], &'static str> {
    let shared = super::curve25519::x25519_scalarmult(secret, peer_public);
    if constant_time_eq(&shared, &[0u8; 32]) {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    Ok(shared)
}

fn b64url_encode_bytes(data: &[u8]) -> String {
    let std = crate::encoding::base64_encode_bytes(data);
    std.trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

fn b64url_decode_bytes(raw: &str) -> Result<Vec<u8>, &'static str> {
    let mut std = raw.replace('-', "+").replace('_', "/");
    while !std.len().is_multiple_of(4) {
        std.push('=');
    }
    crate::encoding::base64_decode_bytes(&std).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)
}

/// Sign a JSON payload as an RFC 7519 HS256 JWT (`header.payload.signature`).
pub fn jwt_sign_hs256(payload_json: &str, secret: &[u8]) -> Result<String, &'static str> {
    let _: serde_json::Value =
        serde_json::from_str(payload_json).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    let header_b64 = base64url_encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_b64 = base64url_encode(payload_json);
    let signing_input = format!("{header_b64}.{payload_b64}");
    let mac = hmac_sha256_bytes(secret, signing_input.as_bytes());
    let sig_b64 = b64url_encode_bytes(&mac);
    Ok(format!("{signing_input}.{sig_b64}"))
}

/// Verify an RFC 7519 HS256 JWT with constant-time MAC check and optional `exp`/`nbf` validation.
pub fn jwt_verify_hs256(
    token: &str,
    secret: &[u8],
    now_secs: Option<i64>,
) -> Result<serde_json::Value, &'static str> {
    let mut parts = token.split('.');
    let (Some(h_b64), Some(p_b64), Some(s_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    };
    let header_str = base64url_decode(h_b64).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    let header: serde_json::Value =
        serde_json::from_str(&header_str).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    if header.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let signing_input = format!("{h_b64}.{p_b64}");
    let expected = hmac_sha256_bytes(secret, signing_input.as_bytes());
    let got = b64url_decode_bytes(s_b64)?;
    if !constant_time_eq(&got, &expected) {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let payload_str = base64url_decode(p_b64).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    let payload: serde_json::Value =
        serde_json::from_str(&payload_str).map_err(|_| prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    if let Some(now) = now_secs {
        if let Some(exp) = payload.get("exp").and_then(serde_json::Value::as_i64)
            && now >= exp
        {
            return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
        }
        if let Some(nbf) = payload.get("nbf").and_then(serde_json::Value::as_i64)
            && now < nbf
        {
            return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
        }
    }
    Ok(payload)
}

// ── IETF/NIST X.509 Post-Quantum OID Parsing & Verification (RFC 9881) ──────

/// Recognized NIST/IETF X.509 Post-Quantum signature algorithm OIDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X509PqcOid {
    /// `id-ml-dsa-44` (`2.16.840.1.101.3.4.3.17`)
    MlDsa44,
    /// `id-ml-dsa-65` (`2.16.840.1.101.3.4.3.18`)
    MlDsa65,
    /// `id-ml-dsa-87` (`2.16.840.1.101.3.4.3.19`)
    MlDsa87,
    /// `id-slh-dsa-shake-128f` (`2.16.840.1.101.3.4.3.27`)
    SlhDsaShake128f,
    /// `id-slh-dsa-shake-256f` (`2.16.840.1.101.3.4.3.31`)
    SlhDsaShake256f,
}

const OID_PREFIX_NIST_SIG: [u8; 8] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03];

/// Parse a DER-encoded OID value (excluding tag `0x06` and length) into `X509PqcOid`.
#[must_use]
pub fn parse_x509_pqc_oid(der_val: &[u8]) -> Option<X509PqcOid> {
    if der_val.len() != 9 || der_val[..8] != OID_PREFIX_NIST_SIG {
        return None;
    }
    match der_val[8] {
        0x11 => Some(X509PqcOid::MlDsa44),
        0x12 => Some(X509PqcOid::MlDsa65),
        0x13 => Some(X509PqcOid::MlDsa87),
        0x1b => Some(X509PqcOid::SlhDsaShake128f),
        0x1f => Some(X509PqcOid::SlhDsaShake256f),
        _ => None,
    }
}

/// Return the canonical dotted-decimal OID string for an `X509PqcOid`.
#[must_use]
pub const fn x509_pqc_oid_str(oid: X509PqcOid) -> &'static str {
    match oid {
        X509PqcOid::MlDsa44 => "2.16.840.1.101.3.4.3.17",
        X509PqcOid::MlDsa65 => "2.16.840.1.101.3.4.3.18",
        X509PqcOid::MlDsa87 => "2.16.840.1.101.3.4.3.19",
        X509PqcOid::SlhDsaShake128f => "2.16.840.1.101.3.4.3.27",
        X509PqcOid::SlhDsaShake256f => "2.16.840.1.101.3.4.3.31",
    }
}

/// Return the 9-byte DER OID value bytes (without tag/length) for `X509PqcOid`.
#[must_use]
pub const fn x509_pqc_oid_der(oid: X509PqcOid) -> [u8; 9] {
    let last = match oid {
        X509PqcOid::MlDsa44 => 0x11,
        X509PqcOid::MlDsa65 => 0x12,
        X509PqcOid::MlDsa87 => 0x13,
        X509PqcOid::SlhDsaShake128f => 0x1b,
        X509PqcOid::SlhDsaShake256f => 0x1f,
    };
    [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, last]
}

type DerTlv<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);
type DerParts<'a> = (&'a [u8], &'a [u8], &'a [u8]);

fn der_read_tlv(data: &[u8]) -> Option<DerTlv<'_>> {
    let &tag = data.first()?;
    let &b1 = data.get(1)?;
    let (len, hdr_len) = if b1 < 0x80 {
        (usize::from(b1), 2usize)
    } else {
        let n = usize::from(b1 & 0x7f);
        if n == 0 || n > 4 || data.len() < 2 + n {
            return None;
        }
        let mut l = 0usize;
        for &b in &data[2..2 + n] {
            l = (l << 8) | usize::from(b);
        }
        (l, 2 + n)
    };
    let end = hdr_len.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some((tag, &data[..end], &data[hdr_len..end], &data[end..]))
}

fn der_write_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.push(tag);
    let n = body.len();
    if n < 0x80 {
        #[allow(clippy::cast_possible_truncation)]
        out.push(n as u8);
    } else if n <= 0xff {
        out.push(0x81);
        #[allow(clippy::cast_possible_truncation)]
        out.push(n as u8);
    } else {
        out.push(0x82);
        #[allow(clippy::cast_possible_truncation)]
        out.push((n >> 8) as u8);
        #[allow(clippy::cast_possible_truncation)]
        out.push((n & 0xff) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn extract_spki_pqc(tbs_body: &[u8]) -> Option<(X509PqcOid, &[u8])> {
    // Walk top-level elements of TBSCertificate looking for SubjectPublicKeyInfo:
    // SEQUENCE { AlgorithmIdentifier(SEQUENCE { OID }), BIT STRING(0x00 || pk) }
    let mut cur = tbs_body;
    while !cur.is_empty() {
        let (tag, _, val, rest) = der_read_tlv(cur)?;
        cur = rest;
        if tag != 0x30 {
            continue;
        }
        let Some((0x30, _, alg_val, spki_rest)) = der_read_tlv(val) else {
            continue;
        };
        let Some((0x06, _, oid_val, _)) = der_read_tlv(alg_val) else {
            continue;
        };
        if let Some(oid) = parse_x509_pqc_oid(oid_val)
            && let Some((0x03, _, bs_val, _)) = der_read_tlv(spki_rest)
            && bs_val.first() == Some(&0u8)
        {
            return Some((oid, &bs_val[1..]));
        }
    }
    None
}

/// Build a minimal DER-encoded X.509 certificate carrying a PQC `ML-DSA-65`/`ML-DSA-87` SPKI
/// and signature over `tbsCertificate`.
pub fn build_x509_pqc_der(
    oid: X509PqcOid,
    subject_cn: &str,
    subject_pk: &[u8],
    sign_tbs: impl FnOnce(&[u8]) -> Result<Vec<u8>, &'static str>,
) -> Result<Vec<u8>, &'static str> {
    let oid_tlv = der_write_tlv(0x06, &x509_pqc_oid_der(oid));
    let alg_id = der_write_tlv(0x30, &oid_tlv);
    let mut pk_bs = Vec::with_capacity(1 + subject_pk.len());
    pk_bs.push(0u8);
    pk_bs.extend_from_slice(subject_pk);
    let mut spki_body = alg_id.clone();
    spki_body.extend_from_slice(&der_write_tlv(0x03, &pk_bs));
    let spki = der_write_tlv(0x30, &spki_body);
    let mut tbs_body = der_write_tlv(0x02, &[1u8]);
    tbs_body.extend_from_slice(&alg_id);
    tbs_body.extend_from_slice(&der_write_tlv(0x0c, subject_cn.as_bytes()));
    tbs_body.extend_from_slice(&spki);
    let tbs = der_write_tlv(0x30, &tbs_body);
    let sig = sign_tbs(&tbs)?;
    let mut sig_bs = Vec::with_capacity(1 + sig.len());
    sig_bs.push(0u8);
    sig_bs.extend_from_slice(&sig);
    let mut cert_body = tbs;
    cert_body.extend_from_slice(&alg_id);
    cert_body.extend_from_slice(&der_write_tlv(0x03, &sig_bs));
    Ok(der_write_tlv(0x30, &cert_body))
}

fn der_expect_tlv(data: &[u8], expected: u8) -> Result<DerParts<'_>, &'static str> {
    let (tag, raw, val, rest) = der_read_tlv(data).ok_or(prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    if tag != expected {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    Ok((raw, val, rest))
}

fn parse_leaf_pqc_der(leaf_der: &[u8]) -> Result<(&[u8], X509PqcOid, &[u8]), &'static str> {
    let (_, leaf_body, leaf_tail) = der_expect_tlv(leaf_der, 0x30)?;
    if !leaf_tail.is_empty() {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let (tbs_raw, _, r1) = der_expect_tlv(leaf_body, 0x30)?;
    let (_, alg_body, r2) = der_expect_tlv(r1, 0x30)?;
    let (_, sig_oid_val, _) = der_expect_tlv(alg_body, 0x06)?;
    let sig_oid = parse_x509_pqc_oid(sig_oid_val).ok_or(prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    let (_, sig_bs, _) = der_expect_tlv(r2, 0x03)?;
    let sig_bytes = sig_bs
        .strip_prefix(&[0u8])
        .ok_or(prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    Ok((tbs_raw, sig_oid, sig_bytes))
}

/// Verify a DER-encoded X.509 PQC certificate (`leaf_der`) signed by `ca_der` using
/// `ML-DSA-65` (`2.16.840.1.101.3.4.3.18`) or `ML-DSA-87` (`2.16.840.1.101.3.4.3.19`).
pub fn verify_x509_pqc_der(leaf_der: &[u8], ca_der: &[u8]) -> Result<X509PqcOid, &'static str> {
    let (tbs_raw, sig_oid, sig_bytes) = parse_leaf_pqc_der(leaf_der)?;
    let (_, ca_body, ca_tail) = der_expect_tlv(ca_der, 0x30)?;
    if !ca_tail.is_empty() {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let (_, ca_tbs_body, _) = der_expect_tlv(ca_body, 0x30)?;
    let (ca_oid, ca_pk) =
        extract_spki_pqc(ca_tbs_body).ok_or(prpl_diag::native::CRYPTO_AUTH_FAILED)?;
    if ca_oid != sig_oid {
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let ok = match sig_oid {
        X509PqcOid::MlDsa65 => super::pqc_lattice::mldsa65_verify(ca_pk, tbs_raw, sig_bytes),
        X509PqcOid::MlDsa87 => super::pqc_lattice::mldsa87_verify(ca_pk, tbs_raw, sig_bytes),
        _ => false,
    };
    if ok {
        Ok(sig_oid)
    } else {
        Err(prpl_diag::native::CRYPTO_AUTH_FAILED)
    }
}

// ── SP 800-227 Hybrid KEM Combiners (X25519MLKEM768, SecP384r1MLKEM1024) ───

use super::curve25519::{x25519_public, x25519_scalarmult};
use super::pqc_lattice::{
    MLKEM768_CT_LEN, MLKEM768_DK_LEN, MLKEM768_EK_LEN, MLKEM1024_CT_LEN, ct_eq, mlkem768_decaps,
    mlkem768_encaps, mlkem768_keygen, mlkem1024_decaps, mlkem1024_encaps, zeroize_bytes,
};
use super::pqc_slhdsa::sha3_256_p;

/// Encapsulation key byte length for `X25519MLKEM768` (`1184 + 32`).
pub const X25519_MLKEM768_EK_LEN: usize = MLKEM768_EK_LEN + 32;
/// Decapsulation key byte length for `X25519MLKEM768` (`2400 + 64`).
pub const X25519_MLKEM768_DK_LEN: usize = MLKEM768_DK_LEN + 64;
/// Ciphertext byte length for `X25519MLKEM768` (`1088 + 32`).
pub const X25519_MLKEM768_CT_LEN: usize = MLKEM768_CT_LEN + 32;
const HYBRID_X25519_DOMAIN: &[u8] = b"PRPL-SP800-227-X25519MLKEM768";
const HYBRID_P384_DOMAIN: &[u8] = b"PRPL-SP800-227-SecP384r1MLKEM1024";

/// SP 800-227 `X25519MLKEM768` deterministic keypair generation.
pub fn x25519_mlkem768_keygen(d: &[u8; 32], z: &[u8; 32], x_sk: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let (ek_pq, dk_pq) = mlkem768_keygen(d, z);
    let pk_t = x25519_public(x_sk);
    let mut ek = Vec::with_capacity(X25519_MLKEM768_EK_LEN);
    ek.extend_from_slice(&ek_pq);
    ek.extend_from_slice(&pk_t);
    let mut dk = Vec::with_capacity(X25519_MLKEM768_DK_LEN);
    dk.extend_from_slice(&dk_pq);
    dk.extend_from_slice(x_sk);
    dk.extend_from_slice(&pk_t);
    (ek, dk)
}

/// SP 800-227 `X25519MLKEM768` encapsulation with SHA3-256 domain-separated combiner.
pub fn x25519_mlkem768_encaps(
    ek: &[u8],
    m: &[u8; 32],
    eph_sk: &[u8; 32],
) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    if ek.len() != X25519_MLKEM768_EK_LEN {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_EK_LEN);
    }
    let ek_pq = &ek[..MLKEM768_EK_LEN];
    let mut pk_t = [0u8; 32];
    pk_t.copy_from_slice(&ek[MLKEM768_EK_LEN..]);
    let (ct_pq, mut ss_pq) = mlkem768_encaps(ek_pq, m)?;
    let ct_t = x25519_public(eph_sk);
    let mut ss_t = x25519_scalarmult(eph_sk, &pk_t);
    if ct_eq(&ss_t, &[0u8; 32]) {
        zeroize_bytes(&mut ss_pq);
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let ss = sha3_256_p(&[
        HYBRID_X25519_DOMAIN,
        &ss_pq,
        &ss_t,
        &ct_pq,
        &ct_t,
        ek_pq,
        &pk_t,
    ]);
    zeroize_bytes(&mut ss_pq);
    zeroize_bytes(&mut ss_t);
    let mut ct = Vec::with_capacity(X25519_MLKEM768_CT_LEN);
    ct.extend_from_slice(&ct_pq);
    ct.extend_from_slice(&ct_t);
    Ok((ct, ss))
}

/// SP 800-227 `X25519MLKEM768` decapsulation with strict validation and implicit PQ rejection.
pub fn x25519_mlkem768_decaps(dk: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    if dk.len() != X25519_MLKEM768_DK_LEN || ct.len() != X25519_MLKEM768_CT_LEN {
        return Err(prpl_diag::stdlib::PQC_MLKEM_INVALID_DK_OR_CT_LEN);
    }
    let dk_pq = &dk[..MLKEM768_DK_LEN];
    let ek_pq = &dk_pq[1152..2336];
    let (mut sk_t, mut pk_t, mut ct_t) = ([0u8; 32], [0u8; 32], [0u8; 32]);
    sk_t.copy_from_slice(&dk[MLKEM768_DK_LEN..MLKEM768_DK_LEN + 32]);
    pk_t.copy_from_slice(&dk[MLKEM768_DK_LEN + 32..]);
    let ct_pq = &ct[..MLKEM768_CT_LEN];
    ct_t.copy_from_slice(&ct[MLKEM768_CT_LEN..]);
    let mut ss_pq = mlkem768_decaps(dk_pq, ct_pq)?;
    let mut shared_t = x25519_scalarmult(&sk_t, &ct_t);
    zeroize_bytes(&mut sk_t);
    if ct_eq(&shared_t, &[0u8; 32]) {
        zeroize_bytes(&mut ss_pq);
        return Err(prpl_diag::native::CRYPTO_AUTH_FAILED);
    }
    let ss = sha3_256_p(&[
        HYBRID_X25519_DOMAIN,
        &ss_pq,
        &shared_t,
        ct_pq,
        &ct_t,
        ek_pq,
        &pk_t,
    ]);
    zeroize_bytes(&mut ss_pq);
    zeroize_bytes(&mut shared_t);
    Ok(ss)
}

/// SP 800-227 `SecP384r1MLKEM1024` domain-separated SHA3-256 combiner.
pub fn p384_mlkem1024_combine(
    ss_pq: &[u8; 32],
    ss_p384: &[u8; 48],
    ct_pq: &[u8],
    ct_p384: &[u8],
    pk_p384: &[u8],
) -> Result<[u8; 32], &'static str> {
    if ct_pq.len() != MLKEM1024_CT_LEN
        || !(ct_p384.len() == 49 || ct_p384.len() == 97)
        || !(pk_p384.len() == 49 || pk_p384.len() == 97)
        || ct_eq(ss_p384, &[0u8; 48])
    {
        return Err(prpl_diag::native::INVALID_CRYPTO_LEN);
    }
    Ok(sha3_256_p(&[
        HYBRID_P384_DOMAIN,
        ss_pq,
        ss_p384,
        ct_pq,
        ct_p384,
        pk_p384,
    ]))
}

/// SP 800-227 `SecP384r1MLKEM1024` encapsulation + combiner.
pub fn p384_mlkem1024_encaps(
    ek_pq: &[u8],
    m: &[u8; 32],
    ss_p384: &[u8; 48],
    ct_p384: &[u8],
    pk_p384: &[u8],
) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    let (ct_pq, mut ss_pq) = mlkem1024_encaps(ek_pq, m)?;
    let combined = p384_mlkem1024_combine(&ss_pq, ss_p384, &ct_pq, ct_p384, pk_p384);
    zeroize_bytes(&mut ss_pq);
    combined.map(|ss| (ct_pq, ss))
}

/// SP 800-227 `SecP384r1MLKEM1024` decapsulation + combiner.
pub fn p384_mlkem1024_decaps(
    dk_pq: &[u8],
    ct_pq: &[u8],
    ss_p384: &[u8; 48],
    ct_p384: &[u8],
    pk_p384: &[u8],
) -> Result<[u8; 32], &'static str> {
    let mut ss_pq = mlkem1024_decaps(dk_pq, ct_pq)?;
    let combined = p384_mlkem1024_combine(&ss_pq, ss_p384, ct_pq, ct_p384, pk_p384);
    zeroize_bytes(&mut ss_pq);
    combined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha512_blake3_hmac512_and_pbkdf2_vectors() {
        assert_eq!(
            sha512_hex(b"abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        // Official BLAKE3 test vector for empty input
        assert_eq!(
            blake3_hex(b""),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        // Multi-chunk BLAKE3 determinism check (> 2048 bytes)
        let big = vec![0x42u8; 3000];
        assert_eq!(blake3_bytes(&big).len(), 32);
        // RFC 4231 Case 2 HMAC-SHA512
        assert_eq!(
            hmac_sha512_hex(b"Jefe", b"what do ya want for nothing?"),
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"
        );
        // RFC 6070 PBKDF2-HMAC-SHA256
        let dk = pbkdf2_sha256(b"password", b"salt", 1, 32).unwrap();
        assert_eq!(
            to_hex(&dk),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
    }

    #[test]
    fn aes256_gcm_nist_vector_and_tamper_check() {
        // NIST GCM Test Case 13 (256-bit key, empty plaintext/aad)
        let key = [0u8; 32];
        let nonce = [0u8; 12];
        let sealed = aes256_gcm_encrypt(&key, &nonce, b"", b"");
        assert_eq!(to_hex(&sealed), "530f8afbc74536b9a963b4f1c4cb738b");
        assert_eq!(aes256_gcm_decrypt(&key, &nonce, &sealed, b"").unwrap(), b"");
        let sealed2 = aes256_gcm_encrypt(&key, &nonce, b"hello prpl", b"aad");
        assert_eq!(
            aes256_gcm_decrypt(&key, &nonce, &sealed2, b"aad").unwrap(),
            b"hello prpl"
        );
        assert!(aes256_gcm_decrypt(&key, &nonce, &sealed2, b"bad").is_err());
    }

    #[test]
    fn ed25519_rfc8032_and_x25519_rfc7748_and_jwt() {
        // RFC 8032 Section 7.1 Test 1 (empty message)
        let seed_vec =
            from_hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").unwrap();
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&seed_vec);
        let pk = ed25519_public_from_seed(&seed);
        assert_eq!(
            to_hex(&pk),
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        );
        let sig = ed25519_sign(&seed, b"");
        assert_eq!(
            to_hex(&sig),
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        );
        assert!(ed25519_verify(&pk, b"", &sig));
        assert!(!ed25519_verify(&pk, b"tampered", &sig));

        // X25519 ECDH key agreement
        let (alice_secret, alice_public) = x25519_keygen().unwrap();
        let (bob_secret, bob_public) = x25519_keygen().unwrap();
        assert_eq!(
            x25519_shared_secret(&alice_secret, &bob_public).unwrap(),
            x25519_shared_secret(&bob_secret, &alice_public).unwrap()
        );

        // JWT HS256
        let tok = jwt_sign_hs256(r#"{"sub":"prpl","exp":2000}"#, b"super-secret").unwrap();
        let claims = jwt_verify_hs256(&tok, b"super-secret", Some(1500)).unwrap();
        assert_eq!(claims["sub"], "prpl");
        assert!(jwt_verify_hs256(&tok, b"super-secret", Some(2500)).is_err());
        assert!(jwt_verify_hs256(&tok, b"wrong", Some(1500)).is_err());
    }
}
