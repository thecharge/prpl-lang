/* Pure ISO C11 FIPS 197 AES-256 + NIST SP 800-38D GCM (zero external dependencies). */
#if !defined(PRPL_EMBEDDED_NO_STD)

static const uint8_t prpl_aes_sbox[256] = {
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
};

static uint8_t prpl_aes_xtime(uint8_t x) {
    return (uint8_t)((x << 1) ^ ((x & 0x80u) ? 0x1bu : 0x00u));
}

static void prpl_aes256_expand_key(const uint8_t key[32], uint8_t rk[240]) {
    static const uint8_t rcon[8] = {0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80};
    memcpy(rk, key, 32u);
    for (size_t i = 8; i < 60; i++) {
        uint8_t t[4];
        memcpy(t, rk + (i - 1u) * 4u, 4u);
        if (i % 8u == 0u) {
            uint8_t tmp = t[0];
            t[0] = (uint8_t)(prpl_aes_sbox[t[1]] ^ rcon[i / 8u - 1u]);
            t[1] = prpl_aes_sbox[t[2]];
            t[2] = prpl_aes_sbox[t[3]];
            t[3] = prpl_aes_sbox[tmp];
        } else if (i % 8u == 4u) {
            for (int j = 0; j < 4; j++) {
                t[j] = prpl_aes_sbox[t[j]];
            }
        }
        for (int j = 0; j < 4; j++) {
            rk[i * 4u + (size_t)j] = (uint8_t)(rk[(i - 8u) * 4u + (size_t)j] ^ t[j]);
        }
    }
}

static void prpl_aes_shift_rows(uint8_t s[16]) {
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

static void prpl_aes_mix_columns(uint8_t s[16]) {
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

static void prpl_aes256_encrypt_block(const uint8_t rk[240], const uint8_t in[16],
                                      uint8_t out[16]) {
    uint8_t s[16];
    for (int i = 0; i < 16; i++) {
        s[i] = (uint8_t)(in[i] ^ rk[i]);
    }
    for (int r = 1; r <= 14; r++) {
        for (int i = 0; i < 16; i++) {
            s[i] = prpl_aes_sbox[s[i]];
        }
        prpl_aes_shift_rows(s);
        if (r < 14) {
            prpl_aes_mix_columns(s);
        }
        for (int i = 0; i < 16; i++) {
            s[i] ^= rk[r * 16 + i];
        }
    }
    memcpy(out, s, 16u);
}

static void prpl_gcm_mul(uint8_t x[16], const uint8_t h[16]) {
    uint8_t z[16] = {0}, v[16];
    memcpy(v, h, 16u);
    for (int i = 0; i < 128; i++) {
        if ((x[i / 8] >> (7 - (i % 8))) & 1u) {
            for (int j = 0; j < 16; j++) {
                z[j] ^= v[j];
            }
        }
        uint8_t lsb = (uint8_t)(v[15] & 1u);
        for (int j = 15; j > 0; j--) {
            v[j] = (uint8_t)((v[j] >> 1) | ((v[j - 1] & 1u) << 7));
        }
        v[0] >>= 1;
        if (lsb) {
            v[0] ^= 0xe1u;
        }
    }
    memcpy(x, z, 16u);
}

static void prpl_gcm_ghash_update(uint8_t y[16], const uint8_t h[16], const uint8_t *data,
                                  size_t len) {
    size_t pos = 0;
    while (pos < len) {
        size_t chunk = (len - pos < 16u) ? (len - pos) : 16u;
        for (size_t i = 0; i < chunk; i++) {
            y[i] ^= data[pos + i];
        }
        prpl_gcm_mul(y, h);
        pos += chunk;
    }
}

static void prpl_gcm_ctr_xor(const uint8_t rk[240], const uint8_t j0[16], const uint8_t *in,
                             size_t len, uint8_t *out) {
    uint8_t ctr[16], ks[16];
    memcpy(ctr, j0, 16u);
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
        size_t chunk = (len - pos < 16u) ? (len - pos) : 16u;
        for (size_t i = 0; i < chunk; i++) {
            out[pos + i] = (uint8_t)(in[pos + i] ^ ks[i]);
        }
        pos += chunk;
    }
}

static void prpl_gcm_compute_tag(const uint8_t rk[240], const uint8_t j0[16], const uint8_t *aad,
                                 size_t aad_len, const uint8_t *ct, size_t ct_len,
                                 uint8_t tag[16]) {
    uint8_t zero[16] = {0}, h[16], y[16] = {0}, s[16], lens[16];
    prpl_aes256_encrypt_block(rk, zero, h);
    prpl_gcm_ghash_update(y, h, aad, aad_len);
    prpl_gcm_ghash_update(y, h, ct, ct_len);
    uint64_t abits = (uint64_t)aad_len * 8u, cbits = (uint64_t)ct_len * 8u;
    for (int i = 0; i < 8; i++) {
        lens[i] = (uint8_t)(abits >> ((7 - i) * 8));
        lens[8 + i] = (uint8_t)(cbits >> ((7 - i) * 8));
    }
    prpl_gcm_ghash_update(y, h, lens, 16u);
    prpl_aes256_encrypt_block(rk, j0, s);
    for (int i = 0; i < 16; i++) {
        tag[i] = (uint8_t)(y[i] ^ s[i]);
    }
}

static bool prpl_crypto_aes256_gcm_encrypt(const uint8_t key[32], const uint8_t nonce[12],
                                           const uint8_t *pt, size_t pt_len, const uint8_t *aad,
                                           size_t aad_len, uint8_t *out_ct_tag) {
    uint8_t rk[240], j0[16] = {0};
    prpl_aes256_expand_key(key, rk);
    memcpy(j0, nonce, 12u);
    j0[15] = 1u;
    prpl_gcm_ctr_xor(rk, j0, pt, pt_len, out_ct_tag);
    prpl_gcm_compute_tag(rk, j0, aad, aad_len, out_ct_tag, pt_len, out_ct_tag + pt_len);
    return true;
}

static bool prpl_crypto_aes256_gcm_decrypt(const uint8_t key[32], const uint8_t nonce[12],
                                           const uint8_t *ct_tag, size_t sealed_len,
                                           const uint8_t *aad, size_t aad_len, uint8_t *out_pt) {
    if (sealed_len < 16u) {
        return false;
    }
    size_t ct_len = sealed_len - 16u;
    uint8_t rk[240], j0[16] = {0}, expected[16];
    prpl_aes256_expand_key(key, rk);
    memcpy(j0, nonce, 12u);
    j0[15] = 1u;
    prpl_gcm_compute_tag(rk, j0, aad, aad_len, ct_tag, ct_len, expected);
    if (!pv_crypto_ct_bytes_eq(expected, ct_tag + ct_len, 16u)) {
        return false;
    }
    prpl_gcm_ctr_xor(rk, j0, ct_tag, ct_len, out_pt);
    return true;
}
#endif
