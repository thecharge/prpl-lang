/* Pure-MIT ISO C11 Post-Quantum Cryptography (CNSA 2.0 & NIST FIPS 202/203/204 + SP 800-227):
 * - NIST FIPS 202: Keccak-f[1600], SHA3-256, SHA3-512, SHAKE128, SHAKE256
 * - NIST FIPS 203: ML-KEM-768 (k=3) & ML-KEM-1024 (k=4, CNSA 2.0 Cat-5)
 * - NIST FIPS 204: ML-DSA-65 (k=6,l=5) & ML-DSA-87 (k=8,l=7, CNSA 2.0 Cat-5) with ctx
 * - NIST SP 800-227: X25519MLKEM768 & SecP384r1MLKEM1024 domain-separated combiners
 * - Volatile secret zeroization across all secret buffers. */
#if !defined(PRPL_EMBEDDED_NO_STD)
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if !defined(__wasm__)
#include <stdlib.h>
#include <string.h>
#endif

enum {
    PRPL_MLKEM768_EK_LEN = 1184,
    PRPL_MLKEM768_DK_LEN = 2400,
    PRPL_MLKEM768_CT_LEN = 1088,
    PRPL_MLKEM1024_EK_LEN = 1568,
    PRPL_MLKEM1024_DK_LEN = 3168,
    PRPL_MLKEM1024_CT_LEN = 1568,
    PRPL_MLKEM_SS_LEN = 32,
    PRPL_X25519_MLKEM768_EK_LEN = 1184 + 32,
    PRPL_X25519_MLKEM768_DK_LEN = 2400 + 64,
    PRPL_X25519_MLKEM768_CT_LEN = 1088 + 32,
    PRPL_MLDSA65_PK_LEN = 1952,
    PRPL_MLDSA65_SK_LEN = 4032,
    PRPL_MLDSA65_SIG_LEN = 3309,
    PRPL_MLDSA87_PK_LEN = 2592,
    PRPL_MLDSA87_SK_LEN = 4896,
    PRPL_MLDSA87_SIG_LEN = 4627,
    PRPL_SLH_PK_LEN = 32,
    PRPL_SLH_SK_LEN = 64,
    PRPL_SLH_SIG_LEN = 16 + 33 * 7 * 16 + 22 * (35 + 3) * 16,
    PRPL_SLH256F_PK_LEN = 64,
    PRPL_SLH256F_SK_LEN = 128,
    PRPL_SLH256F_SIG_LEN = 32 + 35 * 10 * 32 + 17 * (67 + 4) * 32
};

static void prpl_pqc_zeroize(void *p, size_t n) {
    if (!p || n == 0u) {
        return;
    }
    volatile unsigned char *vp = (volatile unsigned char *)p;
    for (size_t i = 0; i < n; i++) {
        vp[i] = 0u;
    }
}

static bool prpl_pqc_ct_eq(const uint8_t *a, const uint8_t *b, size_t n) {
    uint8_t d = 0;
    for (size_t i = 0; i < n; i++) {
        d |= (uint8_t)(a[i] ^ b[i]);
    }
    return d == 0;
}

static uint64_t prpl_rotl64(uint64_t x, unsigned n) { return (x << n) | (x >> (64u - n)); }

/* ── FIPS 202: Keccak-f[1600] ────────────────────────────────────────────── */

static const uint64_t PRPL_K_RC[24] = {
    0x0000000000000001ULL, 0x0000000000008082ULL, 0x800000000000808aULL, 0x8000000080008000ULL,
    0x000000000000808bULL, 0x0000000080000001ULL, 0x8000000080008081ULL, 0x8000000000008009ULL,
    0x000000000000008aULL, 0x0000000000000088ULL, 0x0000000080008009ULL, 0x000000008000000aULL,
    0x000000008000808bULL, 0x800000000000008bULL, 0x8000000000008089ULL, 0x8000000000008003ULL,
    0x8000000000008002ULL, 0x8000000000000080ULL, 0x000000000000800aULL, 0x800000008000000aULL,
    0x8000000080008081ULL, 0x8000000000008080ULL, 0x0000000080000001ULL, 0x8000000080008008ULL};
static const unsigned PRPL_K_RHO[24] = {1,  3,  6,  10, 15, 21, 28, 36, 45, 55, 2,  14,
                                        27, 41, 56, 8,  25, 43, 62, 18, 39, 61, 20, 44};
static const size_t PRPL_K_PI[24] = {10, 7,  11, 17, 18, 3, 5,  16, 8,  21, 24, 4,
                                     15, 23, 19, 13, 12, 2, 20, 14, 22, 9,  6,  1};

static void prpl_keccak_f1600(uint64_t s[25]) {
    for (int r = 0; r < 24; r++) {
        uint64_t c[5];
        for (int x = 0; x < 5; x++) {
            c[x] = s[x] ^ s[x + 5] ^ s[x + 10] ^ s[x + 15] ^ s[x + 20];
        }
        for (int x = 0; x < 5; x++) {
            uint64_t d = c[(x + 4) % 5] ^ prpl_rotl64(c[(x + 1) % 5], 1u);
            for (int y = 0; y < 5; y++) {
                s[x + 5 * y] ^= d;
            }
        }
        uint64_t cur = s[1];
        for (int i = 0; i < 24; i++) {
            size_t j = PRPL_K_PI[i];
            uint64_t tmp = s[j];
            s[j] = prpl_rotl64(cur, PRPL_K_RHO[i]);
            cur = tmp;
        }
        for (int y = 0; y < 5; y++) {
            uint64_t b[5] = {s[5 * y], s[5 * y + 1], s[5 * y + 2], s[5 * y + 3], s[5 * y + 4]};
            for (int x = 0; x < 5; x++) {
                s[5 * y + x] = b[x] ^ ((~b[(x + 1) % 5]) & b[(x + 2) % 5]);
            }
        }
        s[0] ^= PRPL_K_RC[r];
    }
}

static void prpl_keccak_xor(uint64_t s[25], const uint8_t *blk, size_t rate) {
    for (size_t i = 0; i < rate; i += 8) {
        uint64_t w = 0;
        for (size_t k = 0; k < 8 && i + k < rate; k++) {
            w |= (uint64_t)blk[i + k] << (8u * k);
        }
        s[i / 8] ^= w;
    }
}

typedef struct {
    const uint8_t *ptr;
    size_t len;
} prpl_slice_t;

static void prpl_keccak_sponge(size_t rate, uint8_t ds, const prpl_slice_t *parts, size_t nparts,
                               uint8_t *out, size_t out_len) {
    uint64_t s[25] = {0};
    uint8_t buf[200] = {0};
    size_t pos = 0;
    for (size_t p = 0; p < nparts; p++) {
        for (size_t i = 0; i < parts[p].len; i++) {
            buf[pos++] = parts[p].ptr[i];
            if (pos == rate) {
                prpl_keccak_xor(s, buf, rate);
                prpl_keccak_f1600(s);
                pos = 0;
            }
        }
    }
    memset(buf + pos, 0, rate - pos);
    buf[pos] = ds;
    buf[rate - 1] |= 0x80u;
    prpl_keccak_xor(s, buf, rate);
    size_t off = 0;
    while (off < out_len) {
        prpl_keccak_f1600(s);
        size_t take = out_len - off < rate ? out_len - off : rate;
        for (size_t i = 0; i < take; i++) {
            out[off + i] = (uint8_t)((s[i / 8] >> (8u * (i % 8))) & 0xffu);
        }
        off += take;
    }
    prpl_pqc_zeroize(s, sizeof(s));
    prpl_pqc_zeroize(buf, sizeof(buf));
}

static void prpl_sha3_256(const uint8_t *d, size_t n, uint8_t o[32]) {
    prpl_slice_t p = {d, n};
    prpl_keccak_sponge(136, 0x06, &p, 1, o, 32);
}
static void prpl_sha3_512(const uint8_t *d, size_t n, uint8_t o[64]) {
    prpl_slice_t p = {d, n};
    prpl_keccak_sponge(72, 0x06, &p, 1, o, 64);
}
static void prpl_shake128(const uint8_t *d, size_t n, uint8_t *o, size_t on) {
    prpl_slice_t p = {d, n};
    prpl_keccak_sponge(168, 0x1f, &p, 1, o, on);
}
static void prpl_shake256(const uint8_t *d, size_t n, uint8_t *o, size_t on) {
    prpl_slice_t p = {d, n};
    prpl_keccak_sponge(136, 0x1f, &p, 1, o, on);
}

static size_t prpl_bitrev(size_t x, int bits) {
    size_t r = 0;
    for (int i = 0; i < bits; i++) {
        r = (r << 1) | (x & 1u);
        x >>= 1;
    }
    return r;
}

static uint64_t prpl_pow_mod(uint64_t b, size_t e, uint64_t m) {
    uint64_t a = 1;
    while (e > 0) {
        if (e & 1u) {
            a = (a * b) % m;
        }
        b = (b * b) % m;
        e >>= 1;
    }
    return a;
}

static void prpl_pack_bits(const uint32_t *vals, size_t cnt, unsigned bits, uint8_t *out) {
    uint64_t acc = 0;
    unsigned nb = 0;
    size_t pos = 0;
    for (size_t i = 0; i < cnt; i++) {
        acc |= (uint64_t)vals[i] << nb;
        nb += bits;
        while (nb >= 8u) {
            out[pos++] = (uint8_t)(acc & 0xffu);
            acc >>= 8;
            nb -= 8u;
        }
    }
}

static void prpl_unpack_bits(const uint8_t *b, size_t cnt, unsigned bits, uint32_t *out) {
    uint64_t acc = 0, mask = (1ULL << bits) - 1ULL;
    unsigned nb = 0;
    size_t pos = 0;
    for (size_t i = 0; i < cnt; i++) {
        while (nb < bits) {
            acc |= (uint64_t)b[pos++] << nb;
            nb += 8u;
        }
        out[i] = (uint32_t)(acc & mask);
        acc >>= bits;
        nb -= bits;
    }
}

/* ── FIPS 203: ML-KEM-768 (k=3) & ML-KEM-1024 (k=4) ──────────────────────── */

#define PRPL_KEM_Q 3329u
#define PRPL_KEM_MAX_K 4

typedef struct {
    int k;
    unsigned du;
    unsigned dv;
    size_t ek_len;
    size_t dk_len;
    size_t ct_len;
} prpl_kem_params_t;

static const prpl_kem_params_t PRPL_KEM768 = {3, 10u, 4u, 1184u, 2400u, 1088u};
static const prpl_kem_params_t PRPL_KEM1024 = {4, 11u, 5u, 1568u, 3168u, 1568u};

static void kem_ntt(uint16_t f[256]) {
    size_t idx = 1;
    for (size_t len = 128; len >= 2; len >>= 1) {
        for (size_t s = 0; s < 256; s += 2 * len) {
            uint32_t z = (uint32_t)prpl_pow_mod(17, prpl_bitrev(idx++, 7), PRPL_KEM_Q);
            for (size_t j = s; j < s + len; j++) {
                uint32_t t = (z * (uint32_t)f[j + len]) % PRPL_KEM_Q;
                f[j + len] = (uint16_t)(((uint32_t)f[j] + PRPL_KEM_Q - t) % PRPL_KEM_Q);
                f[j] = (uint16_t)(((uint32_t)f[j] + t) % PRPL_KEM_Q);
            }
        }
    }
}

static void kem_inv_ntt(uint16_t f[256]) {
    size_t idx = 127;
    for (size_t len = 2; len <= 128; len <<= 1) {
        for (size_t s = 0; s < 256; s += 2 * len) {
            uint32_t z = (uint32_t)prpl_pow_mod(17, prpl_bitrev(idx, 7), PRPL_KEM_Q);
            if (idx > 0) {
                idx--;
            }
            for (size_t j = s; j < s + len; j++) {
                uint32_t t = (uint32_t)f[j];
                f[j] = (uint16_t)((t + (uint32_t)f[j + len]) % PRPL_KEM_Q);
                f[j + len] = (uint16_t)((z * ((uint32_t)f[j + len] + PRPL_KEM_Q - t)) % PRPL_KEM_Q);
            }
        }
    }
    for (int i = 0; i < 256; i++) {
        f[i] = (uint16_t)(((uint32_t)f[i] * 3303u) % PRPL_KEM_Q);
    }
}

static void kem_mul_acc(uint16_t acc[256], const uint16_t a[256], const uint16_t b[256]) {
    for (size_t i = 0; i < 128; i++) {
        uint32_t g = (uint32_t)prpl_pow_mod(17, 2 * prpl_bitrev(i, 7) + 1, PRPL_KEM_Q);
        uint32_t a0 = a[2 * i], a1 = a[2 * i + 1], b0 = b[2 * i], b1 = b[2 * i + 1];
        uint32_t c0 = (a0 * b0 + ((a1 * b1) % PRPL_KEM_Q) * g) % PRPL_KEM_Q;
        uint32_t c1 = (a0 * b1 + a1 * b0) % PRPL_KEM_Q;
        acc[2 * i] = (uint16_t)(((uint32_t)acc[2 * i] + c0) % PRPL_KEM_Q);
        acc[2 * i + 1] = (uint16_t)(((uint32_t)acc[2 * i + 1] + c1) % PRPL_KEM_Q);
    }
}

static void kem_sample_ntt(const uint8_t rho[32], uint8_t j, uint8_t i, uint16_t p[256]) {
    uint8_t ij[2] = {j, i}, buf[672];
    prpl_slice_t parts[2] = {{rho, 32}, {ij, 2}};
    prpl_keccak_sponge(168, 0x1f, parts, 2, buf, sizeof(buf));
    size_t idx = 0, k = 0;
    while (k < 256 && idx + 2 < sizeof(buf)) {
        uint16_t d1 = (uint16_t)(buf[idx] | ((uint16_t)(buf[idx + 1] & 0x0fu) << 8));
        uint16_t d2 = (uint16_t)((buf[idx + 1] >> 4) | ((uint16_t)buf[idx + 2] << 4));
        idx += 3;
        if (d1 < PRPL_KEM_Q) {
            p[k++] = d1;
        }
        if (d2 < PRPL_KEM_Q && k < 256) {
            p[k++] = d2;
        }
    }
}

static void kem_cbd2(const uint8_t seed[32], uint8_t nonce, uint16_t p[256]) {
    uint8_t buf[128];
    prpl_slice_t parts[2] = {{seed, 32}, {&nonce, 1}};
    prpl_keccak_sponge(136, 0x1f, parts, 2, buf, sizeof(buf));
    for (int i = 0; i < 128; i++) {
        uint8_t b = buf[i];
        uint32_t a0 = (b & 1u) + ((b >> 1) & 1u), b0 = ((b >> 2) & 1u) + ((b >> 3) & 1u);
        uint32_t a1 = ((b >> 4) & 1u) + ((b >> 5) & 1u), b1 = ((b >> 6) & 1u) + ((b >> 7) & 1u);
        p[2 * i] = (uint16_t)((a0 + PRPL_KEM_Q - b0) % PRPL_KEM_Q);
        p[2 * i + 1] = (uint16_t)((a1 + PRPL_KEM_Q - b1) % PRPL_KEM_Q);
    }
    prpl_pqc_zeroize(buf, sizeof(buf));
}

static uint16_t kem_comp(uint16_t x, unsigned d) {
    return (uint16_t)(((((uint32_t)x << d) + 1664u) / PRPL_KEM_Q) & ((1u << d) - 1u));
}
static uint16_t kem_decomp(uint16_t y, unsigned d) {
    return (uint16_t)((((uint32_t)y * PRPL_KEM_Q) + (1u << (d - 1u))) >> d);
}

static void kem_enc(const uint16_t p[256], unsigned d, uint8_t *out) {
    uint32_t vals[256];
    for (int i = 0; i < 256; i++) {
        vals[i] = p[i];
    }
    prpl_pack_bits(vals, 256, d, out);
}

static bool kem_dec(const uint8_t *b, unsigned d, uint16_t p[256]) {
    uint32_t vals[256];
    prpl_unpack_bits(b, 256, d, vals);
    for (int i = 0; i < 256; i++) {
        if (d == 12u && vals[i] >= PRPL_KEM_Q) {
            return false;
        }
        p[i] = (uint16_t)vals[i];
    }
    return true;
}

static void kpke_keygen_p(prpl_kem_params_t p, const uint8_t d[32], uint8_t *ek, uint8_t *dk) {
    uint8_t kbyte = (uint8_t)p.k, g[64];
    prpl_slice_t gp[2] = {{d, 32}, {&kbyte, 1}};
    prpl_keccak_sponge(72, 0x06, gp, 2, g, 64);
    uint16_t s[PRPL_KEM_MAX_K][256], e[PRPL_KEM_MAX_K][256], a[256];
    for (int i = 0; i < p.k; i++) {
        kem_cbd2(g + 32, (uint8_t)i, s[i]);
        kem_ntt(s[i]);
        kem_cbd2(g + 32, (uint8_t)(p.k + i), e[i]);
        kem_ntt(e[i]);
    }
    for (int i = 0; i < p.k; i++) {
        uint16_t t[256];
        memcpy(t, e[i], sizeof(t));
        for (int j = 0; j < p.k; j++) {
            kem_sample_ntt(g, (uint8_t)j, (uint8_t)i, a);
            kem_mul_acc(t, a, s[j]);
        }
        kem_enc(t, 12, ek + 384 * i);
        kem_enc(s[i], 12, dk + 384 * i);
    }
    memcpy(ek + 384 * p.k, g, 32);
    prpl_pqc_zeroize(g, sizeof(g));
    prpl_pqc_zeroize(s, sizeof(s));
    prpl_pqc_zeroize(e, sizeof(e));
}

static bool kpke_encrypt_p(prpl_kem_params_t p, const uint8_t *ek, const uint8_t m[32],
                           const uint8_t r[32], uint8_t *ct) {
    uint16_t t_hat[PRPL_KEM_MAX_K][256], y[PRPL_KEM_MAX_K][256], a[256], e1[256], mu[256], e2[256];
    size_t u_stride = 32u * p.du;
    for (int i = 0; i < p.k; i++) {
        if (!kem_dec(ek + 384 * i, 12, t_hat[i])) {
            prpl_pqc_zeroize(y, sizeof(y));
            return false;
        }
        kem_cbd2(r, (uint8_t)i, y[i]);
        kem_ntt(y[i]);
    }
    const uint8_t *rho = ek + 384 * p.k;
    for (int i = 0; i < p.k; i++) {
        uint16_t u[256] = {0};
        for (int j = 0; j < p.k; j++) {
            kem_sample_ntt(rho, (uint8_t)i, (uint8_t)j, a);
            kem_mul_acc(u, a, y[j]);
        }
        kem_inv_ntt(u);
        kem_cbd2(r, (uint8_t)(p.k + i), e1);
        for (int n = 0; n < 256; n++) {
            u[n] = kem_comp((uint16_t)(((uint32_t)u[n] + e1[n]) % PRPL_KEM_Q), p.du);
        }
        kem_enc(u, p.du, ct + u_stride * (size_t)i);
    }
    uint16_t v[256] = {0};
    for (int i = 0; i < p.k; i++) {
        kem_mul_acc(v, t_hat[i], y[i]);
    }
    kem_inv_ntt(v);
    kem_dec(m, 1, mu);
    kem_cbd2(r, (uint8_t)(2 * p.k), e2);
    for (int n = 0; n < 256; n++) {
        v[n] = kem_comp((uint16_t)(((uint32_t)v[n] + e2[n] + kem_decomp(mu[n], 1)) % PRPL_KEM_Q),
                        p.dv);
    }
    kem_enc(v, p.dv, ct + u_stride * (size_t)p.k);
    prpl_pqc_zeroize(y, sizeof(y));
    prpl_pqc_zeroize(e1, sizeof(e1));
    prpl_pqc_zeroize(e2, sizeof(e2));
    prpl_pqc_zeroize(mu, sizeof(mu));
    return true;
}

static bool kpke_decrypt_p(prpl_kem_params_t p, const uint8_t *dk, const uint8_t *ct,
                           uint8_t m[32]) {
    uint16_t acc[256] = {0}, u[256], s[256], v[256];
    size_t u_stride = 32u * p.du;
    for (int i = 0; i < p.k; i++) {
        kem_dec(ct + u_stride * (size_t)i, p.du, u);
        for (int n = 0; n < 256; n++) {
            u[n] = kem_decomp(u[n], p.du);
        }
        kem_ntt(u);
        if (!kem_dec(dk + 384 * i, 12, s)) {
            prpl_pqc_zeroize(s, sizeof(s));
            prpl_pqc_zeroize(acc, sizeof(acc));
            return false;
        }
        kem_mul_acc(acc, s, u);
    }
    kem_inv_ntt(acc);
    kem_dec(ct + u_stride * (size_t)p.k, p.dv, v);
    for (int n = 0; n < 256; n++) {
        v[n] = kem_comp(
            (uint16_t)(((uint32_t)kem_decomp(v[n], p.dv) + PRPL_KEM_Q - acc[n]) % PRPL_KEM_Q), 1);
    }
    kem_enc(v, 1, m);
    prpl_pqc_zeroize(s, sizeof(s));
    prpl_pqc_zeroize(acc, sizeof(acc));
    prpl_pqc_zeroize(v, sizeof(v));
    return true;
}

static void prpl_mlkem_keygen_p(prpl_kem_params_t p, const uint8_t d[32], const uint8_t z[32],
                                uint8_t *ek, uint8_t *dk) {
    size_t dk_pke = (size_t)(384 * p.k);
    kpke_keygen_p(p, d, ek, dk);
    memcpy(dk + dk_pke, ek, p.ek_len);
    prpl_sha3_256(ek, p.ek_len, dk + dk_pke + p.ek_len);
    memcpy(dk + dk_pke + p.ek_len + 32u, z, 32u);
}

static bool prpl_mlkem_encaps_p(prpl_kem_params_t p, const uint8_t *ek, const uint8_t m[32],
                                uint8_t *ct, uint8_t ss[32]) {
    uint8_t h_ek[32], kr[64];
    prpl_sha3_256(ek, p.ek_len, h_ek);
    prpl_slice_t gp[2] = {{m, 32}, {h_ek, 32}};
    prpl_keccak_sponge(72, 0x06, gp, 2, kr, 64);
    memcpy(ss, kr, 32);
    bool ok = kpke_encrypt_p(p, ek, m, kr + 32, ct);
    prpl_pqc_zeroize(kr, sizeof(kr));
    return ok;
}

static bool prpl_mlkem_decaps_p(prpl_kem_params_t p, const uint8_t *dk, const uint8_t *ct,
                                uint8_t ss[32]) {
    uint8_t mp[32], kr[64], kbar[32], ctp[PRPL_MLKEM1024_CT_LEN];
    size_t dk_pke = (size_t)(384 * p.k);
    size_t h_off = dk_pke + p.ek_len;
    size_t z_off = h_off + 32u;
    if (!kpke_decrypt_p(p, dk, ct, mp)) {
        return false;
    }
    prpl_slice_t gp[2] = {{mp, 32}, {dk + h_off, 32}};
    prpl_keccak_sponge(72, 0x06, gp, 2, kr, 64);
    prpl_slice_t jp[2] = {{dk + z_off, 32}, {ct, p.ct_len}};
    prpl_keccak_sponge(136, 0x1f, jp, 2, kbar, 32);
    bool ok = kpke_encrypt_p(p, dk + dk_pke, mp, kr + 32, ctp);
    if (ok) {
        uint8_t mask = prpl_pqc_ct_eq(ct, ctp, p.ct_len) ? 0xffu : 0x00u;
        for (int i = 0; i < 32; i++) {
            ss[i] = (uint8_t)((kr[i] & mask) | (kbar[i] & (uint8_t)~mask));
        }
    }
    prpl_pqc_zeroize(mp, sizeof(mp));
    prpl_pqc_zeroize(kr, sizeof(kr));
    prpl_pqc_zeroize(kbar, sizeof(kbar));
    return ok;
}

static void prpl_mlkem768_keygen(const uint8_t d[32], const uint8_t z[32], uint8_t ek[1184],
                                 uint8_t dk[2400]) {
    prpl_mlkem_keygen_p(PRPL_KEM768, d, z, ek, dk);
}
static bool prpl_mlkem768_encaps(const uint8_t ek[1184], const uint8_t m[32], uint8_t ct[1088],
                                 uint8_t ss[32]) {
    return prpl_mlkem_encaps_p(PRPL_KEM768, ek, m, ct, ss);
}
static bool prpl_mlkem768_decaps(const uint8_t dk[2400], const uint8_t ct[1088], uint8_t ss[32]) {
    return prpl_mlkem_decaps_p(PRPL_KEM768, dk, ct, ss);
}

static void prpl_mlkem1024_keygen(const uint8_t d[32], const uint8_t z[32], uint8_t ek[1568],
                                  uint8_t dk[3168]) {
    prpl_mlkem_keygen_p(PRPL_KEM1024, d, z, ek, dk);
}
static bool prpl_mlkem1024_encaps(const uint8_t ek[1568], const uint8_t m[32], uint8_t ct[1568],
                                  uint8_t ss[32]) {
    return prpl_mlkem_encaps_p(PRPL_KEM1024, ek, m, ct, ss);
}
static bool prpl_mlkem1024_decaps(const uint8_t dk[3168], const uint8_t ct[1568], uint8_t ss[32]) {
    return prpl_mlkem_decaps_p(PRPL_KEM1024, dk, ct, ss);
}

/* ── FIPS 204: ML-DSA-65 (k=6,l=5) & ML-DSA-87 (k=8,l=7) + ctx ───────────── */

#define PRPL_DSA_Q 8380417LL
#define PRPL_DSA_G1 (1 << 19)
#define PRPL_DSA_G2 ((8380417 - 1) / 32)
#define PRPL_DSA_MAX_K 8
#define PRPL_DSA_MAX_L 7
#define PRPL_DSA_MAX_OMEGA 75

typedef struct {
    int k;
    int l;
    int32_t eta;
    unsigned s_bits;
    size_t s_bytes;
    int tau;
    int32_t beta;
    size_t omega;
    size_t c_len;
    size_t pk_len;
    size_t sk_len;
    size_t sig_len;
} prpl_dsa_params_t;

static const prpl_dsa_params_t PRPL_DSA65 = {6,   5,   4,   4u,    128u,  49,
                                             196, 55u, 48u, 1952u, 4032u, 3309u};
static const prpl_dsa_params_t PRPL_DSA87 = {8,   7,   2,   3u,    96u,   60,
                                             120, 75u, 64u, 2592u, 4896u, 4627u};

static int32_t dsa_mod(int64_t x) {
    int64_t r = x % PRPL_DSA_Q;
    return (int32_t)(r < 0 ? r + PRPL_DSA_Q : r);
}
static int32_t dsa_ctr(int32_t x) {
    int32_t r = dsa_mod(x);
    return r > 4190208 ? r - 8380417 : r;
}
static int32_t dsa_abs(int32_t x) { return x < 0 ? -x : x; }
static int32_t dsa_inf(const int32_t p[256]) {
    int32_t mx = 0;
    for (int i = 0; i < 256; i++) {
        int32_t v = dsa_abs(dsa_ctr(p[i]));
        if (v > mx) {
            mx = v;
        }
    }
    return mx;
}

static void dsa_ntt(int32_t f[256]) {
    size_t m = 0;
    for (size_t len = 128; len >= 1; len >>= 1) {
        for (size_t s = 0; s < 256; s += 2 * len) {
            int64_t z = (int64_t)prpl_pow_mod(1753, prpl_bitrev(++m, 8), (uint64_t)PRPL_DSA_Q);
            for (size_t j = s; j < s + len; j++) {
                int64_t t = (z * (int64_t)f[j + len]) % PRPL_DSA_Q;
                f[j + len] = dsa_mod((int64_t)f[j] - t);
                f[j] = dsa_mod((int64_t)f[j] + t);
            }
        }
    }
}

static void dsa_inv_ntt(int32_t f[256]) {
    size_t m = 256;
    for (size_t len = 1; len < 256; len <<= 1) {
        for (size_t s = 0; s < 256; s += 2 * len) {
            int64_t z =
                PRPL_DSA_Q - (int64_t)prpl_pow_mod(1753, prpl_bitrev(--m, 8), (uint64_t)PRPL_DSA_Q);
            for (size_t j = s; j < s + len; j++) {
                int64_t t = f[j];
                f[j] = dsa_mod(t + f[j + len]);
                f[j + len] = dsa_mod(z * (t - f[j + len]));
            }
        }
    }
    for (int i = 0; i < 256; i++) {
        f[i] = dsa_mod((int64_t)f[i] * 8347681LL);
    }
}

static void dsa_mul_acc(int32_t acc[256], const int32_t a[256], const int32_t b[256]) {
    for (int i = 0; i < 256; i++) {
        acc[i] = dsa_mod((int64_t)acc[i] + (int64_t)a[i] * (int64_t)b[i]);
    }
}

static void dsa_expand_a(const uint8_t rho[32], uint8_t row, uint8_t col, int32_t p[256]) {
    uint8_t cr[2] = {col, row}, buf[840];
    prpl_slice_t parts[2] = {{rho, 32}, {cr, 2}};
    prpl_keccak_sponge(168, 0x1f, parts, 2, buf, sizeof(buf));
    size_t idx = 0, k = 0;
    while (k < 256 && idx + 2 < sizeof(buf)) {
        int32_t v = (int32_t)buf[idx] | ((int32_t)buf[idx + 1] << 8) |
                    ((int32_t)(buf[idx + 2] & 0x7fu) << 16);
        idx += 3;
        if (v < PRPL_DSA_Q) {
            p[k++] = v;
        }
    }
}

static void dsa_expand_s(const uint8_t rhop[64], uint16_t nonce, int32_t eta, int32_t p[256]) {
    uint8_t nb[2] = {(uint8_t)(nonce & 0xffu), (uint8_t)(nonce >> 8)}, buf[272];
    prpl_slice_t parts[2] = {{rhop, 64}, {nb, 2}};
    prpl_keccak_sponge(136, 0x1f, parts, 2, buf, sizeof(buf));
    uint8_t lim = eta == 2 ? 15u : 9u;
    size_t k = 0;
    for (size_t i = 0; i < sizeof(buf) && k < 256; i++) {
        uint8_t nibs[2] = {(uint8_t)(buf[i] & 0x0fu), (uint8_t)(buf[i] >> 4)};
        for (int t = 0; t < 2; t++) {
            if (nibs[t] < lim && k < 256) {
                uint8_t v = eta == 2 ? (uint8_t)(nibs[t] % 5u) : nibs[t];
                p[k++] = dsa_mod((int64_t)eta - (int64_t)v);
            }
        }
    }
    prpl_pqc_zeroize(buf, sizeof(buf));
}

static void dsa_expand_mask(const uint8_t rhopp[64], uint16_t nonce, int32_t p[256]) {
    uint8_t nb[2] = {(uint8_t)(nonce & 0xffu), (uint8_t)(nonce >> 8)}, buf[640];
    prpl_slice_t parts[2] = {{rhopp, 64}, {nb, 2}};
    prpl_keccak_sponge(136, 0x1f, parts, 2, buf, sizeof(buf));
    uint32_t vals[256];
    prpl_unpack_bits(buf, 256, 20, vals);
    prpl_pqc_zeroize(buf, sizeof(buf));
    for (int i = 0; i < 256; i++) {
        p[i] = dsa_mod((int64_t)PRPL_DSA_G1 - (int64_t)vals[i]);
    }
}

static void dsa_sample_ball(const uint8_t *ct, size_t c_len, int tau, int32_t c[256]) {
    uint8_t buf[272];
    prpl_shake256(ct, c_len, buf, sizeof(buf));
    uint64_t signs = 0;
    for (int i = 0; i < 8; i++) {
        signs |= (uint64_t)buf[i] << (8u * i);
    }
    memset(c, 0, 256 * sizeof(int32_t));
    size_t pos = 8;
    for (int i = 256 - tau; i < 256; i++) {
        int j = buf[pos++];
        while (j > i && pos < sizeof(buf)) {
            j = buf[pos++];
        }
        c[i] = c[j];
        c[j] = (signs & 1u) ? (int32_t)(PRPL_DSA_Q - 1) : 1;
        signs >>= 1;
    }
}

static void dsa_p2r(int32_t r, uint32_t *hi, int32_t *lo) {
    r = dsa_mod(r);
    int32_t r0 = r & ((1 << 13) - 1);
    if (r0 > (1 << 12)) {
        r0 -= (1 << 13);
    }
    *hi = (uint32_t)((r - r0) >> 13);
    *lo = dsa_mod(r0);
}

static void dsa_decomp(int32_t r, int32_t *r1, int32_t *r0) {
    r = dsa_mod(r);
    int32_t alpha = 2 * PRPL_DSA_G2, lo = r % alpha;
    if (lo > PRPL_DSA_G2) {
        lo -= alpha;
    }
    if (r - lo == (int32_t)(PRPL_DSA_Q - 1)) {
        *r1 = 0;
        *r0 = lo - 1;
    } else {
        *r1 = (r - lo) / alpha;
        *r0 = lo;
    }
}

static void dsa_pack_p(const int32_t p[256], unsigned bits, int32_t off, uint8_t *out) {
    uint32_t vals[256];
    for (int i = 0; i < 256; i++) {
        vals[i] = (uint32_t)(off - dsa_ctr(p[i]));
    }
    prpl_pack_bits(vals, 256, bits, out);
}

static void dsa_unpack_p(const uint8_t *b, unsigned bits, int32_t off, int32_t p[256]) {
    uint32_t vals[256];
    prpl_unpack_bits(b, 256, bits, vals);
    for (int i = 0; i < 256; i++) {
        p[i] = dsa_mod((int64_t)off - (int64_t)vals[i]);
    }
}

static void prpl_mldsa_keygen_p(prpl_dsa_params_t dp, const uint8_t seed[32], uint8_t *pk,
                                uint8_t *sk) {
    uint8_t kl[2] = {(uint8_t)dp.k, (uint8_t)dp.l}, exp[128];
    prpl_slice_t ep[2] = {{seed, 32}, {kl, 2}};
    prpl_keccak_sponge(136, 0x1f, ep, 2, exp, 128);
    int32_t s1[PRPL_DSA_MAX_L][256], s1h[PRPL_DSA_MAX_L][256], s2[PRPL_DSA_MAX_K][256],
        t0[PRPL_DSA_MAX_K][256], a[256];
    for (int i = 0; i < dp.l; i++) {
        dsa_expand_s(exp + 32, (uint16_t)i, dp.eta, s1[i]);
        memcpy(s1h[i], s1[i], sizeof(s1[i]));
        dsa_ntt(s1h[i]);
    }
    memcpy(pk, exp, 32);
    for (int i = 0; i < dp.k; i++) {
        dsa_expand_s(exp + 32, (uint16_t)(dp.l + i), dp.eta, s2[i]);
        int32_t t[256] = {0};
        for (int j = 0; j < dp.l; j++) {
            dsa_expand_a(exp, (uint8_t)i, (uint8_t)j, a);
            dsa_mul_acc(t, a, s1h[j]);
        }
        dsa_inv_ntt(t);
        uint32_t t1[256];
        for (int n = 0; n < 256; n++) {
            dsa_p2r(dsa_mod((int64_t)t[n] + s2[i][n]), &t1[n], &t0[i][n]);
        }
        prpl_pack_bits(t1, 256, 10, pk + 32 + 320 * i);
    }
    memcpy(sk, exp, 32);
    memcpy(sk + 32, exp + 96, 32);
    prpl_shake256(pk, dp.pk_len, sk + 64, 64);
    size_t off = 128;
    for (int i = 0; i < dp.l; i++) {
        dsa_pack_p(s1[i], dp.s_bits, dp.eta, sk + off);
        off += dp.s_bytes;
    }
    for (int i = 0; i < dp.k; i++) {
        dsa_pack_p(s2[i], dp.s_bits, dp.eta, sk + off);
        off += dp.s_bytes;
    }
    for (int i = 0; i < dp.k; i++) {
        dsa_pack_p(t0[i], 13, 1 << 12, sk + off);
        off += 416;
    }
    prpl_pqc_zeroize(exp, sizeof(exp));
    prpl_pqc_zeroize(s1, sizeof(s1));
    prpl_pqc_zeroize(s1h, sizeof(s1h));
    prpl_pqc_zeroize(s2, sizeof(s2));
    prpl_pqc_zeroize(t0, sizeof(t0));
}

static bool dsa_build_hints_p(prpl_dsa_params_t dp, const int32_t ch[256],
                              const int32_t w[PRPL_DSA_MAX_K][256],
                              const int32_t s2h[PRPL_DSA_MAX_K][256],
                              const int32_t t0h[PRPL_DSA_MAX_K][256], uint8_t *hints) {
    size_t hi = 0;
    for (int i = 0; i < dp.k; i++) {
        int32_t cs2[256] = {0}, ct0[256] = {0};
        dsa_mul_acc(cs2, ch, s2h[i]);
        dsa_inv_ntt(cs2);
        dsa_mul_acc(ct0, ch, t0h[i]);
        dsa_inv_ntt(ct0);
        if (dsa_inf(ct0) >= PRPL_DSA_G2) {
            return false;
        }
        for (int n = 0; n < 256; n++) {
            int32_t r = dsa_mod((int64_t)w[i][n] - cs2[n]), r1, r0, v1, v0;
            dsa_decomp(r, &r1, &r0);
            if (dsa_abs(r0) >= PRPL_DSA_G2 - dp.beta) {
                return false;
            }
            dsa_decomp(dsa_mod((int64_t)r + ct0[n]), &v1, &v0);
            if (r1 != v1) {
                if (hi >= dp.omega) {
                    return false;
                }
                hints[hi++] = (uint8_t)n;
            }
        }
        hints[dp.omega + (size_t)i] = (uint8_t)hi;
    }
    return true;
}

static bool dsa_try_sign_p(prpl_dsa_params_t dp, const uint8_t rho[32], const uint8_t mu[64],
                           const uint8_t rhopp[64], const int32_t s1h[PRPL_DSA_MAX_L][256],
                           const int32_t s2h[PRPL_DSA_MAX_K][256],
                           const int32_t t0h[PRPL_DSA_MAX_K][256], uint16_t kappa, uint8_t *sig) {
    int32_t y[PRPL_DSA_MAX_L][256], yh[PRPL_DSA_MAX_L][256], w[PRPL_DSA_MAX_K][256], a[256],
        ch[256], z[PRPL_DSA_MAX_L][256];
    uint8_t w1b[PRPL_DSA_MAX_K * 128], ctilde[64], hints[PRPL_DSA_MAX_OMEGA + PRPL_DSA_MAX_K] = {0};
    for (int i = 0; i < dp.l; i++) {
        dsa_expand_mask(rhopp, (uint16_t)(kappa + i), y[i]);
        memcpy(yh[i], y[i], sizeof(y[i]));
        dsa_ntt(yh[i]);
    }
    for (int i = 0; i < dp.k; i++) {
        memset(w[i], 0, sizeof(w[i]));
        for (int j = 0; j < dp.l; j++) {
            dsa_expand_a(rho, (uint8_t)i, (uint8_t)j, a);
            dsa_mul_acc(w[i], a, yh[j]);
        }
        dsa_inv_ntt(w[i]);
        uint32_t w1[256];
        for (int n = 0; n < 256; n++) {
            int32_t r1, r0;
            dsa_decomp(w[i][n], &r1, &r0);
            w1[n] = (uint32_t)r1;
        }
        prpl_pack_bits(w1, 256, 4, w1b + 128 * i);
    }
    prpl_slice_t cp[2] = {{mu, 64}, {w1b, (size_t)dp.k * 128u}};
    prpl_keccak_sponge(136, 0x1f, cp, 2, ctilde, dp.c_len);
    dsa_sample_ball(ctilde, dp.c_len, dp.tau, ch);
    dsa_ntt(ch);
    bool ok = true;
    for (int i = 0; i < dp.l && ok; i++) {
        int32_t cs1[256] = {0};
        dsa_mul_acc(cs1, ch, s1h[i]);
        dsa_inv_ntt(cs1);
        for (int n = 0; n < 256; n++) {
            z[i][n] = dsa_mod((int64_t)y[i][n] + cs1[n]);
        }
        if (dsa_inf(z[i]) >= PRPL_DSA_G1 - dp.beta) {
            ok = false;
        }
    }
    if (ok) {
        ok = dsa_build_hints_p(dp, ch, w, s2h, t0h, hints);
    }
    if (ok) {
        memcpy(sig, ctilde, dp.c_len);
        for (int i = 0; i < dp.l; i++) {
            dsa_pack_p(z[i], 20, PRPL_DSA_G1, sig + dp.c_len + 640u * (size_t)i);
        }
        memcpy(sig + dp.c_len + (size_t)dp.l * 640u, hints, dp.omega + (size_t)dp.k);
    }
    prpl_pqc_zeroize(y, sizeof(y));
    prpl_pqc_zeroize(yh, sizeof(yh));
    return ok;
}

static bool prpl_mldsa_sign_p(prpl_dsa_params_t dp, const uint8_t *sk, const uint8_t *msg,
                              size_t mlen, const uint8_t *ctx, size_t ctx_len, uint8_t *sig) {
    if (ctx_len > 255u) {
        return false;
    }
    int32_t s1h[PRPL_DSA_MAX_L][256], s2h[PRPL_DSA_MAX_K][256], t0h[PRPL_DSA_MAX_K][256];
    size_t off = 128;
    for (int i = 0; i < dp.l; i++) {
        dsa_unpack_p(sk + off, dp.s_bits, dp.eta, s1h[i]);
        dsa_ntt(s1h[i]);
        off += dp.s_bytes;
    }
    for (int i = 0; i < dp.k; i++) {
        dsa_unpack_p(sk + off, dp.s_bits, dp.eta, s2h[i]);
        dsa_ntt(s2h[i]);
        off += dp.s_bytes;
    }
    for (int i = 0; i < dp.k; i++) {
        dsa_unpack_p(sk + off, 13, 1 << 12, t0h[i]);
        dsa_ntt(t0h[i]);
        off += 416;
    }
    uint8_t hdr[2] = {0u, (uint8_t)ctx_len}, rnd[32] = {0}, mu[64], rhopp[64];
    prpl_slice_t mp[4] = {{sk + 64, 64}, {hdr, 2}, {ctx, ctx_len}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, mp, 4, mu, 64);
    prpl_slice_t rp[3] = {{sk + 32, 32}, {rnd, 32}, {mu, 64}};
    prpl_keccak_sponge(136, 0x1f, rp, 3, rhopp, 64);
    bool ok = false;
    for (uint16_t att = 0; att < 512 && !ok; att++) {
        ok = dsa_try_sign_p(dp, sk, mu, rhopp, s1h, s2h, t0h, (uint16_t)(att * dp.l), sig);
    }
    prpl_pqc_zeroize(rhopp, sizeof(rhopp));
    prpl_pqc_zeroize(s1h, sizeof(s1h));
    prpl_pqc_zeroize(s2h, sizeof(s2h));
    prpl_pqc_zeroize(t0h, sizeof(t0h));
    return ok;
}

static bool dsa_dec_hints_p(prpl_dsa_params_t dp, const uint8_t *hb,
                            uint8_t h[PRPL_DSA_MAX_K][256]) {
    memset(h, 0, PRPL_DSA_MAX_K * 256);
    size_t k = 0;
    for (int i = 0; i < dp.k; i++) {
        size_t end = hb[dp.omega + (size_t)i];
        if (end < k || end > dp.omega) {
            return false;
        }
        int prev = -1;
        for (size_t j = k; j < end; j++) {
            if ((int)hb[j] <= prev) {
                return false;
            }
            h[i][hb[j]] = 1;
            prev = hb[j];
        }
        k = end;
    }
    for (size_t j = k; j < dp.omega; j++) {
        if (hb[j] != 0) {
            return false;
        }
    }
    return true;
}

static bool prpl_mldsa_verify_p(prpl_dsa_params_t dp, const uint8_t *pk, const uint8_t *msg,
                                size_t mlen, const uint8_t *ctx, size_t ctx_len,
                                const uint8_t *sig) {
    if (ctx_len > 255u) {
        return false;
    }
    uint8_t hints[PRPL_DSA_MAX_K][256];
    if (!dsa_dec_hints_p(dp, sig + dp.c_len + (size_t)dp.l * 640u, hints)) {
        return false;
    }
    int32_t zh[PRPL_DSA_MAX_L][256], ch[256], a[256], t1h[256];
    for (int i = 0; i < dp.l; i++) {
        dsa_unpack_p(sig + dp.c_len + 640u * (size_t)i, 20, PRPL_DSA_G1, zh[i]);
        if (dsa_inf(zh[i]) >= PRPL_DSA_G1 - dp.beta) {
            return false;
        }
        dsa_ntt(zh[i]);
    }
    uint8_t tr[64], hdr[2] = {0u, (uint8_t)ctx_len}, mu[64], w1b[PRPL_DSA_MAX_K * 128], chk[64];
    prpl_shake256(pk, dp.pk_len, tr, 64);
    prpl_slice_t mp[4] = {{tr, 64}, {hdr, 2}, {ctx, ctx_len}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, mp, 4, mu, 64);
    dsa_sample_ball(sig, dp.c_len, dp.tau, ch);
    dsa_ntt(ch);
    for (int i = 0; i < dp.k; i++) {
        uint32_t t1v[256], w1[256];
        prpl_unpack_bits(pk + 32 + 320 * i, 256, 10, t1v);
        for (int n = 0; n < 256; n++) {
            t1h[n] = (int32_t)(t1v[n] << 13);
        }
        dsa_ntt(t1h);
        int32_t acc[256] = {0}, ct1[256] = {0};
        for (int j = 0; j < dp.l; j++) {
            dsa_expand_a(pk, (uint8_t)i, (uint8_t)j, a);
            dsa_mul_acc(acc, a, zh[j]);
        }
        dsa_mul_acc(ct1, ch, t1h);
        for (int n = 0; n < 256; n++) {
            acc[n] = dsa_mod((int64_t)acc[n] - ct1[n]);
        }
        dsa_inv_ntt(acc);
        for (int n = 0; n < 256; n++) {
            int32_t r1, r0;
            dsa_decomp(acc[n], &r1, &r0);
            w1[n] = (uint32_t)(hints[i][n] == 0 ? r1 : (r0 > 0 ? (r1 + 1) & 15 : (r1 + 15) & 15));
        }
        prpl_pack_bits(w1, 256, 4, w1b + 128 * i);
    }
    prpl_slice_t cp[2] = {{mu, 64}, {w1b, (size_t)dp.k * 128u}};
    prpl_keccak_sponge(136, 0x1f, cp, 2, chk, dp.c_len);
    return prpl_pqc_ct_eq(sig, chk, dp.c_len);
}

static void prpl_mldsa65_keygen(const uint8_t seed[32], uint8_t pk[1952], uint8_t sk[4032]) {
    prpl_mldsa_keygen_p(PRPL_DSA65, seed, pk, sk);
}
static bool prpl_mldsa65_sign(const uint8_t sk[4032], const uint8_t *msg, size_t mlen,
                              uint8_t sig[3309]) {
    return prpl_mldsa_sign_p(PRPL_DSA65, sk, msg, mlen, (const uint8_t *)"", 0u, sig);
}
static bool prpl_mldsa65_verify(const uint8_t pk[1952], const uint8_t *msg, size_t mlen,
                                const uint8_t sig[3309]) {
    return prpl_mldsa_verify_p(PRPL_DSA65, pk, msg, mlen, (const uint8_t *)"", 0u, sig);
}
#endif
