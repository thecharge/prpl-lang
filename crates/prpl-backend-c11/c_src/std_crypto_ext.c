/* Pure ISO C11 extended std/crypto runtime (Task 18.8, zero external dependencies):
 * BLAKE3, FIPS 180-4 SHA-512, RFC 2104 HMAC-SHA512, RFC 2898 PBKDF2-HMAC-SHA256,
 * AES-256-GCM (std_aes_gcm.c), Ed25519/X25519 (std_curve25519.c), and RFC 7519 JWT HS256. */
#if !defined(PRPL_EMBEDDED_NO_STD)

/* ── Pure C11 BLAKE3 ─────────────────────────────────────────────────────── */

static const uint32_t prpl_b3_iv[8] = {0x6a09e667U, 0xbb67ae85U, 0x3c6ef372U, 0xa54ff53aU,
                                       0x510e527fU, 0x9b05688cU, 0x1f83d9abU, 0x5be0cd19U};
static const uint8_t prpl_b3_perm[16] = {2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8};

static uint32_t prpl_rotr32(uint32_t x, uint32_t n) { return (x >> n) | (x << (32U - n)); }

static void prpl_b3_g(uint32_t s[16], int a, int b, int c, int d, uint32_t mx, uint32_t my) {
    s[a] = s[a] + s[b] + mx;
    s[d] = prpl_rotr32(s[d] ^ s[a], 16);
    s[c] = s[c] + s[d];
    s[b] = prpl_rotr32(s[b] ^ s[c], 12);
    s[a] = s[a] + s[b] + my;
    s[d] = prpl_rotr32(s[d] ^ s[a], 8);
    s[c] = s[c] + s[d];
    s[b] = prpl_rotr32(s[b] ^ s[c], 7);
}

static void prpl_b3_compress(const uint32_t cv[8], const uint8_t blk[64], uint64_t ctr,
                             uint32_t blen, uint32_t flags, uint32_t out[16]) {
    uint32_t m[16];
    for (int i = 0; i < 16; i++) {
        m[i] = (uint32_t)blk[i * 4] | ((uint32_t)blk[i * 4 + 1] << 8) |
               ((uint32_t)blk[i * 4 + 2] << 16) | ((uint32_t)blk[i * 4 + 3] << 24);
    }
    uint32_t s[16] = {cv[0],         cv[1],
                      cv[2],         cv[3],
                      cv[4],         cv[5],
                      cv[6],         cv[7],
                      prpl_b3_iv[0], prpl_b3_iv[1],
                      prpl_b3_iv[2], prpl_b3_iv[3],
                      (uint32_t)ctr, (uint32_t)(ctr >> 32),
                      blen,          flags};
    for (int r = 0; r < 7; r++) {
        prpl_b3_g(s, 0, 4, 8, 12, m[0], m[1]);
        prpl_b3_g(s, 1, 5, 9, 13, m[2], m[3]);
        prpl_b3_g(s, 2, 6, 10, 14, m[4], m[5]);
        prpl_b3_g(s, 3, 7, 11, 15, m[6], m[7]);
        prpl_b3_g(s, 0, 5, 10, 15, m[8], m[9]);
        prpl_b3_g(s, 1, 6, 11, 12, m[10], m[11]);
        prpl_b3_g(s, 2, 7, 8, 13, m[12], m[13]);
        prpl_b3_g(s, 3, 4, 9, 14, m[14], m[15]);
        if (r < 6) {
            uint32_t next[16];
            for (int i = 0; i < 16; i++) {
                next[i] = m[prpl_b3_perm[i]];
            }
            memcpy(m, next, sizeof(m));
        }
    }
    for (int i = 0; i < 8; i++) {
        out[i] = s[i] ^ s[i + 8];
        out[i + 8] = s[i + 8] ^ cv[i];
    }
}

static void prpl_crypto_blake3(const uint8_t *data, size_t len, uint8_t out[32]) {
    uint32_t cv[8];
    memcpy(cv, prpl_b3_iv, sizeof(cv));
    size_t pos = 0;
    uint32_t block_idx = 0;
    while (len > pos + 64 && block_idx < 15) {
        uint32_t words[16];
        prpl_b3_compress(cv, data + pos, 0, 64, block_idx == 0 ? 1U : 0U, words);
        memcpy(cv, words, sizeof(cv));
        pos += 64;
        block_idx++;
    }
    uint8_t last[64] = {0};
    size_t rem = len > pos ? (len - pos < 64 ? len - pos : 64) : 0;
    if (rem > 0) {
        memcpy(last, data + pos, rem);
    }
    uint32_t words[16];
    prpl_b3_compress(cv, last, 0, (uint32_t)rem, 2U | 8U | (block_idx == 0 ? 1U : 0U), words);
    for (int i = 0; i < 8; i++) {
        out[i * 4] = (uint8_t)(words[i] & 0xffU);
        out[i * 4 + 1] = (uint8_t)((words[i] >> 8) & 0xffU);
        out[i * 4 + 2] = (uint8_t)((words[i] >> 16) & 0xffU);
        out[i * 4 + 3] = (uint8_t)((words[i] >> 24) & 0xffU);
    }
}

/* ── Pure C11 FIPS 180-4 SHA-512 & RFC 2104 HMAC-SHA512 ──────────────────── */

static const uint64_t prpl_sha512_k[80] = {
    0x428a2f98d728ae22ULL, 0x7137449123ef65cdULL, 0xb5c0fbcfec4d3b2fULL, 0xe9b5dba58189dbbcULL,
    0x3956c25bf348b538ULL, 0x59f111f1b605d019ULL, 0x923f82a4af194f9bULL, 0xab1c5ed5da6d8118ULL,
    0xd807aa98a3030242ULL, 0x12835b0145706fbeULL, 0x243185be4ee4b28cULL, 0x550c7dc3d5ffb4e2ULL,
    0x72be5d74f27b896fULL, 0x80deb1fe3b1696b1ULL, 0x9bdc06a725c71235ULL, 0xc19bf174cf692694ULL,
    0xe49b69c19ef14ad2ULL, 0xefbe4786384f25e3ULL, 0x0fc19dc68b8cd5b5ULL, 0x240ca1cc77ac9c65ULL,
    0x2de92c6f592b0275ULL, 0x4a7484aa6ea6e483ULL, 0x5cb0a9dcbd41fbd4ULL, 0x76f988da831153b5ULL,
    0x983e5152ee66dfabULL, 0xa831c66d2db43210ULL, 0xb00327c898fb213fULL, 0xbf597fc7beef0ee4ULL,
    0xc6e00bf33da88fc2ULL, 0xd5a79147930aa725ULL, 0x06ca6351e003826fULL, 0x142929670a0e6e70ULL,
    0x27b70a8546d22ffcULL, 0x2e1b21385c26c926ULL, 0x4d2c6dfc5ac42aedULL, 0x53380d139d95b3dfULL,
    0x650a73548baf63deULL, 0x766a0abb3c77b2a8ULL, 0x81c2c92e47edaee6ULL, 0x92722c851482353bULL,
    0xa2bfe8a14cf10364ULL, 0xa81a664bbc423001ULL, 0xc24b8b70d0f89791ULL, 0xc76c51a30654be30ULL,
    0xd192e819d6ef5218ULL, 0xd69906245565a910ULL, 0xf40e35855771202aULL, 0x106aa07032bbd1b8ULL,
    0x19a4c116b8d2d0c8ULL, 0x1e376c085141ab53ULL, 0x2748774cdf8eeb99ULL, 0x34b0bcb5e19b48a8ULL,
    0x391c0cb3c5c95a63ULL, 0x4ed8aa4ae3418acbULL, 0x5b9cca4f7763e373ULL, 0x682e6ff3d6b2b8a3ULL,
    0x748f82ee5defb2fcULL, 0x78a5636f43172f60ULL, 0x84c87814a1f0ab72ULL, 0x8cc702081a6439ecULL,
    0x90befffa23631e28ULL, 0xa4506cebde82bde9ULL, 0xbef9a3f7b2c67915ULL, 0xc67178f2e372532bULL,
    0xca273eceea26619cULL, 0xd186b8c721c0c207ULL, 0xeada7dd6cde0eb1eULL, 0xf57d4f7fee6ed178ULL,
    0x06f067aa72176fbaULL, 0x0a637dc5a2c898a6ULL, 0x113f9804bef90daeULL, 0x1b710b35131c471bULL,
    0x28db77f523047d84ULL, 0x32caab7b40c72493ULL, 0x3c9ebe0a15c9bebcULL, 0x431d67c49c100d4cULL,
    0x4cc5d4becb3e42b6ULL, 0x597f299cfc657e2aULL, 0x5fcb6fab3ad6faecULL, 0x6c44198c4a475817ULL,
};

static uint64_t prpl_rotr64(uint64_t x, unsigned n) { return (x >> n) | (x << (64u - n)); }

static void prpl_sha512_compress(uint64_t st[8], const uint8_t blk[128]) {
    uint64_t w[80];
    for (int i = 0; i < 16; i++) {
        const uint8_t *p = blk + i * 8;
        w[i] = ((uint64_t)p[0] << 56) | ((uint64_t)p[1] << 48) | ((uint64_t)p[2] << 40) |
               ((uint64_t)p[3] << 32) | ((uint64_t)p[4] << 24) | ((uint64_t)p[5] << 16) |
               ((uint64_t)p[6] << 8) | p[7];
    }
    for (int i = 16; i < 80; i++) {
        uint64_t s0 = prpl_rotr64(w[i - 15], 1) ^ prpl_rotr64(w[i - 15], 8) ^ (w[i - 15] >> 7);
        uint64_t s1 = prpl_rotr64(w[i - 2], 19) ^ prpl_rotr64(w[i - 2], 61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint64_t a = st[0], b = st[1], c = st[2], d = st[3], e = st[4], f = st[5], g = st[6], h = st[7];
    for (int i = 0; i < 80; i++) {
        uint64_t s1 = prpl_rotr64(e, 14) ^ prpl_rotr64(e, 18) ^ prpl_rotr64(e, 41);
        uint64_t ch = (e & f) ^ ((~e) & g);
        uint64_t t1 = h + s1 + ch + prpl_sha512_k[i] + w[i];
        uint64_t s0 = prpl_rotr64(a, 28) ^ prpl_rotr64(a, 34) ^ prpl_rotr64(a, 39);
        uint64_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint64_t t2 = s0 + maj;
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

static void prpl_crypto_sha512_raw(const uint8_t *data, size_t len, uint8_t out[64]) {
    uint64_t st[8] = {
        0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL, 0xa54ff53a5f1d36f1ULL,
        0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL, 0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL,
    };
    size_t padded = ((len + 17u + 127u) / 128u) * 128u;
    uint8_t sbuf[512];
    uint8_t *buf = (padded <= sizeof(sbuf)) ? sbuf : (uint8_t *)malloc(padded);
    if (!buf) {
        memset(out, 0, 64u);
        return;
    }
    memset(buf, 0, padded);
    if (len > 0u) {
        memcpy(buf, data, len);
    }
    buf[len] = 0x80u;
    uint64_t bits = (uint64_t)len * 8u;
    for (int i = 0; i < 8; i++) {
        buf[padded - 1u - (size_t)i] = (uint8_t)((bits >> (i * 8)) & 0xffu);
    }
    for (size_t off = 0; off < padded; off += 128u) {
        prpl_sha512_compress(st, buf + off);
    }
    if (buf != sbuf) {
        free(buf);
    }
    for (int i = 0; i < 8; i++) {
        for (int b = 0; b < 8; b++) {
            out[i * 8 + b] = (uint8_t)((st[i] >> ((7 - b) * 8)) & 0xffu);
        }
    }
}

static void prpl_crypto_hmac_sha512(const uint8_t *key, size_t klen, const uint8_t *data,
                                    size_t dlen, uint8_t out[64]) {
    uint8_t kblk[128] = {0};
    if (klen > 128u) {
        prpl_crypto_sha512_raw(key, klen, kblk);
    } else if (klen > 0u) {
        memcpy(kblk, key, klen);
    }
    uint8_t *ibuf = (uint8_t *)malloc(128u + dlen);
    uint8_t obuf[192];
    if (!ibuf) {
        pv_crypto_zeroize(kblk, sizeof(kblk));
        memset(out, 0, 64u);
        return;
    }
    for (int i = 0; i < 128; i++) {
        ibuf[i] = (uint8_t)(kblk[i] ^ 0x36u);
        obuf[i] = (uint8_t)(kblk[i] ^ 0x5cu);
    }
    if (dlen > 0u) {
        memcpy(ibuf + 128u, data, dlen);
    }
    prpl_crypto_sha512_raw(ibuf, 128u + dlen, obuf + 128u);
    pv_crypto_zeroize(ibuf, 128u + dlen);
    free(ibuf);
    prpl_crypto_sha512_raw(obuf, 192u, out);
    pv_crypto_zeroize(kblk, sizeof(kblk));
    pv_crypto_zeroize(obuf, sizeof(obuf));
}

static bool prpl_crypto_pbkdf2_sha256(const uint8_t *pass, size_t plen, const uint8_t *salt,
                                      size_t slen, int iters, uint8_t *dk, size_t dk_len) {
    if (iters <= 0 || dk_len == 0u) {
        return false;
    }
    uint8_t sb_stack[128];
    uint8_t *sb = (slen <= sizeof(sb_stack) - 4u) ? sb_stack : (uint8_t *)malloc(slen + 4u);
    if (!sb) {
        return false;
    }
    if (slen > 0u) {
        memcpy(sb, salt, slen);
    }
    uint32_t ist[8], ost[8];
    pv_hmac_sha256_init(pass, plen, ist, ost);
    size_t pos = 0;
    for (uint32_t blk = 1; pos < dk_len; blk++) {
        sb[slen] = (uint8_t)(blk >> 24);
        sb[slen + 1] = (uint8_t)(blk >> 16);
        sb[slen + 2] = (uint8_t)(blk >> 8);
        sb[slen + 3] = (uint8_t)blk;
        uint8_t u[32], t[32];
        pv_hmac_sha256_eval(ist, ost, sb, slen + 4u, u);
        memcpy(t, u, 32u);
        for (int it = 1; it < iters; it++) {
            pv_hmac_sha256_eval(ist, ost, u, 32u, u);
            for (int j = 0; j < 32; j++) {
                t[j] ^= u[j];
            }
        }
        size_t take = (dk_len - pos < 32u) ? (dk_len - pos) : 32u;
        memcpy(dk + pos, t, take);
        pv_crypto_zeroize(u, sizeof(u));
        pv_crypto_zeroize(t, sizeof(t));
        pos += take;
    }
    pv_crypto_zeroize(ist, sizeof(ist));
    pv_crypto_zeroize(ost, sizeof(ost));
    if (sb != sb_stack) {
        free(sb);
    }
    return true;
}

static bool pv_hex_exact(const char *hex, uint8_t *out, size_t want) {
    size_t got = 0;
    return pv_crypto_from_hex(hex, out, want, &got) && got == want;
}

static bool prpl_fill_csprng(uint8_t *out, size_t n) {
    prpl_val_t rnd = pv_crypto_random_hex((int64_t)n);
    if (rnd.tag != PV_TEXT || !rnd.as.s) {
        return false;
    }
    return pv_hex_exact(rnd.as.s, out, n);
}

static prpl_val_t pv_crypto_keygen_ed(void) {
    uint8_t sk[32], pk[32];
    if (!prpl_fill_csprng(sk, 32u)) {
        pv_crypto_zeroize(sk, sizeof(sk));
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_ed25519_pubkey(sk, pk);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "private_hex", pv_crypto_to_hex(sk, 32u));
    pv_rec_set_mut(rec.as.rec, "public_hex", pv_crypto_to_hex(pk, 32u));
    pv_crypto_zeroize(sk, sizeof(sk));
    return rec;
}

static prpl_val_t pv_crypto_keygen_x25519(void) {
    uint8_t sk[32], pk[32], base[32] = {9};
    if (!prpl_fill_csprng(sk, 32u) || !prpl_x25519_scalarmult(pk, sk, base)) {
        pv_crypto_zeroize(sk, sizeof(sk));
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "private_hex", pv_crypto_to_hex(sk, 32u));
    pv_rec_set_mut(rec.as.rec, "public_hex", pv_crypto_to_hex(pk, 32u));
    pv_crypto_zeroize(sk, sizeof(sk));
    return rec;
}

static prpl_val_t pv_crypto_jwt_sign(const char *payload, const char *secret) {
    static const char hdr[] = "{\"alg\":\"HS256\",\"typ\":\"JWT\"}";
    prpl_val_t h64 = pv_enc_b64_bytes(hdr, sizeof(hdr) - 1u, prpl_enc_b64_url, false);
    prpl_val_t p64 = pv_enc_b64_bytes(payload, strlen(payload), prpl_enc_b64_url, false);
    prpl_sbuf_t input = {0};
    sb_append(&input, h64.as.s);
    sb_append(&input, ".");
    sb_append(&input, p64.as.s);
    uint8_t mac[32];
    pv_hmac_sha256_raw((const uint8_t *)secret, strlen(secret), (const uint8_t *)input.data,
                       strlen(input.data), mac);
    prpl_val_t s64 = pv_enc_b64_bytes((const char *)mac, 32u, prpl_enc_b64_url, false);
    pv_crypto_zeroize(mac, sizeof(mac));
    sb_append(&input, ".");
    sb_append(&input, s64.as.s);
    return pv_text(input.data ? input.data : "");
}

static bool pv_crypto_jwt_header_is_hs256(const char *token, const char *d1) {
    size_t hlen = (size_t)(d1 - token);
    if (hlen == 0u) {
        return false;
    }
    char *hb64 = (char *)prpl_rt_alloc(hlen + 1u);
    memcpy(hb64, token, hlen);
    hb64[hlen] = '\0';
    prpl_val_t hraw = pv_enc_b64_decode_impl(hb64, true, false);
    if (hraw.tag != PV_TEXT || !hraw.as.s || pv_contains_zero(hraw)) {
        return false;
    }
    hraw.origin = PRPL_JSON_SOURCE;
    prpl_val_t hdr = pv_parse_json(hraw);
    if (hdr.tag != PV_REC || !hdr.as.rec) {
        return false;
    }
    prpl_val_t alg = pv_rec_get_field(hdr, "alg");
    return alg.tag == PV_TEXT && alg.as.s && pv_text_bytes(alg) == 5u &&
           strcmp(alg.as.s, "HS256") == 0;
}

static prpl_val_t pv_crypto_jwt_verify(const char *token, const char *secret) {
    const char *d1 = strchr(token, '.');
    const char *d2 = d1 ? strchr(d1 + 1, '.') : NULL;
    if (!d1 || !d2 || strchr(d2 + 1, '.') != NULL) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    if (!pv_crypto_jwt_header_is_hs256(token, d1)) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    uint8_t mac[32];
    pv_hmac_sha256_raw((const uint8_t *)secret, strlen(secret), (const uint8_t *)token,
                       (size_t)(d2 - token), mac);
    prpl_val_t want = pv_enc_b64_bytes((const char *)mac, 32u, prpl_enc_b64_url, false);
    pv_crypto_zeroize(mac, sizeof(mac));
    const char *got = d2 + 1;
    if (strlen(got) != strlen(want.as.s) ||
        !pv_crypto_ct_bytes_eq((const uint8_t *)got, (const uint8_t *)want.as.s, strlen(got))) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    size_t plen = (size_t)(d2 - (d1 + 1));
    char *pb64 = (char *)prpl_rt_alloc(plen + 1u);
    memcpy(pb64, d1 + 1, plen);
    pb64[plen] = '\0';
    return pv_enc_b64_decode_impl(pb64, true, false);
}

static prpl_val_t pv_crypto_aes_gcm_dec(const uint8_t key[32], const uint8_t nonce[12],
                                        const char *data, const char *aad) {
    size_t hlen = strlen(data);
    if ((hlen & 1u) != 0u || hlen < 32u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t clen = hlen / 2u, got = 0;
    uint8_t *ct = (uint8_t *)malloc(clen);
    char *pt = (char *)prpl_rt_alloc(clen + 1u);
    bool ok = ct && pv_crypto_from_hex(data, ct, clen, &got) && got >= 16u &&
              prpl_crypto_aes256_gcm_decrypt(key, nonce, ct, got, (const uint8_t *)aad, strlen(aad),
                                             (uint8_t *)pt);
    free(ct);
    if (!ok) {
        pv_crypto_zeroize(pt, clen);
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    pt[got - 16u] = '\0';
    return pv_text_n(pt, got - 16u);
}

static prpl_val_t pv_crypto_aes_gcm_op(bool is_enc, int argc, const prpl_val_t *argv) {
    const char *khex = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *nhex = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *data = argc > 2 ? pv_to_str(argv[2]) : "";
    const char *aad = argc > 3 ? pv_to_str(argv[3]) : "";
    uint8_t key[32], nonce[12];
    if (!pv_hex_exact(khex, key, 32u) || !pv_hex_exact(nhex, nonce, 12u)) {
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    if (!is_enc) {
        prpl_val_t res = pv_crypto_aes_gcm_dec(key, nonce, data, aad);
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return res;
    }
    size_t plen = (argc > 2 && argv[2].tag == PV_TEXT) ? pv_text_bytes(argv[2]) : strlen(data);
    uint8_t *out = (uint8_t *)malloc(plen + 16u);
    if (!out) {
        pv_crypto_zeroize(key, sizeof(key));
        pv_crypto_zeroize(nonce, sizeof(nonce));
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_crypto_aes256_gcm_encrypt(key, nonce, (const uint8_t *)data, plen, (const uint8_t *)aad,
                                   strlen(aad), out);
    pv_crypto_zeroize(key, sizeof(key));
    pv_crypto_zeroize(nonce, sizeof(nonce));
    prpl_val_t res = pv_crypto_to_hex(out, plen + 16u);
    free(out);
    return res;
}

static prpl_val_t pv_std_crypto_ext_ed(const char *method, const char *a0, const char *a1, int argc,
                                       const prpl_val_t *argv) {
    if (strcmp(method, "ed25519_keygen") == 0) {
        return pv_crypto_keygen_ed();
    }
    if (strcmp(method, "ed25519_sign") == 0) {
        uint8_t sk[32], sig[64];
        if (!pv_hex_exact(a0, sk, 32u)) {
            pv_crypto_zeroize(sk, sizeof(sk));
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_ed25519_sign_raw(sk, (const uint8_t *)a1, strlen(a1), sig);
        pv_crypto_zeroize(sk, sizeof(sk));
        return pv_crypto_to_hex(sig, 64u);
    }
    if (strcmp(method, "ed25519_verify") == 0) {
        uint8_t pk[32], sig[64];
        const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
        if (!pv_hex_exact(a0, pk, 32u) || !pv_hex_exact(a2, sig, 64u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_bool(prpl_ed25519_verify_raw(pk, (const uint8_t *)a1, strlen(a1), sig));
    }
    return pv_null();
}

static prpl_val_t pv_std_crypto_jwt_paseto(const char *method, int argc, const prpl_val_t *argv);

static prpl_val_t pv_std_crypto_ext_keys(const char *method, const char *a0, const char *a1,
                                         int argc, const prpl_val_t *argv) {
    prpl_val_t ed = pv_std_crypto_ext_ed(method, a0, a1, argc, argv);
    if (ed.tag != PV_NULL) {
        return ed;
    }
    if (strcmp(method, "x25519_keygen") == 0) {
        return pv_crypto_keygen_x25519();
    }
    if (strcmp(method, "x25519_shared_secret") == 0) {
        uint8_t sk[32], pk[32], ss[32];
        if (!pv_hex_exact(a0, sk, 32u) || !pv_hex_exact(a1, pk, 32u)) {
            pv_crypto_zeroize(sk, sizeof(sk));
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_val_t res = prpl_x25519_scalarmult(ss, sk, pk)
                             ? pv_crypto_to_hex(ss, 32u)
                             : pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
        pv_crypto_zeroize(sk, sizeof(sk));
        pv_crypto_zeroize(ss, sizeof(ss));
        return res;
    }
    if (strcmp(method, "random_bytes") == 0) {
        return pv_crypto_random_hex((argc > 0 && argv[0].tag == PV_INT) ? argv[0].as.i : 0);
    }
    if (strcmp(method, "jwt_sign_hs256") == 0) {
        return pv_crypto_jwt_sign(a0, a1);
    }
    if (strcmp(method, "jwt_verify_hs256") == 0) {
        return pv_crypto_jwt_verify(a0, a1);
    }
    return pv_std_crypto_jwt_paseto(method, argc, argv);
}

static prpl_val_t pv_crypto_pbkdf2_call(const char *a0, const char *a1, int argc,
                                        const prpl_val_t *argv) {
    int64_t iters_i64 = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
    int64_t dklen_i64 = (argc > 3 && argv[3].tag == PV_INT) ? argv[3].as.i : 0;
    if (iters_i64 < 1 || iters_i64 > INT64_C(10000000) || dklen_i64 < 1 || dklen_i64 > 1024) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    int iters = (int)iters_i64;
    size_t dklen = (size_t)dklen_i64;
    uint8_t *dk = (uint8_t *)malloc(dklen);
    if (!dk) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    bool ok = prpl_crypto_pbkdf2_sha256((const uint8_t *)a0, strlen(a0), (const uint8_t *)a1,
                                        strlen(a1), iters, dk, dklen);
    prpl_val_t res =
        ok ? pv_crypto_to_hex(dk, dklen) : pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    pv_crypto_zeroize(dk, dklen);
    free(dk);
    return res;
}

static prpl_val_t pv_std_crypto_ext(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "sha512") == 0) {
        uint8_t dig[64];
        prpl_crypto_sha512_raw((const uint8_t *)a0, strlen(a0), dig);
        return pv_crypto_to_hex(dig, 64u);
    }
    if (strcmp(method, "blake3") == 0) {
        uint8_t dig[32];
        prpl_crypto_blake3((const uint8_t *)a0, strlen(a0), dig);
        return pv_crypto_to_hex(dig, 32u);
    }
    if (strcmp(method, "hmac_sha512") == 0) {
        uint8_t mac[64];
        prpl_crypto_hmac_sha512((const uint8_t *)a0, strlen(a0), (const uint8_t *)a1, strlen(a1),
                                mac);
        return pv_crypto_to_hex(mac, 64u);
    }
    if (strcmp(method, "pbkdf2_sha256") == 0) {
        return pv_crypto_pbkdf2_call(a0, a1, argc, argv);
    }
    if (strcmp(method, "aes256_gcm_encrypt") == 0 || strcmp(method, "aes256_gcm_decrypt") == 0) {
        return pv_crypto_aes_gcm_op(strcmp(method, "aes256_gcm_encrypt") == 0, argc, argv);
    }
    return pv_std_crypto_ext_keys(method, a0, a1, argc, argv);
}
#endif
