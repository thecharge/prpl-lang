/* Pure-MIT ISO C11 EdDSA JWT (RFC 8037), JWKS (RFC 7517), and PASETO v4 (v4.public & v4.local).
 * Zero external dependencies; relies on prpl_ed25519_* from std_curve25519.c. */
#if !defined(PRPL_EMBEDDED_NO_STD)
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if !defined(__wasm__)
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#endif

static bool prpl_jp_ct_eq(const uint8_t *a, const uint8_t *b, size_t n) {
    uint8_t d = 0;
    for (size_t i = 0; i < n; i++) {
        d |= (uint8_t)(a[i] ^ b[i]);
    }
    return d == 0;
}

/* ── Base64url (No Padding) ──────────────────────────────────────────────── */

static const char PRPL_B64U[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

static size_t prpl_b64u_enc_len(size_t n) { return (n / 3) * 4 + (n % 3 ? (n % 3) + 1 : 0); }

static char *prpl_b64u_encode(const uint8_t *d, size_t n) {
    size_t cap = prpl_b64u_enc_len(n);
    char *out = (char *)malloc(cap + 1);
    if (!out) {
        return NULL;
    }
    size_t o = 0;
    for (size_t i = 0; i < n; i += 3) {
        size_t rem = n - i;
        uint32_t v = ((uint32_t)d[i] << 16) | (rem > 1 ? ((uint32_t)d[i + 1] << 8) : 0u) |
                     (rem > 2 ? (uint32_t)d[i + 2] : 0u);
        out[o++] = PRPL_B64U[(v >> 18) & 63u];
        out[o++] = PRPL_B64U[(v >> 12) & 63u];
        if (rem > 1) {
            out[o++] = PRPL_B64U[(v >> 6) & 63u];
        }
        if (rem > 2) {
            out[o++] = PRPL_B64U[v & 63u];
        }
    }
    out[o] = '\0';
    return out;
}

static int prpl_b64u_val(char c) {
    if (c >= 'A' && c <= 'Z') {
        return c - 'A';
    }
    if (c >= 'a' && c <= 'z') {
        return c - 'a' + 26;
    }
    if (c >= '0' && c <= '9') {
        return c - '0' + 52;
    }
    if (c == '-') {
        return 62;
    }
    if (c == '_') {
        return 63;
    }
    return -1;
}

static bool prpl_b64u_decode_into(const char *s, size_t slen, uint8_t *out, size_t cap,
                                  size_t *out_len) {
    if (slen % 4 == 1 || (slen * 3) / 4 > cap) {
        return false;
    }
    size_t o = 0;
    for (size_t i = 0; i < slen; i += 4) {
        size_t rem = slen - i;
        int v0 = prpl_b64u_val(s[i]), v1 = prpl_b64u_val(s[i + 1]);
        if (v0 < 0 || v1 < 0) {
            return false;
        }
        out[o++] = (uint8_t)((v0 << 2) | (v1 >> 4));
        if (rem > 2) {
            int v2 = prpl_b64u_val(s[i + 2]);
            if (v2 < 0) {
                return false;
            }
            out[o++] = (uint8_t)(((v1 & 0x0f) << 4) | (v2 >> 2));
            if (rem > 3) {
                int v3 = prpl_b64u_val(s[i + 3]);
                if (v3 < 0) {
                    return false;
                }
                out[o++] = (uint8_t)(((v2 & 0x03) << 6) | v3);
            }
        }
    }
    *out_len = o;
    return true;
}

static uint8_t *prpl_b64u_decode(const char *s, size_t slen, size_t *out_len) {
    if (slen % 4 == 1) {
        return NULL;
    }
    size_t cap = (slen * 3) / 4 + 1;
    uint8_t *out = (uint8_t *)malloc(cap);
    if (!out) {
        return NULL;
    }
    if (!prpl_b64u_decode_into(s, slen, out, cap, out_len)) {
        free(out);
        return NULL;
    }
    return out;
}

/* ── RFC 7693 Keyed BLAKE2b ──────────────────────────────────────────────── */

static const uint64_t PRPL_B2B_IV[8] = {
    0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL, 0xa54ff53a5f1d36f1ULL,
    0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL, 0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL};
static const uint8_t PRPL_B2B_SIGMA[10][16] = {
    {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15},
    {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
    {11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4},
    {7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8},
    {9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13},
    {2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9},
    {12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11},
    {13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10},
    {6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5},
    {10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0}};

static uint64_t prpl_rotr64_jp(uint64_t x, unsigned n) { return (x >> n) | (x << (64u - n)); }

static void prpl_b2b_g(uint64_t v[16], int a, int b, int c, int d, uint64_t x, uint64_t y) {
    v[a] += v[b] + x;
    v[d] = prpl_rotr64_jp(v[d] ^ v[a], 32);
    v[c] += v[d];
    v[b] = prpl_rotr64_jp(v[b] ^ v[c], 24);
    v[a] += v[b] + y;
    v[d] = prpl_rotr64_jp(v[d] ^ v[a], 16);
    v[c] += v[d];
    v[b] = prpl_rotr64_jp(v[b] ^ v[c], 63);
}

static void prpl_b2b_compress(uint64_t h[8], const uint8_t blk[128], uint64_t t, bool last) {
    uint64_t m[16], v[16];
    for (int i = 0; i < 16; i++) {
        m[i] = 0;
        for (int k = 0; k < 8; k++) {
            m[i] |= (uint64_t)blk[i * 8 + k] << (8u * k);
        }
    }
    memcpy(v, h, 64);
    memcpy(v + 8, PRPL_B2B_IV, 64);
    v[12] ^= t;
    if (last) {
        v[14] = ~v[14];
    }
    for (int r = 0; r < 12; r++) {
        const uint8_t *s = PRPL_B2B_SIGMA[r % 10];
        prpl_b2b_g(v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        prpl_b2b_g(v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        prpl_b2b_g(v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        prpl_b2b_g(v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        prpl_b2b_g(v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        prpl_b2b_g(v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        prpl_b2b_g(v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        prpl_b2b_g(v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for (int i = 0; i < 8; i++) {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

static bool prpl_blake2b_keyed(const uint8_t *key, size_t klen, const uint8_t *data, size_t dlen,
                               uint8_t *out, size_t olen) {
    uint64_t h[8];
    memcpy(h, PRPL_B2B_IV, sizeof(h));
    h[0] ^= 0x01010000ULL ^ ((uint64_t)klen << 8) ^ (uint64_t)olen;
    size_t total = (klen > 0 ? 128u : 0u) + dlen;
    uint8_t *buf = (uint8_t *)calloc(total > 0 ? total : 1u, 1);
    if (!buf) {
        return false;
    }
    if (klen > 0) {
        memcpy(buf, key, klen);
    }
    if (dlen > 0) {
        memcpy(buf + (klen > 0 ? 128u : 0u), data, dlen);
    }
    size_t pos = 0;
    while (pos + 128 < total) {
        prpl_b2b_compress(h, buf + pos, (uint64_t)(pos + 128), false);
        pos += 128;
    }
    uint8_t last[128] = {0};
    if (total > pos) {
        memcpy(last, buf + pos, total - pos);
    }
    prpl_b2b_compress(h, last, (uint64_t)total, true);
    free(buf);
    uint8_t full[64];
    for (int i = 0; i < 8; i++) {
        for (int k = 0; k < 8; k++) {
            full[i * 8 + k] = (uint8_t)((h[i] >> (8u * k)) & 0xffu);
        }
    }
    memcpy(out, full, olen);
    return true;
}

/* ── XChaCha20 ───────────────────────────────────────────────────────────── */

static uint32_t prpl_rotl32_jp(uint32_t x, unsigned n) { return (x << n) | (x >> (32u - n)); }
static uint32_t prpl_le32_jp(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static void prpl_cc_qr(uint32_t s[16], int a, int b, int c, int d) {
    s[a] += s[b];
    s[d] = prpl_rotl32_jp(s[d] ^ s[a], 16);
    s[c] += s[d];
    s[b] = prpl_rotl32_jp(s[b] ^ s[c], 12);
    s[a] += s[b];
    s[d] = prpl_rotl32_jp(s[d] ^ s[a], 8);
    s[c] += s[d];
    s[b] = prpl_rotl32_jp(s[b] ^ s[c], 7);
}

static void prpl_cc_rounds(uint32_t s[16]) {
    for (int r = 0; r < 10; r++) {
        prpl_cc_qr(s, 0, 4, 8, 12);
        prpl_cc_qr(s, 1, 5, 9, 13);
        prpl_cc_qr(s, 2, 6, 10, 14);
        prpl_cc_qr(s, 3, 7, 11, 15);
        prpl_cc_qr(s, 0, 5, 10, 15);
        prpl_cc_qr(s, 1, 6, 11, 12);
        prpl_cc_qr(s, 2, 7, 8, 13);
        prpl_cc_qr(s, 3, 4, 9, 14);
    }
}

static void prpl_xchacha20_xor(const uint8_t key[32], const uint8_t nonce[24], const uint8_t *in,
                               uint8_t *out, size_t len) {
    uint32_t hs[16] = {0x61707865u, 0x3320646eu, 0x79622d32u, 0x6b206574u};
    for (int i = 0; i < 8; i++) {
        hs[4 + i] = prpl_le32_jp(key + 4 * i);
    }
    for (int i = 0; i < 4; i++) {
        hs[12 + i] = prpl_le32_jp(nonce + 4 * i);
    }
    prpl_cc_rounds(hs);
    uint32_t base[16] = {0x61707865u,
                         0x3320646eu,
                         0x79622d32u,
                         0x6b206574u,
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
                         prpl_le32_jp(nonce + 16),
                         prpl_le32_jp(nonce + 20)};
    for (size_t off = 0, bi = 0; off < len; off += 64, bi++) {
        base[12] = (uint32_t)bi;
        uint32_t st[16];
        memcpy(st, base, sizeof(st));
        prpl_cc_rounds(st);
        for (int i = 0; i < 16; i++) {
            st[i] += base[i];
        }
        size_t take = len - off < 64 ? len - off : 64;
        for (size_t i = 0; i < take; i++) {
            out[off + i] = (uint8_t)(in[off + i] ^ ((st[i / 4] >> (8u * (i % 4))) & 0xffu));
        }
    }
}

/* ── RFC 8037 EdDSA JWT & RFC 7517 JWKS ──────────────────────────────────── */

static char *prpl_jwt_eddsa_sign_hdr(const char *hdr_json, const char *payload,
                                     const uint8_t seed[32]) {
    char *hb = prpl_b64u_encode((const uint8_t *)hdr_json, strlen(hdr_json));
    char *pb = prpl_b64u_encode((const uint8_t *)payload, strlen(payload));
    if (!hb || !pb) {
        free(hb);
        free(pb);
        return NULL;
    }
    size_t hlen = strlen(hb), plen = strlen(pb);
    char *si = (char *)malloc(hlen + 1 + plen + 1);
    if (!si) {
        free(hb);
        free(pb);
        return NULL;
    }
    memcpy(si, hb, hlen);
    si[hlen] = '.';
    memcpy(si + hlen + 1, pb, plen + 1);
    free(hb);
    free(pb);
    uint8_t sig[64];
    prpl_ed25519_sign_raw(seed, (const uint8_t *)si, hlen + 1 + plen, sig);
    char *sb = prpl_b64u_encode(sig, 64);
    if (!sb) {
        free(si);
        return NULL;
    }
    size_t slen = strlen(sb);
    char *tok = (char *)malloc(hlen + 1 + plen + 1 + slen + 1);
    if (tok) {
        memcpy(tok, si, hlen + 1 + plen);
        tok[hlen + 1 + plen] = '.';
        memcpy(tok + hlen + 1 + plen + 1, sb, slen + 1);
    }
    free(si);
    free(sb);
    return tok;
}

static char *prpl_jwt_eddsa_sign(const char *payload_json, const uint8_t seed[32]) {
    return prpl_jwt_eddsa_sign_hdr("{\"alg\":\"EdDSA\",\"typ\":\"JWT\"}", payload_json, seed);
}

static bool prpl_json_find_str(const char *json, size_t jlen, const char *key, const char **val_out,
                               size_t *vlen_out) {
    char pat[64];
    int pn = snprintf(pat, sizeof(pat), "\"%s\"", key);
    if (pn <= 0 || (size_t)pn >= sizeof(pat)) {
        return false;
    }
    const char *p = strstr(json, pat);
    if (!p || (size_t)(p - json) >= jlen) {
        return false;
    }
    p += pn;
    while (*p == ' ' || *p == '\t') {
        p++;
    }
    if (*p != ':') {
        return false;
    }
    p++;
    while (*p == ' ' || *p == '\t') {
        p++;
    }
    if (*p != '"') {
        return false;
    }
    p++;
    const char *end = strchr(p, '"');
    if (!end || (size_t)(end - json) >= jlen) {
        return false;
    }
    *val_out = p;
    *vlen_out = (size_t)(end - p);
    return true;
}

static bool prpl_json_find_u64(const char *json, const char *key, uint64_t *out) {
    char pat[64];
    int pn = snprintf(pat, sizeof(pat), "\"%s\"", key);
    if (pn <= 0 || (size_t)pn >= sizeof(pat)) {
        return false;
    }
    const char *p = strstr(json, pat);
    if (!p) {
        return false;
    }
    p += pn;
    while (*p == ' ' || *p == '\t') {
        p++;
    }
    if (*p != ':') {
        return false;
    }
    p++;
    while (*p == ' ' || *p == '\t') {
        p++;
    }
    if (*p < '0' || *p > '9') {
        return false;
    }
    uint64_t v = 0;
    while (*p >= '0' && *p <= '9') {
        v = v * 10u + (uint64_t)(*p++ - '0');
    }
    *out = v;
    return true;
}

static bool prpl_json_eq_str(const char *json, size_t jlen, const char *key, const char *want) {
    const char *v = NULL;
    size_t vl = 0, wl = strlen(want);
    return prpl_json_find_str(json, jlen, key, &v, &vl) && vl == wl && memcmp(v, want, wl) == 0;
}

static char *prpl_b64u_decode_str(const char *s, size_t slen, size_t *out_len) {
    uint8_t *raw = prpl_b64u_decode(s, slen, out_len);
    if (!raw) {
        return NULL;
    }
    char *str = (char *)malloc(*out_len + 1);
    if (str) {
        memcpy(str, raw, *out_len);
        str[*out_len] = '\0';
    }
    free(raw);
    return str;
}

static bool prpl_jwt_header_is_eddsa(const char *hdr_b64, size_t h_b64_len) {
    size_t hlen = 0;
    char hstack[256];
    if ((h_b64_len * 3) / 4 + 1 <= sizeof(hstack)) {
        if (!prpl_b64u_decode_into(hdr_b64, h_b64_len, (uint8_t *)hstack, sizeof(hstack) - 1,
                                   &hlen)) {
            return false;
        }
        hstack[hlen] = '\0';
        return prpl_json_eq_str(hstack, hlen, "alg", "EdDSA");
    }
    char *hstr = prpl_b64u_decode_str(hdr_b64, h_b64_len, &hlen);
    bool ok = hstr && prpl_json_eq_str(hstr, hlen, "alg", "EdDSA");
    free(hstr);
    return ok;
}

static char *prpl_jwt_eddsa_verify(const char *token, const uint8_t pk[32], uint64_t now_unix) {
    const char *d1 = strchr(token, '.');
    const char *d2 = d1 ? strchr(d1 + 1, '.') : NULL;
    if (!d2 || strchr(d2 + 1, '.') != NULL) {
        return NULL;
    }
    if (!prpl_jwt_header_is_eddsa(token, (size_t)(d1 - token))) {
        return NULL;
    }
    uint8_t sig[68];
    size_t slen = 0, plen = 0, s_b64_len = strlen(d2 + 1);
    bool sig_ok = s_b64_len <= 90u &&
                  prpl_b64u_decode_into(d2 + 1, s_b64_len, sig, sizeof(sig), &slen) && slen == 64 &&
                  prpl_ed25519_verify_raw(pk, (const uint8_t *)token, (size_t)(d2 - token), sig);
    if (!sig_ok) {
        return NULL;
    }
    char *pstr = prpl_b64u_decode_str(d1 + 1, (size_t)(d2 - (d1 + 1)), &plen);
    if (!pstr) {
        return NULL;
    }
    uint64_t exp = 0;
    if (now_unix > 0 && prpl_json_find_u64(pstr, "exp", &exp) && now_unix >= exp) {
        free(pstr);
        return NULL;
    }
    return pstr;
}

static char *prpl_jwks_export_ed25519(const char *kid, const uint8_t pk[32]) {
    char *xb = prpl_b64u_encode(pk, 32);
    if (!xb) {
        return NULL;
    }
    size_t cap = strlen(kid) + strlen(xb) + 128;
    char *out = (char *)malloc(cap);
    if (out) {
        snprintf(out, cap,
                 "{\"keys\":[{\"kty\":\"OKP\",\"crv\":\"Ed25519\",\"alg\":\"EdDSA\",\"use\":"
                 "\"sig\",\"kid\":\"%s\",\"x\":\"%s\"}]}",
                 kid, xb);
    }
    free(xb);
    return out;
}

static bool prpl_jwks_lookup_ed25519(const char *jwks, const char *kid, uint8_t pk_out[32]) {
    char needle[96];
    int nn = snprintf(needle, sizeof(needle), "\"kid\":\"%s\"", kid);
    const char *pos = (nn > 0 && (size_t)nn < sizeof(needle)) ? strstr(jwks, needle) : NULL;
    if (!pos) {
        return false;
    }
    const char *obj = pos;
    while (obj > jwks && *obj != '{') {
        obj--;
    }
    const char *end = strchr(pos, '}');
    if (*obj != '{' || !end) {
        return false;
    }
    size_t olen = (size_t)(end - obj + 1);
    const char *x = NULL;
    size_t xl = 0, dlen = 0;
    if (!prpl_json_eq_str(obj, olen, "kty", "OKP") ||
        !prpl_json_eq_str(obj, olen, "crv", "Ed25519")) {
        return false;
    }
    if (!prpl_json_find_str(obj, olen, "x", &x, &xl)) {
        return false;
    }
    uint8_t *raw = prpl_b64u_decode(x, xl, &dlen);
    bool ok = raw && dlen == 32;
    if (ok) {
        memcpy(pk_out, raw, 32);
    }
    free(raw);
    return ok;
}

/* ── PASETO v4 (v4.public. & v4.local.) ──────────────────────────────────── */

static void prpl_le64_put(uint8_t *p, uint64_t v) {
    for (int i = 0; i < 8; i++) {
        p[i] = (uint8_t)((v >> (8u * i)) & 0xffu);
    }
}

static uint8_t *prpl_pae(const uint8_t *const *ptrs, const size_t *lens, size_t cnt,
                         size_t *out_len) {
    size_t total = 8;
    for (size_t i = 0; i < cnt; i++) {
        total += 8 + lens[i];
    }
    uint8_t *out = (uint8_t *)malloc(total);
    if (!out) {
        return NULL;
    }
    prpl_le64_put(out, (uint64_t)cnt);
    size_t pos = 8;
    for (size_t i = 0; i < cnt; i++) {
        prpl_le64_put(out + pos, (uint64_t)lens[i]);
        pos += 8;
        if (lens[i] > 0) {
            memcpy(out + pos, ptrs[i], lens[i]);
            pos += lens[i];
        }
    }
    *out_len = total;
    return out;
}

static char *prpl_paseto_fmt(const char *hdr, const uint8_t *body, size_t blen, const uint8_t *ftr,
                             size_t flen) {
    char *bb = prpl_b64u_encode(body, blen);
    char *fb = flen > 0 ? prpl_b64u_encode(ftr, flen) : NULL;
    if (!bb || (flen > 0 && !fb)) {
        free(bb);
        free(fb);
        return NULL;
    }
    size_t cap = strlen(hdr) + strlen(bb) + (fb ? strlen(fb) + 1 : 0) + 1;
    char *tok = (char *)malloc(cap);
    if (tok) {
        if (fb) {
            snprintf(tok, cap, "%s%s.%s", hdr, bb, fb);
        } else {
            snprintf(tok, cap, "%s%s", hdr, bb);
        }
    }
    free(bb);
    free(fb);
    return tok;
}

static bool prpl_paseto_split(const char *tok, const char *hdr, uint8_t **body, size_t *blen,
                              uint8_t **ftr, size_t *flen) {
    size_t hlen = strlen(hdr);
    if (strncmp(tok, hdr, hlen) != 0) {
        return false;
    }
    const char *rest = tok + hlen, *dot = strchr(rest, '.');
    *body = prpl_b64u_decode(rest, dot ? (size_t)(dot - rest) : strlen(rest), blen);
    if (!*body) {
        return false;
    }
    if (dot) {
        *ftr = prpl_b64u_decode(dot + 1, strlen(dot + 1), flen);
        if (!*ftr) {
            free(*body);
            *body = NULL;
            return false;
        }
    } else {
        *ftr = NULL;
        *flen = 0;
    }
    return true;
}

static char *prpl_paseto_v4_public_sign(const uint8_t seed[32], const uint8_t *msg, size_t mlen,
                                        const uint8_t *ftr, size_t flen, const uint8_t *imp,
                                        size_t ilen) {
    const uint8_t *ps[4] = {(const uint8_t *)"v4.public.", msg, ftr, imp};
    size_t ls[4] = {10, mlen, flen, ilen}, m2len = 0;
    uint8_t *m2 = prpl_pae(ps, ls, 4, &m2len);
    if (!m2) {
        return NULL;
    }
    uint8_t *body = (uint8_t *)malloc(mlen + 64);
    if (!body) {
        free(m2);
        return NULL;
    }
    if (mlen > 0) {
        memcpy(body, msg, mlen);
    }
    prpl_ed25519_sign_raw(seed, m2, m2len, body + mlen);
    free(m2);
    char *tok = prpl_paseto_fmt("v4.public.", body, mlen + 64, ftr, flen);
    free(body);
    return tok;
}

static bool prpl_paseto_v4_public_verify(const uint8_t pk[32], const char *tok, const uint8_t *imp,
                                         size_t ilen, uint8_t **msg_out, size_t *mlen_out) {
    uint8_t *body = NULL, *ftr = NULL;
    size_t blen = 0, flen = 0, m2len = 0;
    if (!prpl_paseto_split(tok, "v4.public.", &body, &blen, &ftr, &flen) || blen < 64) {
        free(body);
        free(ftr);
        return false;
    }
    size_t mlen = blen - 64;
    const uint8_t *ps[4] = {(const uint8_t *)"v4.public.", body, ftr, imp};
    size_t ls[4] = {10, mlen, flen, ilen};
    uint8_t *m2 = prpl_pae(ps, ls, 4, &m2len);
    bool ok = m2 && prpl_ed25519_verify_raw(pk, m2, m2len, body + mlen);
    free(m2);
    free(ftr);
    if (!ok) {
        free(body);
        return false;
    }
    *msg_out = body;
    *mlen_out = mlen;
    return true;
}

static bool prpl_paseto_local_keys(const uint8_t key[32], const uint8_t nonce[32], uint8_t ek[32],
                                   uint8_t n2[24], uint8_t ak[32]) {
    uint8_t ei[21 + 32], ai[24 + 32], tmp[56];
    memcpy(ei, "paseto-encryption-key", 21);
    memcpy(ei + 21, nonce, 32);
    memcpy(ai, "paseto-auth-key-for-aead", 24);
    memcpy(ai + 24, nonce, 32);
    if (!prpl_blake2b_keyed(key, 32, ei, sizeof(ei), tmp, 56)) {
        return false;
    }
    if (!prpl_blake2b_keyed(key, 32, ai, sizeof(ai), ak, 32)) {
        return false;
    }
    memcpy(ek, tmp, 32);
    memcpy(n2, tmp + 32, 24);
    return true;
}

static char *prpl_paseto_v4_local_encrypt(const uint8_t key[32], const uint8_t nonce[32],
                                          const uint8_t *msg, size_t mlen, const uint8_t *ftr,
                                          size_t flen, const uint8_t *imp, size_t ilen) {
    uint8_t ek[32], n2[24], ak[32];
    if (!prpl_paseto_local_keys(key, nonce, ek, n2, ak)) {
        return NULL;
    }
    uint8_t *body = (uint8_t *)malloc(32 + mlen + 32);
    if (!body) {
        return NULL;
    }
    memcpy(body, nonce, 32);
    prpl_xchacha20_xor(ek, n2, msg, body + 32, mlen);
    const uint8_t *ps[5] = {(const uint8_t *)"v4.local.", nonce, body + 32, ftr, imp};
    size_t ls[5] = {9, 32, mlen, flen, ilen}, plen = 0;
    uint8_t *pre = prpl_pae(ps, ls, 5, &plen);
    bool ok = pre && prpl_blake2b_keyed(ak, 32, pre, plen, body + 32 + mlen, 32);
    free(pre);
    char *tok = ok ? prpl_paseto_fmt("v4.local.", body, 32 + mlen + 32, ftr, flen) : NULL;
    free(body);
    return tok;
}

static bool prpl_paseto_v4_local_decrypt(const uint8_t key[32], const char *tok, const uint8_t *imp,
                                         size_t ilen, uint8_t **msg_out, size_t *mlen_out) {
    uint8_t *body = NULL, *ftr = NULL;
    size_t blen = 0, flen = 0, plen = 0;
    if (!prpl_paseto_split(tok, "v4.local.", &body, &blen, &ftr, &flen) || blen < 64) {
        free(body);
        free(ftr);
        return false;
    }
    size_t clen = blen - 64;
    uint8_t ek[32], n2[24], ak[32], exp_tag[32];
    if (!prpl_paseto_local_keys(key, body, ek, n2, ak)) {
        free(body);
        free(ftr);
        return false;
    }
    const uint8_t *ps[5] = {(const uint8_t *)"v4.local.", body, body + 32, ftr, imp};
    size_t ls[5] = {9, 32, clen, flen, ilen};
    uint8_t *pre = prpl_pae(ps, ls, 5, &plen);
    bool ok = pre && prpl_blake2b_keyed(ak, 32, pre, plen, exp_tag, 32) &&
              prpl_jp_ct_eq(body + 32 + clen, exp_tag, 32);
    free(pre);
    free(ftr);
    if (!ok) {
        free(body);
        return false;
    }
    uint8_t *pt = (uint8_t *)malloc(clen + 1);
    if (!pt) {
        free(body);
        return false;
    }
    prpl_xchacha20_xor(ek, n2, body + 32, pt, clen);
    pt[clen] = 0;
    free(body);
    *msg_out = pt;
    *mlen_out = clen;
    return true;
}

#if !defined(PRPL_PQC_STANDALONE)
static prpl_val_t pv_jp_owned_text(char *s) {
    if (!s) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_val_t v = pv_text_copy_n((const uint8_t *)s, strlen(s));
    free(s);
    return v;
}

static prpl_val_t pv_jp_paseto_rec(const char *hdr, const char *tok, uint8_t *msg, size_t mlen) {
    uint8_t *body = NULL, *ftr = NULL;
    size_t blen = 0u, flen = 0u;
    (void)prpl_paseto_split(tok, hdr, &body, &blen, &ftr, &flen);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "message", pv_text_copy_n(msg, mlen));
    pv_rec_set_mut(rec.as.rec, "footer", pv_text_copy_n(ftr ? ftr : (const uint8_t *)"", flen));
    free(body);
    free(ftr);
    free(msg);
    return rec;
}

static prpl_val_t pv_jp_jwt_eddsa(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "jwt_eddsa_sign") == 0) {
        uint8_t seed[32];
        if (!pv_hex_exact(a1, seed, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_jp_owned_text(prpl_jwt_eddsa_sign(a0, seed));
    }
    if (strcmp(method, "jwt_eddsa_verify") == 0) {
        uint8_t pk[32];
        if (!pv_hex_exact(a1, pk, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        int64_t now = (argc > 2 && argv[2].tag == PV_INT && argv[2].as.i > 0) ? argv[2].as.i : 0;
        return pv_jp_owned_text(prpl_jwt_eddsa_verify(a0, pk, (uint64_t)now));
    }
    return pv_null();
}

static prpl_val_t pv_jp_jwks_call(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "jwks_export_ed25519") == 0) {
        uint8_t pk[32];
        if (!pv_hex_exact(a1, pk, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_jp_owned_text(prpl_jwks_export_ed25519(a0, pk));
    }
    if (strcmp(method, "jwks_verify_jwt") == 0) {
        const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
        int64_t now = (argc > 3 && argv[3].tag == PV_INT && argv[3].as.i > 0) ? argv[3].as.i : 0;
        uint8_t pk[32];
        if (!prpl_jwks_lookup_ed25519(a0, a1, pk)) {
            return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
        }
        return pv_jp_owned_text(prpl_jwt_eddsa_verify(a2, pk, (uint64_t)now));
    }
    return pv_null();
}

static prpl_val_t pv_jp_paseto_pub(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
    if (strcmp(method, "paseto_v4_public_sign") == 0) {
        const char *a3 = argc > 3 ? pv_to_str(argv[3]) : "";
        uint8_t seed[32];
        if (!pv_hex_exact(a0, seed, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_jp_owned_text(prpl_paseto_v4_public_sign(seed, (const uint8_t *)a1, strlen(a1),
                                                           (const uint8_t *)a2, strlen(a2),
                                                           (const uint8_t *)a3, strlen(a3)));
    }
    if (strcmp(method, "paseto_v4_public_verify") == 0) {
        uint8_t pk[32];
        uint8_t *msg = NULL;
        size_t mlen = 0u;
        if (!pv_hex_exact(a0, pk, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        if (!prpl_paseto_v4_public_verify(pk, a1, (const uint8_t *)a2, strlen(a2), &msg, &mlen)) {
            return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
        }
        return pv_jp_paseto_rec("v4.public.", a1, msg, mlen);
    }
    return pv_null();
}

static prpl_val_t pv_jp_paseto_loc(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
    if (strcmp(method, "paseto_v4_local_encrypt") == 0) {
        const char *a3 = argc > 3 ? pv_to_str(argv[3]) : "";
        const char *a4 = argc > 4 ? pv_to_str(argv[4]) : "";
        uint8_t key[32], nonce[32];
        if (!pv_hex_exact(a0, key, 32u) || !pv_hex_exact(a1, nonce, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_jp_owned_text(prpl_paseto_v4_local_encrypt(
            key, nonce, (const uint8_t *)a2, strlen(a2), (const uint8_t *)a3, strlen(a3),
            (const uint8_t *)a4, strlen(a4)));
    }
    if (strcmp(method, "paseto_v4_local_decrypt") == 0) {
        uint8_t key[32];
        uint8_t *msg = NULL;
        size_t mlen = 0u;
        if (!pv_hex_exact(a0, key, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        if (!prpl_paseto_v4_local_decrypt(key, a1, (const uint8_t *)a2, strlen(a2), &msg, &mlen)) {
            return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
        }
        return pv_jp_paseto_rec("v4.local.", a1, msg, mlen);
    }
    return pv_null();
}

static prpl_val_t pv_std_crypto_jwt_paseto(const char *method, int argc, const prpl_val_t *argv) {
    prpl_val_t r = pv_jp_jwt_eddsa(method, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_jp_jwks_call(method, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_jp_paseto_pub(method, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    return pv_jp_paseto_loc(method, argc, argv);
}
#endif
#endif
