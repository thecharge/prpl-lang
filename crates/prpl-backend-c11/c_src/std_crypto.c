/* Pure-MIT ISO C11 std/crypto runtime: FIPS 180-4 SHA-256, RFC 2104 HMAC-SHA256,
 * RFC 5869 HKDF-SHA256, RFC 8439 ChaCha20-Poly1305 AEAD, constant-time eq, CSPRNG.
 * Freestanding-safe (zero libc heap leaks, zero 128-bit integer requirement). */

#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <wasi/api.h>
#endif

static bool pv_enc_valid_utf8_no_nul(const uint8_t *b, size_t n);

static void pv_crypto_zeroize(void *p, size_t n) {
    volatile uint8_t *vp = (volatile uint8_t *)p;
    for (size_t i = 0u; i < n; i++)
        vp[i] = 0u;
}

static bool pv_crypto_ct_bytes_eq(const uint8_t *a, const uint8_t *b, size_t n) {
    volatile uint8_t diff = 0u;
    for (size_t i = 0u; i < n; i++)
        diff |= a[i] ^ b[i];
    return diff == 0u;
}

static const uint32_t PV_SHA256_K[64] = {
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u,
    0xab1c5ed5u, 0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu,
    0x9bdc06a7u, 0xc19bf174u, 0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu,
    0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau, 0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u,
    0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u, 0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu,
    0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u, 0xa2bfe8a1u, 0xa81a664bu,
    0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u, 0x19a4c116u,
    0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
    0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u,
    0xc67178f2u,
};

static uint32_t pv_cr_rotr32(uint32_t x, unsigned n) { return (x >> n) | (x << (32u - n)); }
static uint32_t pv_cr_rotl32(uint32_t x, unsigned n) { return (x << n) | (x >> (32u - n)); }

static uint32_t pv_load_be32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}

static uint32_t pv_load_le32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static void pv_store_le32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static void pv_sha256_compress(uint32_t st[8], const uint8_t blk[64]) {
    uint32_t w[64];
    for (int i = 0; i < 16; i++)
        w[i] = pv_load_be32(blk + i * 4);
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = pv_cr_rotr32(w[i - 15], 7) ^ pv_cr_rotr32(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = pv_cr_rotr32(w[i - 2], 17) ^ pv_cr_rotr32(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = st[0], b = st[1], c = st[2], d = st[3];
    uint32_t e = st[4], f = st[5], g = st[6], h = st[7];
    for (int i = 0; i < 64; i++) {
        uint32_t s1 = pv_cr_rotr32(e, 6) ^ pv_cr_rotr32(e, 11) ^ pv_cr_rotr32(e, 25);
        uint32_t ch = (e & f) ^ ((~e) & g);
        uint32_t t1 = h + s1 + ch + PV_SHA256_K[i] + w[i];
        uint32_t s0 = pv_cr_rotr32(a, 2) ^ pv_cr_rotr32(a, 13) ^ pv_cr_rotr32(a, 22);
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint32_t t2 = s0 + maj;
        h = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = b;
        b = a;
        a = t1 + t2;
    }
    st[0] += a;
    st[1] += b;
    st[2] += c;
    st[3] += d;
    st[4] += e;
    st[5] += f;
    st[6] += g;
    st[7] += h;
}

static void pv_sha256_finish(uint32_t st[8], uint64_t prefix_bytes, const uint8_t *data, size_t len,
                             uint8_t out[32]) {
    size_t i = 0;
    for (; i + 64u <= len; i += 64u)
        pv_sha256_compress(st, data + i);
    uint8_t pad[128];
    memset(pad, 0, sizeof(pad));
    size_t rem = len - i;
    if (rem > 0u)
        memcpy(pad, data + i, rem);
    pad[rem] = 0x80u;
    size_t total = (rem < 56u) ? 64u : 128u;
    uint64_t bits = (prefix_bytes + (uint64_t)len) * 8u;
    for (int k = 0; k < 8; k++)
        pad[total - 1u - (size_t)k] = (uint8_t)((bits >> (k * 8)) & 0xFFu);
    pv_sha256_compress(st, pad);
    if (total == 128u)
        pv_sha256_compress(st, pad + 64);
    for (int k = 0; k < 8; k++) {
        out[k * 4] = (uint8_t)(st[k] >> 24);
        out[k * 4 + 1] = (uint8_t)(st[k] >> 16);
        out[k * 4 + 2] = (uint8_t)(st[k] >> 8);
        out[k * 4 + 3] = (uint8_t)(st[k] & 0xFFu);
    }
}

static void pv_sha256_raw(const uint8_t *data, size_t len, uint8_t out[32]) {
    uint32_t st[8] = {0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
                      0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u};
    pv_sha256_finish(st, 0u, data, len, out);
}

static prpl_val_t pv_crypto_to_hex(const uint8_t *buf, size_t n) {
    static const char HEX[] = "0123456789abcdef";
    char *out = (char *)prpl_rt_alloc(n * 2u + 1u);
    for (size_t i = 0; i < n; i++) {
        out[i * 2u] = HEX[buf[i] >> 4];
        out[i * 2u + 1u] = HEX[buf[i] & 0x0Fu];
    }
    out[n * 2u] = '\0';
    return pv_text(out);
}

static int pv_crypto_from_hex(const char *raw, uint8_t *out, size_t max_out, size_t *out_len) {
    while (*raw == ' ' || *raw == '\t' || *raw == '\r' || *raw == '\n')
        raw++;
    size_t n = strlen(raw);
    while (n > 0u && (raw[n - 1u] == ' ' || raw[n - 1u] == '\t' || raw[n - 1u] == '\r' ||
                      raw[n - 1u] == '\n'))
        n--;
    if ((n & 1u) != 0u || (n / 2u) > max_out)
        return 0;
    for (size_t i = 0; i < n; i += 2u) {
        int hi = pv_hex_nibble(raw[i]);
        int lo = pv_hex_nibble(raw[i + 1u]);
        if (hi < 0 || lo < 0)
            return 0;
        out[i / 2u] = (uint8_t)((hi << 4) | lo);
    }
    *out_len = n / 2u;
    return 1;
}

static void pv_hmac_sha256_init(const uint8_t *key, size_t klen, uint32_t ist[8], uint32_t ost[8]) {
    static const uint32_t iv[8] = {0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
                                   0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u};
    uint8_t k[64];
    memset(k, 0, sizeof(k));
    if (klen > 64u)
        pv_sha256_raw(key, klen, k);
    else if (klen > 0u)
        memcpy(k, key, klen);
    uint8_t blk[64];
    memcpy(ist, iv, sizeof(iv));
    for (int i = 0; i < 64; i++)
        blk[i] = (uint8_t)(k[i] ^ 0x36u);
    pv_sha256_compress(ist, blk);
    memcpy(ost, iv, sizeof(iv));
    for (int i = 0; i < 64; i++)
        blk[i] = (uint8_t)(k[i] ^ 0x5cu);
    pv_sha256_compress(ost, blk);
    pv_crypto_zeroize(k, sizeof(k));
    pv_crypto_zeroize(blk, sizeof(blk));
}

static void pv_hmac_sha256_eval(const uint32_t ist[8], const uint32_t ost[8], const uint8_t *data,
                                size_t dlen, uint8_t out[32]) {
    uint32_t st[8];
    uint8_t ih[32];
    memcpy(st, ist, sizeof(st));
    pv_sha256_finish(st, 64u, data, dlen, ih);
    memcpy(st, ost, sizeof(st));
    pv_sha256_finish(st, 64u, ih, 32u, out);
}

static void pv_hmac_sha256_raw(const uint8_t *key, size_t klen, const uint8_t *data, size_t dlen,
                               uint8_t out[32]) {
    uint32_t ist[8], ost[8];
    pv_hmac_sha256_init(key, klen, ist, ost);
    pv_hmac_sha256_eval(ist, ost, data, dlen, out);
    pv_crypto_zeroize(ist, sizeof(ist));
    pv_crypto_zeroize(ost, sizeof(ost));
}

static prpl_val_t pv_hkdf_sha256(const char *ikm, const char *salt, const char *info,
                                 int64_t out_len) {
    if (out_len <= 0 || out_len > 255 * 32)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    uint8_t zero_salt[32];
    memset(zero_salt, 0, sizeof(zero_salt));
    size_t slen = strlen(salt), ilen = strlen(info);
    uint8_t prk[32];
    pv_hmac_sha256_raw(slen ? (const uint8_t *)salt : zero_salt, slen ? slen : 32u,
                       (const uint8_t *)ikm, strlen(ikm), prk);
    uint8_t *okm = (uint8_t *)prpl_rt_alloc((size_t)out_len);
    uint8_t *msg = (uint8_t *)prpl_rt_alloc(32u + ilen + 1u);
    uint8_t prev[32];
    size_t prev_len = 0u, pos = 0u;
    uint8_t counter = 1u;
    while (pos < (size_t)out_len) {
        if (prev_len > 0u)
            memcpy(msg, prev, prev_len);
        if (ilen > 0u)
            memcpy(msg + prev_len, info, ilen);
        msg[prev_len + ilen] = counter++;
        pv_hmac_sha256_raw(prk, 32u, msg, prev_len + ilen + 1u, prev);
        prev_len = 32u;
        size_t take = (size_t)out_len - pos;
        if (take > 32u)
            take = 32u;
        memcpy(okm + pos, prev, take);
        pos += take;
    }
    prpl_val_t res = pv_crypto_to_hex(okm, (size_t)out_len);
    pv_crypto_zeroize(prk, sizeof(prk));
    pv_crypto_zeroize(prev, sizeof(prev));
    pv_crypto_zeroize(okm, (size_t)out_len);
    pv_crypto_zeroize(msg, 32u + ilen + 1u);
    return res;
}

static void pv_chacha_qr(uint32_t s[16], int a, int b, int c, int d) {
    s[a] += s[b];
    s[d] = pv_cr_rotl32(s[d] ^ s[a], 16);
    s[c] += s[d];
    s[b] = pv_cr_rotl32(s[b] ^ s[c], 12);
    s[a] += s[b];
    s[d] = pv_cr_rotl32(s[d] ^ s[a], 8);
    s[c] += s[d];
    s[b] = pv_cr_rotl32(s[b] ^ s[c], 7);
}

static void pv_chacha20_block(const uint8_t key[32], uint32_t counter, const uint8_t nonce[12],
                              uint8_t out[64]) {
    uint32_t st[16], init[16];
    st[0] = 0x61707865u;
    st[1] = 0x3320646eu;
    st[2] = 0x79622d32u;
    st[3] = 0x6b206574u;
    for (int i = 0; i < 8; i++)
        st[4 + i] = pv_load_le32(key + i * 4);
    st[12] = counter;
    for (int i = 0; i < 3; i++)
        st[13 + i] = pv_load_le32(nonce + i * 4);
    memcpy(init, st, sizeof(st));
    for (int r = 0; r < 10; r++) {
        pv_chacha_qr(st, 0, 4, 8, 12);
        pv_chacha_qr(st, 1, 5, 9, 13);
        pv_chacha_qr(st, 2, 6, 10, 14);
        pv_chacha_qr(st, 3, 7, 11, 15);
        pv_chacha_qr(st, 0, 5, 10, 15);
        pv_chacha_qr(st, 1, 6, 11, 12);
        pv_chacha_qr(st, 2, 7, 8, 13);
        pv_chacha_qr(st, 3, 4, 9, 14);
    }
    for (int i = 0; i < 16; i++)
        pv_store_le32(out + i * 4, st[i] + init[i]);
}

static void pv_chacha20_xor(const uint8_t key[32], uint32_t counter, const uint8_t nonce[12],
                            const uint8_t *in, uint8_t *out, size_t len) {
    uint8_t blk[64];
    for (size_t off = 0; off < len; off += 64u) {
        pv_chacha20_block(key, counter + (uint32_t)(off / 64u), nonce, blk);
        size_t chunk = (len - off < 64u) ? (len - off) : 64u;
        for (size_t i = 0; i < chunk; i++)
            out[off + i] = in[off + i] ^ blk[i];
    }
    pv_crypto_zeroize(blk, sizeof(blk));
}

static void pv_poly1305_mac(const uint8_t otk[32], const uint8_t *msg, size_t len,
                            uint8_t out[16]) {
    uint64_t r0 = (pv_load_le32(otk) & 0x03ffffffu);
    uint64_t r1 = ((pv_load_le32(otk + 3) >> 2) & 0x03ffff03u);
    uint64_t r2 = ((pv_load_le32(otk + 6) >> 4) & 0x03ffc0ffu);
    uint64_t r3 = ((pv_load_le32(otk + 9) >> 6) & 0x03f03fffu);
    uint64_t r4 = ((pv_load_le32(otk + 12) >> 8) & 0x000fffffu);
    uint64_t s1 = r1 * 5u, s2 = r2 * 5u, s3 = r3 * 5u, s4 = r4 * 5u;
    uint64_t h0 = 0, h1 = 0, h2 = 0, h3 = 0, h4 = 0;
    for (size_t off = 0; off < len; off += 16u) {
        uint8_t blk[17];
        memset(blk, 0, sizeof(blk));
        size_t chunk = (len - off < 16u) ? (len - off) : 16u;
        memcpy(blk, msg + off, chunk);
        blk[chunk] = 1u;
        h0 += pv_load_le32(blk) & 0x03ffffffu;
        h1 += (pv_load_le32(blk + 3) >> 2) & 0x03ffffffu;
        h2 += (pv_load_le32(blk + 6) >> 4) & 0x03ffffffu;
        h3 += (pv_load_le32(blk + 9) >> 6) & 0x03ffffffu;
        h4 += ((uint64_t)pv_load_le32(blk + 12) >> 8) | ((uint64_t)blk[16] << 24);
        uint64_t d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
        uint64_t d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2;
        uint64_t d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3;
        uint64_t d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4;
        uint64_t d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;
        uint64_t c = d0 >> 26;
        h0 = d0 & 0x03ffffffu;
        d1 += c;
        c = d1 >> 26;
        h1 = d1 & 0x03ffffffu;
        d2 += c;
        c = d2 >> 26;
        h2 = d2 & 0x03ffffffu;
        d3 += c;
        c = d3 >> 26;
        h3 = d3 & 0x03ffffffu;
        d4 += c;
        c = d4 >> 26;
        h4 = d4 & 0x03ffffffu;
        h0 += c * 5u;
        c = h0 >> 26;
        h0 &= 0x03ffffffu;
        h1 += c;
    }
    uint64_t c = h1 >> 26;
    h1 &= 0x03ffffffu;
    h2 += c;
    c = h2 >> 26;
    h2 &= 0x03ffffffu;
    h3 += c;
    c = h3 >> 26;
    h3 &= 0x03ffffffu;
    h4 += c;
    c = h4 >> 26;
    h4 &= 0x03ffffffu;
    h0 += c * 5u;
    c = h0 >> 26;
    h0 &= 0x03ffffffu;
    h1 += c;
    uint64_t g0 = h0 + 5u;
    c = g0 >> 26;
    g0 &= 0x03ffffffu;
    uint64_t g1 = h1 + c;
    c = g1 >> 26;
    g1 &= 0x03ffffffu;
    uint64_t g2 = h2 + c;
    c = g2 >> 26;
    g2 &= 0x03ffffffu;
    uint64_t g3 = h3 + c;
    c = g3 >> 26;
    g3 &= 0x03ffffffu;
    uint64_t g4 = h4 + c - (1u << 26);
    uint64_t mask = (g4 >> 63) - 1u;
    h0 = (h0 & ~mask) | (g0 & mask);
    h1 = (h1 & ~mask) | (g1 & mask);
    h2 = (h2 & ~mask) | (g2 & mask);
    h3 = (h3 & ~mask) | (g3 & mask);
    h4 = (h4 & ~mask) | (g4 & mask);
    uint64_t f0 = (((h0) | (h1 << 26)) & 0xffffffffu) + (uint64_t)pv_load_le32(otk + 16);
    uint64_t f1 =
        ((((h1 >> 6) | (h2 << 20)) & 0xffffffffu) + (uint64_t)pv_load_le32(otk + 20) + (f0 >> 32));
    uint64_t f2 =
        ((((h2 >> 12) | (h3 << 14)) & 0xffffffffu) + (uint64_t)pv_load_le32(otk + 24) + (f1 >> 32));
    uint64_t f3 =
        ((((h3 >> 18) | (h4 << 8)) & 0xffffffffu) + (uint64_t)pv_load_le32(otk + 28) + (f2 >> 32));
    pv_store_le32(out, (uint32_t)f0);
    pv_store_le32(out + 4, (uint32_t)f1);
    pv_store_le32(out + 8, (uint32_t)f2);
    pv_store_le32(out + 12, (uint32_t)f3);
}

static void pv_aead_tag(const uint8_t key[32], const uint8_t nonce[12], const uint8_t *aad,
                        size_t alen, const uint8_t *ct, size_t clen, uint8_t tag[16]) {
    uint8_t blk0[64];
    pv_chacha20_block(key, 0u, nonce, blk0);
    size_t pa = (16u - (alen & 15u)) & 15u;
    size_t pc = (16u - (clen & 15u)) & 15u;
    size_t total = alen + pa + clen + pc + 16u;
    uint8_t *buf = (uint8_t *)prpl_rt_alloc(total);
    memset(buf, 0, total);
    if (alen > 0u)
        memcpy(buf, aad, alen);
    if (clen > 0u)
        memcpy(buf + alen + pa, ct, clen);
    uint64_t la = (uint64_t)alen, lc = (uint64_t)clen;
    size_t off = alen + pa + clen + pc;
    for (int i = 0; i < 8; i++) {
        buf[off + (size_t)i] = (uint8_t)((la >> (i * 8)) & 0xFFu);
        buf[off + 8u + (size_t)i] = (uint8_t)((lc >> (i * 8)) & 0xFFu);
    }
    pv_poly1305_mac(blk0, buf, total, tag);
    pv_crypto_zeroize(blk0, sizeof(blk0));
}

static prpl_val_t pv_crypto_aead_op(int is_encrypt, int argc, const prpl_val_t *argv) {
    uint8_t key[32], nonce[12];
    size_t klen = 0, nlen = 0;
    if (!pv_crypto_from_hex(argc > 0 ? pv_to_str(argv[0]) : "", key, 32u, &klen) || klen != 32u) {
        pv_crypto_zeroize(key, sizeof(key));
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_KEY);
    }
    if (!pv_crypto_from_hex(argc > 1 ? pv_to_str(argv[1]) : "", nonce, 12u, &nlen) || nlen != 12u) {
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_NONCE);
    }
    const char *payload = argc > 2 ? pv_to_str(argv[2]) : "";
    const char *aad = argc > 3 ? pv_to_str(argv[3]) : "";
    size_t alen = strlen(aad);
    if (is_encrypt) {
        size_t plen = strlen(payload);
        uint8_t *out = (uint8_t *)prpl_rt_alloc(plen + 16u);
        pv_chacha20_xor(key, 1u, nonce, (const uint8_t *)payload, out, plen);
        pv_aead_tag(key, nonce, (const uint8_t *)aad, alen, out, plen, out + plen);
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_crypto_to_hex(out, plen + 16u);
    }
    size_t hex_len = strlen(payload);
    size_t raw_cap = hex_len / 2u + 1u;
    uint8_t *raw = (uint8_t *)prpl_rt_alloc(raw_cap);
    size_t raw_len = 0u;
    if (!pv_crypto_from_hex(payload, raw, raw_cap, &raw_len) || raw_len < 16u) {
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    size_t clen = raw_len - 16u;
    uint8_t expected[16];
    pv_aead_tag(key, nonce, (const uint8_t *)aad, alen, raw, clen, expected);
    bool tag_ok = pv_crypto_ct_bytes_eq(raw + clen, expected, 16u);
    pv_crypto_zeroize(expected, sizeof(expected));
    if (!tag_ok) {
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    char *pt = (char *)prpl_rt_alloc(clen + 1u);
    pv_chacha20_xor(key, 1u, nonce, raw, (uint8_t *)pt, clen);
    pv_crypto_zeroize(key, sizeof(key));
    pv_crypto_zeroize(nonce, sizeof(nonce));
    if (!pv_enc_valid_utf8_no_nul((const uint8_t *)pt, clen)) {
        pv_crypto_zeroize(pt, clen);
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    pt[clen] = '\0';
    return pv_text(pt);
}

static prpl_val_t pv_crypto_random_hex(int64_t n) {
    if (n <= 0 || n > 1024)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    uint8_t buf[1024];
    FILE *f = fopen("/dev/urandom", "rb");
    if (!f)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    size_t got = fread(buf, 1u, (size_t)n, f);
    fclose(f);
    if (got != (size_t)n) {
        pv_crypto_zeroize(buf, sizeof(buf));
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t res = pv_crypto_to_hex(buf, (size_t)n);
    pv_crypto_zeroize(buf, sizeof(buf));
    return res;
#elif defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
    uint8_t buf[1024];
    if (__wasi_random_get(buf, (size_t)n) != __WASI_ERRNO_SUCCESS) {
        pv_crypto_zeroize(buf, sizeof(buf));
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t res = pv_crypto_to_hex(buf, (size_t)n);
    pv_crypto_zeroize(buf, sizeof(buf));
    return res;
#else
    return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
#endif
}

static prpl_val_t pv_crypto_ct_eq(const char *a, const char *b) {
    size_t la = strlen(a), lb = strlen(b);
    size_t n = la < lb ? la : lb;
    volatile uint8_t diff = (uint8_t)(la != lb);
    for (size_t i = 0; i < n; i++)
        diff |= (uint8_t)a[i] ^ (uint8_t)b[i];
    return pv_bool(diff == 0u);
}

#if !defined(PRPL_EMBEDDED_NO_STD)
static prpl_val_t pv_std_crypto_ext(const char *method, int argc, const prpl_val_t *argv);
#endif

static prpl_val_t pv_std_crypto_core(const char *method, const char *a0, const char *a1, int argc,
                                     const prpl_val_t *argv) {
    if (strcmp(method, "sha256") == 0) {
        uint8_t digest[32];
        pv_sha256_raw((const uint8_t *)a0, strlen(a0), digest);
        return pv_crypto_to_hex(digest, 32u);
    }
    if (strcmp(method, "hmac_sha256") == 0) {
        uint8_t mac[32];
        pv_hmac_sha256_raw((const uint8_t *)a0, strlen(a0), (const uint8_t *)a1, strlen(a1), mac);
        return pv_crypto_to_hex(mac, 32u);
    }
    if (strcmp(method, "hkdf_sha256") == 0) {
        int64_t len = (argc > 3 && argv[3].tag == PV_INT) ? argv[3].as.i : 0;
        return pv_hkdf_sha256(a0, a1, argc > 2 ? pv_to_str(argv[2]) : "", len);
    }
    if (strcmp(method, "encrypt") == 0 || strcmp(method, "decrypt") == 0)
        return pv_crypto_aead_op(strcmp(method, "encrypt") == 0, argc, argv);
    if (strcmp(method, "constant_time_eq") == 0)
        return pv_crypto_ct_eq(a0, a1);
    if (strcmp(method, "random_hex") == 0)
        return pv_crypto_random_hex((argc > 0 && argv[0].tag == PV_INT) ? argv[0].as.i : 0);
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_crypto(const char *method, int argc,
                                                const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    prpl_val_t core = pv_std_crypto_core(method, a0, a1, argc, argv);
    if (core.tag != PV_NULL)
        return core;
#if !defined(PRPL_EMBEDDED_NO_STD)
    return pv_std_crypto_ext(method, argc, argv);
#else
    return pv_null();
#endif
}
