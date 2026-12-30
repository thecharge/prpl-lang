/* Pure ISO C11 FIPS 197 AES-256 + NIST SP 800-38D GCM (zero external dependencies).
 * Constant-time algebraic GF(2^8) S-box, branchless GHASH, and volatile key zeroization. */
#if !defined(PRPL_EMBEDDED_NO_STD)

enum {
    PRPL_AES_KEY_BYTES = 32,
    PRPL_AES_BLOCK_BYTES = 16,
    PRPL_AES_NONCE_BYTES = 12,
    PRPL_AES_TAG_BYTES = 16,
    PRPL_AES256_ROUNDS = 14,
    PRPL_AES256_RK_BYTES = 240,
    PRPL_AES256_RK_WORDS = 60,
    PRPL_AES256_KEY_WORDS = 8,
    PRPL_AES_POLY_REDUCE = 0x1bu,
    PRPL_AES_AFFINE_CONST = 0x63u,
    PRPL_GCM_POLY_MSB = 0xe1u,
    PRPL_GCM_BLOCK_BITS = 128
};

static uint8_t prpl_aes_xtime(uint8_t x) {
    uint8_t hi = (uint8_t)(x >> 7u);
    uint8_t mask = (uint8_t)(0u - hi);
    return (uint8_t)((uint8_t)(x << 1u) ^ (uint8_t)(PRPL_AES_POLY_REDUCE & mask));
}

static uint8_t prpl_aes_gf_mul(uint8_t a, uint8_t b) {
    uint8_t p = 0u;
    for (int i = 0; i < 8; i++) {
        uint8_t mask = (uint8_t)(0u - (b & 1u));
        p ^= (uint8_t)(a & mask);
        a = prpl_aes_xtime(a);
        b >>= 1u;
    }
    return p;
}

static uint8_t prpl_aes_gf_inv(uint8_t x) {
    uint8_t x2 = prpl_aes_gf_mul(x, x);
    uint8_t x3 = prpl_aes_gf_mul(x2, x);
    uint8_t x6 = prpl_aes_gf_mul(x3, x3);
    uint8_t x12 = prpl_aes_gf_mul(x6, x6);
    uint8_t x14 = prpl_aes_gf_mul(x12, x2);
    uint8_t x15 = prpl_aes_gf_mul(x14, x);
    uint8_t x30 = prpl_aes_gf_mul(x15, x15);
    uint8_t x60 = prpl_aes_gf_mul(x30, x30);
    uint8_t x120 = prpl_aes_gf_mul(x60, x60);
    uint8_t x240 = prpl_aes_gf_mul(x120, x120);
    return prpl_aes_gf_mul(x240, x14);
}

static uint8_t prpl_aes_rotl8(uint8_t x, unsigned s) {
    return (uint8_t)((uint8_t)(x << s) | (uint8_t)(x >> (8u - s)));
}

static uint8_t prpl_aes_sbox_ct(uint8_t x) {
    uint8_t s = prpl_aes_gf_inv(x);
    return (uint8_t)(s ^ prpl_aes_rotl8(s, 1u) ^ prpl_aes_rotl8(s, 2u) ^ prpl_aes_rotl8(s, 3u) ^
                     prpl_aes_rotl8(s, 4u) ^ PRPL_AES_AFFINE_CONST);
}

static void prpl_aes256_expand_key(const uint8_t key[PRPL_AES_KEY_BYTES],
                                   uint8_t rk[PRPL_AES256_RK_BYTES]) {
    static const uint8_t rcon[PRPL_AES256_KEY_WORDS] = {0x01, 0x02, 0x04, 0x08,
                                                        0x10, 0x20, 0x40, 0x80};
    uint8_t t[4] = {0};
    memcpy(rk, key, PRPL_AES_KEY_BYTES);
    for (size_t i = PRPL_AES256_KEY_WORDS; i < PRPL_AES256_RK_WORDS; i++) {
        memcpy(t, rk + (i - 1u) * 4u, 4u);
        if (i % PRPL_AES256_KEY_WORDS == 0u) {
            uint8_t tmp = t[0];
            t[0] = (uint8_t)(prpl_aes_sbox_ct(t[1]) ^ rcon[i / PRPL_AES256_KEY_WORDS - 1u]);
            t[1] = prpl_aes_sbox_ct(t[2]);
            t[2] = prpl_aes_sbox_ct(t[3]);
            t[3] = prpl_aes_sbox_ct(tmp);
        } else if (i % PRPL_AES256_KEY_WORDS == 4u) {
            for (int j = 0; j < 4; j++) {
                t[j] = prpl_aes_sbox_ct(t[j]);
            }
        }
        for (int j = 0; j < 4; j++) {
            rk[i * 4u + (size_t)j] =
                (uint8_t)(rk[(i - PRPL_AES256_KEY_WORDS) * 4u + (size_t)j] ^ t[j]);
        }
    }
    pv_crypto_zeroize(t, sizeof(t));
}

static void prpl_aes_shift_rows(uint8_t s[PRPL_AES_BLOCK_BYTES]) {
    uint8_t t;
    t = s[1];
    s[1] = s[5];
    s[5] = s[9];
    s[9] = s[13];
    s[13] = t;
    t = s[2];
    s[2] = s[10];
    s[10] = t;
    t = s[6];
    s[6] = s[14];
    s[14] = t;
    t = s[15];
    s[15] = s[11];
    s[11] = s[7];
    s[7] = s[3];
    s[3] = t;
}

static void prpl_aes_mix_columns(uint8_t s[PRPL_AES_BLOCK_BYTES]) {
    for (int c = 0; c < 4; c++) {
        uint8_t *p = s + c * 4;
        uint8_t a0 = p[0], a1 = p[1], a2 = p[2], a3 = p[3];
        uint8_t t = (uint8_t)(a0 ^ a1 ^ a2 ^ a3);
        p[0] ^= (uint8_t)(t ^ prpl_aes_xtime((uint8_t)(a0 ^ a1)));
        p[1] ^= (uint8_t)(t ^ prpl_aes_xtime((uint8_t)(a1 ^ a2)));
        p[2] ^= (uint8_t)(t ^ prpl_aes_xtime((uint8_t)(a2 ^ a3)));
        p[3] ^= (uint8_t)(t ^ prpl_aes_xtime((uint8_t)(a3 ^ a0)));
    }
}

static void prpl_aes256_encrypt_block(const uint8_t rk[PRPL_AES256_RK_BYTES],
                                      const uint8_t in[PRPL_AES_BLOCK_BYTES],
                                      uint8_t out[PRPL_AES_BLOCK_BYTES]) {
    uint8_t s[PRPL_AES_BLOCK_BYTES];
    for (int i = 0; i < PRPL_AES_BLOCK_BYTES; i++) {
        s[i] = (uint8_t)(in[i] ^ rk[i]);
    }
    for (int r = 1; r <= PRPL_AES256_ROUNDS; r++) {
        for (int i = 0; i < PRPL_AES_BLOCK_BYTES; i++) {
            s[i] = prpl_aes_sbox_ct(s[i]);
        }
        prpl_aes_shift_rows(s);
        if (r < PRPL_AES256_ROUNDS) {
            prpl_aes_mix_columns(s);
        }
        for (int i = 0; i < PRPL_AES_BLOCK_BYTES; i++) {
            s[i] ^= rk[r * PRPL_AES_BLOCK_BYTES + i];
        }
    }
    memcpy(out, s, PRPL_AES_BLOCK_BYTES);
    pv_crypto_zeroize(s, sizeof(s));
}

static void prpl_gcm_mul(uint8_t x[PRPL_AES_BLOCK_BYTES], const uint8_t h[PRPL_AES_BLOCK_BYTES]) {
    uint8_t z[PRPL_AES_BLOCK_BYTES] = {0};
    uint8_t v[PRPL_AES_BLOCK_BYTES];
    memcpy(v, h, PRPL_AES_BLOCK_BYTES);
    for (int i = 0; i < PRPL_GCM_BLOCK_BITS; i++) {
        uint8_t bit = (uint8_t)((x[i / 8] >> (7 - (i % 8))) & 1u);
        uint8_t xmask = (uint8_t)(0u - bit);
        for (int j = 0; j < PRPL_AES_BLOCK_BYTES; j++) {
            z[j] ^= (uint8_t)(v[j] & xmask);
        }
        uint8_t lsb = (uint8_t)(v[15] & 1u);
        uint8_t rmask = (uint8_t)(0u - lsb);
        for (int j = 15; j > 0; j--) {
            v[j] = (uint8_t)((v[j] >> 1u) | ((v[j - 1] & 1u) << 7u));
        }
        v[0] = (uint8_t)((v[0] >> 1u) ^ (uint8_t)(PRPL_GCM_POLY_MSB & rmask));
    }
    memcpy(x, z, PRPL_AES_BLOCK_BYTES);
    pv_crypto_zeroize(z, sizeof(z));
    pv_crypto_zeroize(v, sizeof(v));
}

static void prpl_gcm_ghash_update(uint8_t y[PRPL_AES_BLOCK_BYTES],
                                  const uint8_t h[PRPL_AES_BLOCK_BYTES], const uint8_t *data,
                                  size_t len) {
    size_t pos = 0;
    while (pos < len) {
        size_t chunk = (len - pos < PRPL_AES_BLOCK_BYTES) ? (len - pos) : PRPL_AES_BLOCK_BYTES;
        for (size_t i = 0; i < chunk; i++) {
            y[i] ^= data[pos + i];
        }
        prpl_gcm_mul(y, h);
        pos += chunk;
    }
}

static void prpl_gcm_ctr_xor(const uint8_t rk[PRPL_AES256_RK_BYTES],
                             const uint8_t j0[PRPL_AES_BLOCK_BYTES], const uint8_t *in, size_t len,
                             uint8_t *out) {
    uint8_t ctr[PRPL_AES_BLOCK_BYTES], ks[PRPL_AES_BLOCK_BYTES];
    memcpy(ctr, j0, PRPL_AES_BLOCK_BYTES);
    uint32_t c =
        ((uint32_t)ctr[12] << 24) | ((uint32_t)ctr[13] << 16) | ((uint32_t)ctr[14] << 8) | ctr[15];
    size_t pos = 0;
    while (pos < len) {
        c++;
        ctr[12] = (uint8_t)(c >> 24);
        ctr[13] = (uint8_t)(c >> 16);
        ctr[14] = (uint8_t)(c >> 8);
        ctr[15] = (uint8_t)c;
        prpl_aes256_encrypt_block(rk, ctr, ks);
        size_t chunk = (len - pos < PRPL_AES_BLOCK_BYTES) ? (len - pos) : PRPL_AES_BLOCK_BYTES;
        for (size_t i = 0; i < chunk; i++) {
            out[pos + i] = (uint8_t)(in[pos + i] ^ ks[i]);
        }
        pos += chunk;
    }
    pv_crypto_zeroize(ctr, sizeof(ctr));
    pv_crypto_zeroize(ks, sizeof(ks));
}

static void prpl_gcm_compute_tag(const uint8_t rk[PRPL_AES256_RK_BYTES],
                                 const uint8_t j0[PRPL_AES_BLOCK_BYTES], const uint8_t *aad,
                                 size_t aad_len, const uint8_t *ct, size_t ct_len,
                                 uint8_t tag[PRPL_AES_TAG_BYTES]) {
    uint8_t zero[PRPL_AES_BLOCK_BYTES] = {0};
    uint8_t h[PRPL_AES_BLOCK_BYTES];
    uint8_t y[PRPL_AES_BLOCK_BYTES] = {0};
    uint8_t s[PRPL_AES_BLOCK_BYTES];
    uint8_t lens[PRPL_AES_BLOCK_BYTES];
    prpl_aes256_encrypt_block(rk, zero, h);
    prpl_gcm_ghash_update(y, h, aad, aad_len);
    prpl_gcm_ghash_update(y, h, ct, ct_len);
    uint64_t abits = (uint64_t)aad_len * 8u, cbits = (uint64_t)ct_len * 8u;
    for (int i = 0; i < 8; i++) {
        lens[i] = (uint8_t)(abits >> ((7 - i) * 8));
        lens[8 + i] = (uint8_t)(cbits >> ((7 - i) * 8));
    }
    prpl_gcm_ghash_update(y, h, lens, PRPL_AES_BLOCK_BYTES);
    prpl_aes256_encrypt_block(rk, j0, s);
    for (int i = 0; i < PRPL_AES_TAG_BYTES; i++) {
        tag[i] = (uint8_t)(y[i] ^ s[i]);
    }
    pv_crypto_zeroize(h, sizeof(h));
    pv_crypto_zeroize(y, sizeof(y));
    pv_crypto_zeroize(s, sizeof(s));
    pv_crypto_zeroize(lens, sizeof(lens));
}

static bool prpl_crypto_aes256_gcm_encrypt(const uint8_t key[PRPL_AES_KEY_BYTES],
                                           const uint8_t nonce[PRPL_AES_NONCE_BYTES],
                                           const uint8_t *pt, size_t pt_len, const uint8_t *aad,
                                           size_t aad_len, uint8_t *out_ct_tag) {
    uint8_t rk[PRPL_AES256_RK_BYTES], j0[PRPL_AES_BLOCK_BYTES] = {0};
    prpl_aes256_expand_key(key, rk);
    memcpy(j0, nonce, PRPL_AES_NONCE_BYTES);
    j0[15] = 1u;
    prpl_gcm_ctr_xor(rk, j0, pt, pt_len, out_ct_tag);
    prpl_gcm_compute_tag(rk, j0, aad, aad_len, out_ct_tag, pt_len, out_ct_tag + pt_len);
    pv_crypto_zeroize(rk, sizeof(rk));
    pv_crypto_zeroize(j0, sizeof(j0));
    return true;
}

static bool prpl_crypto_aes256_gcm_decrypt(const uint8_t key[PRPL_AES_KEY_BYTES],
                                           const uint8_t nonce[PRPL_AES_NONCE_BYTES],
                                           const uint8_t *ct_tag, size_t sealed_len,
                                           const uint8_t *aad, size_t aad_len, uint8_t *out_pt) {
    if (sealed_len < PRPL_AES_TAG_BYTES) {
        return false;
    }
    size_t ct_len = sealed_len - PRPL_AES_TAG_BYTES;
    uint8_t rk[PRPL_AES256_RK_BYTES], j0[PRPL_AES_BLOCK_BYTES] = {0};
    uint8_t expected[PRPL_AES_TAG_BYTES];
    prpl_aes256_expand_key(key, rk);
    memcpy(j0, nonce, PRPL_AES_NONCE_BYTES);
    j0[15] = 1u;
    prpl_gcm_compute_tag(rk, j0, aad, aad_len, ct_tag, ct_len, expected);
    bool ok = pv_crypto_ct_bytes_eq(expected, ct_tag + ct_len, PRPL_AES_TAG_BYTES);
    if (ok) {
        prpl_gcm_ctr_xor(rk, j0, ct_tag, ct_len, out_pt);
    }
    pv_crypto_zeroize(expected, sizeof(expected));
    pv_crypto_zeroize(rk, sizeof(rk));
    pv_crypto_zeroize(j0, sizeof(j0));
    return ok;
}
#endif
