/* Pure ISO C11 RFC 7748 X25519 & RFC 8032 Ed25519 (zero external dependencies).
 * Uses signed 16-limb radix-2^16 field elements (TweetNaCl style) + 64-byte scalar reduction. */
#if !defined(PRPL_EMBEDDED_NO_STD)

typedef int64_t prpl_fe[16];

static const prpl_fe PRPL_FE_0 = {0};
static const prpl_fe PRPL_FE_1 = {1};
static const prpl_fe PRPL_FE_D = {0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070,
                                  0xe898, 0x7779, 0x4079, 0x8cc7, 0xfe73, 0x2b6f, 0x6cee, 0x5203};
static const prpl_fe PRPL_FE_D2 = {0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0,
                                   0xd130, 0xeef3, 0x80f2, 0x198e, 0xfce7, 0x56df, 0xd9dc, 0x2406};
static const prpl_fe PRPL_FE_X = {0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c,
                                  0xdc5c, 0xfdd6, 0xe231, 0xc0a4, 0x53fe, 0xcd6e, 0x36d3, 0x2169};
static const prpl_fe PRPL_FE_Y = {0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
                                  0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666};
static const prpl_fe PRPL_FE_I = {0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43,
                                  0xd7a7, 0x3dfb, 0x0099, 0x2b4d, 0xdf0b, 0x4fc1, 0x2480, 0x2b83};

static void prpl_fe_car(prpl_fe o) {
    for (int i = 0; i < 16; i++) {
        o[i] += (1LL << 16);
        int64_t c = o[i] >> 16;
        o[(i + 1) * (i < 15)] += c - 1 + 37 * (c - 1) * (i == 15);
        o[i] -= (int64_t)((uint64_t)c << 16);
    }
}

static void prpl_fe_sel(prpl_fe p, prpl_fe q, int b) {
    int64_t c = ~(int64_t)(b - 1);
    for (int i = 0; i < 16; i++) {
        int64_t t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

static void prpl_fe_pack(uint8_t o[32], const prpl_fe n) {
    prpl_fe t, m;
    memcpy(t, n, sizeof(prpl_fe));
    prpl_fe_car(t);
    prpl_fe_car(t);
    prpl_fe_car(t);
    for (int j = 0; j < 2; j++) {
        m[0] = t[0] - 0xffed;
        for (int i = 1; i < 15; i++) {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        int b = (int)((m[15] >> 16) & 1);
        m[14] &= 0xffff;
        prpl_fe_sel(t, m, 1 - b);
    }
    for (int i = 0; i < 16; i++) {
        o[2 * i] = (uint8_t)(t[i] & 0xff);
        o[2 * i + 1] = (uint8_t)(t[i] >> 8);
    }
}

static void prpl_fe_unpack(prpl_fe o, const uint8_t n[32]) {
    for (int i = 0; i < 16; i++) {
        o[i] = (int64_t)n[2 * i] + ((int64_t)n[2 * i + 1] << 8);
    }
    o[15] &= 0x7fff;
}

static void prpl_fe_add(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    for (int i = 0; i < 16; i++) {
        o[i] = a[i] + b[i];
    }
}
static void prpl_fe_sub(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    for (int i = 0; i < 16; i++) {
        o[i] = a[i] - b[i];
    }
}
static void prpl_fe_mul(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    int64_t t[31] = {0};
    for (int i = 0; i < 16; i++) {
        for (int j = 0; j < 16; j++) {
            t[i + j] += a[i] * b[j];
        }
    }
    for (int i = 0; i < 15; i++) {
        t[i] += 38 * t[i + 16];
    }
    memcpy(o, t, sizeof(prpl_fe));
    prpl_fe_car(o);
    prpl_fe_car(o);
}
static void prpl_fe_sq(prpl_fe o, const prpl_fe a) { prpl_fe_mul(o, a, a); }

static void prpl_fe_inv(prpl_fe o, const prpl_fe i) {
    prpl_fe c;
    memcpy(c, i, sizeof(prpl_fe));
    for (int a = 253; a >= 0; a--) {
        prpl_fe_sq(c, c);
        if (a != 2 && a != 4) {
            prpl_fe_mul(c, c, i);
        }
    }
    memcpy(o, c, sizeof(prpl_fe));
}

static void prpl_fe_pow2523(prpl_fe o, const prpl_fe i) {
    prpl_fe c;
    memcpy(c, i, sizeof(prpl_fe));
    for (int a = 250; a >= 0; a--) {
        prpl_fe_sq(c, c);
        if (a != 1) {
            prpl_fe_mul(c, c, i);
        }
    }
    memcpy(o, c, sizeof(prpl_fe));
}

static bool prpl_x25519_scalarmult(uint8_t out[32], const uint8_t scalar[32],
                                   const uint8_t point[32]) {
    static const prpl_fe c121665 = {0xdb41, 1};
    uint8_t z[32];
    memcpy(z, scalar, 32u);
    z[0] &= 248u;
    z[31] = (uint8_t)((z[31] & 127u) | 64u);
    prpl_fe x, a, b, c, d, e, f, da, cb;
    prpl_fe_unpack(x, point);
    memcpy(a, PRPL_FE_1, sizeof(prpl_fe));
    memset(b, 0, sizeof(prpl_fe));
    memcpy(c, x, sizeof(prpl_fe));
    memcpy(d, PRPL_FE_1, sizeof(prpl_fe));
    for (int i = 254; i >= 0; i--) {
        int r = (z[i >> 3] >> (i & 7)) & 1;
        prpl_fe_sel(a, c, r);
        prpl_fe_sel(b, d, r);
        prpl_fe_add(e, a, b);
        prpl_fe_sub(a, a, b);
        prpl_fe_add(f, c, d);
        prpl_fe_sub(c, c, d);
        prpl_fe_mul(da, c, e);
        prpl_fe_mul(cb, a, f);
        prpl_fe_add(c, da, cb);
        prpl_fe_sub(d, da, cb);
        prpl_fe_sq(c, c);
        prpl_fe_sq(d, d);
        prpl_fe_mul(d, d, x);
        prpl_fe_sq(e, e);
        prpl_fe_sq(a, a);
        prpl_fe_mul(b, e, a);
        prpl_fe_sub(e, e, a);
        prpl_fe_mul(f, e, c121665);
        prpl_fe_add(f, f, a);
        prpl_fe_mul(f, f, e);
        memcpy(a, b, sizeof(prpl_fe));
        memcpy(b, f, sizeof(prpl_fe));
        prpl_fe_sel(a, c, r);
        prpl_fe_sel(b, d, r);
    }
    prpl_fe_inv(b, b);
    prpl_fe_mul(a, a, b);
    prpl_fe_pack(out, a);
    uint8_t acc = 0;
    for (int i = 0; i < 32; i++) {
        acc |= out[i];
    }
    return acc != 0u;
}

static void prpl_ed_add(prpl_fe p[4], const prpl_fe q[4]) {
    prpl_fe a, b, c, d, t, e, f, g, h;
    prpl_fe_sub(a, p[1], p[0]);
    prpl_fe_sub(t, q[1], q[0]);
    prpl_fe_mul(a, a, t);
    prpl_fe_add(b, p[0], p[1]);
    prpl_fe_add(t, q[0], q[1]);
    prpl_fe_mul(b, b, t);
    prpl_fe_mul(c, p[3], q[3]);
    prpl_fe_mul(c, c, PRPL_FE_D2);
    prpl_fe_mul(d, p[2], q[2]);
    prpl_fe_add(d, d, d);
    prpl_fe_sub(e, b, a);
    prpl_fe_sub(f, d, c);
    prpl_fe_add(g, d, c);
    prpl_fe_add(h, b, a);
    prpl_fe_mul(p[0], e, f);
    prpl_fe_mul(p[1], h, g);
    prpl_fe_mul(p[2], g, f);
    prpl_fe_mul(p[3], e, h);
}

static void prpl_ed_cswap(prpl_fe p[4], prpl_fe q[4], int b) {
    for (int i = 0; i < 4; i++) {
        prpl_fe_sel(p[i], q[i], b);
    }
}

static void prpl_ed_scalarmult(prpl_fe p[4], const prpl_fe q[4], const uint8_t s[32]) {
    prpl_fe r[4];
    memcpy(r, q, sizeof(r));
    memcpy(p[0], PRPL_FE_0, sizeof(prpl_fe));
    memcpy(p[1], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(p[2], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(p[3], PRPL_FE_0, sizeof(prpl_fe));
    for (int i = 255; i >= 0; i--) {
        int b = (s[i / 8] >> (i & 7)) & 1;
        prpl_ed_cswap(p, r, b);
        prpl_ed_add(r, p);
        prpl_ed_add(p, p);
        prpl_ed_cswap(p, r, b);
    }
}

static void prpl_ed_scalarbase(prpl_fe p[4], const uint8_t s[32]) {
    prpl_fe q[4];
    memcpy(q[0], PRPL_FE_X, sizeof(prpl_fe));
    memcpy(q[1], PRPL_FE_Y, sizeof(prpl_fe));
    memcpy(q[2], PRPL_FE_1, sizeof(prpl_fe));
    prpl_fe_mul(q[3], PRPL_FE_X, PRPL_FE_Y);
    prpl_ed_scalarmult(p, q, s);
}

static void prpl_ed_pack(uint8_t r[32], const prpl_fe p[4]) {
    prpl_fe tx, ty, zi;
    uint8_t xb[32];
    prpl_fe_inv(zi, p[2]);
    prpl_fe_mul(tx, p[0], zi);
    prpl_fe_mul(ty, p[1], zi);
    prpl_fe_pack(r, ty);
    prpl_fe_pack(xb, tx);
    r[31] ^= (uint8_t)((xb[0] & 1u) << 7);
}

static bool prpl_ed_unpack(prpl_fe r[4], const uint8_t p[32]) {
    prpl_fe t, chk, num, den, den2, den4, den6;
    uint8_t xb[32];
    memcpy(r[2], PRPL_FE_1, sizeof(prpl_fe));
    prpl_fe_unpack(r[1], p);
    prpl_fe_sq(num, r[1]);
    prpl_fe_mul(den, num, PRPL_FE_D);
    prpl_fe_sub(num, num, r[2]);
    prpl_fe_add(den, r[2], den);
    prpl_fe_sq(den2, den);
    prpl_fe_sq(den4, den2);
    prpl_fe_mul(den6, den4, den2);
    prpl_fe_mul(t, den6, num);
    prpl_fe_mul(t, t, den);
    prpl_fe_pow2523(t, t);
    prpl_fe_mul(t, t, num);
    prpl_fe_mul(t, t, den);
    prpl_fe_mul(t, t, den);
    prpl_fe_mul(r[0], t, den);
    prpl_fe_sq(chk, r[0]);
    prpl_fe_mul(chk, chk, den);
    uint8_t c1[32], c2[32];
    prpl_fe_pack(c1, chk);
    prpl_fe_pack(c2, num);
    if (!pv_crypto_ct_bytes_eq(c1, c2, 32u)) {
        prpl_fe_mul(r[0], r[0], PRPL_FE_I);
    }
    prpl_fe_sq(chk, r[0]);
    prpl_fe_mul(chk, chk, den);
    prpl_fe_pack(c1, chk);
    if (!pv_crypto_ct_bytes_eq(c1, c2, 32u)) {
        return false;
    }
    prpl_fe_pack(xb, r[0]);
    if ((xb[0] & 1u) != (uint8_t)(p[31] >> 7)) {
        prpl_fe_sub(r[0], PRPL_FE_0, r[0]);
    }
    prpl_fe_mul(r[3], r[0], r[1]);
    return true;
}

static void prpl_ed_mod_l(uint8_t r[32], int64_t x[64]) {
    static const uint8_t L[32] = {0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7,
                                  0xa2, 0xde, 0xf9, 0xde, 0x14, 0,    0,    0,    0,    0,    0,
                                  0,    0,    0,    0,    0,    0,    0,    0,    0,    0x10};
    for (int i = 63; i >= 32; i--) {
        int64_t carry = 0;
        for (int j = i - 32; j < i - 12; j++) {
            x[j] += carry - 16 * x[i] * (int64_t)L[j - (i - 32)];
            carry = (x[j] + 128) >> 8;
            x[j] -= (int64_t)((uint64_t)carry << 8);
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    int64_t carry = 0;
    for (int j = 0; j < 32; j++) {
        x[j] += carry - (x[31] >> 4) * (int64_t)L[j];
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for (int j = 0; j < 32; j++) {
        x[j] -= carry * (int64_t)L[j];
    }
    for (int i = 0; i < 32; i++) {
        x[i + 1] += x[i] >> 8;
        r[i] = (uint8_t)(x[i] & 255);
    }
}

static void prpl_ed_reduce(uint8_t r[32], const uint8_t h[64]) {
    int64_t x[64];
    for (int i = 0; i < 64; i++) {
        x[i] = (int64_t)h[i];
    }
    prpl_ed_mod_l(r, x);
}

static void prpl_crypto_sha512_raw(const uint8_t *data, size_t len, uint8_t out[64]);

static void prpl_ed25519_pubkey(const uint8_t seed[32], uint8_t pk[32]) {
    uint8_t d[64];
    prpl_crypto_sha512_raw(seed, 32u, d);
    d[0] &= 248u;
    d[31] = (uint8_t)((d[31] & 127u) | 64u);
    prpl_fe p[4];
    prpl_ed_scalarbase(p, d);
    prpl_ed_pack(pk, p);
}

static void prpl_ed25519_sign_raw(const uint8_t seed[32], const uint8_t *msg, size_t mlen,
                                  uint8_t sig[64]) {
    uint8_t d[64], pk[32], r_hash[64], r_red[32], k_hash[64], k_red[32];
    prpl_crypto_sha512_raw(seed, 32u, d);
    d[0] &= 248u;
    d[31] = (uint8_t)((d[31] & 127u) | 64u);
    prpl_fe p[4];
    prpl_ed_scalarbase(p, d);
    prpl_ed_pack(pk, p);
    uint8_t *buf = (uint8_t *)malloc(64u + mlen);
    if (!buf) {
        memset(sig, 0, 64u);
        return;
    }
    memcpy(buf, d + 32u, 32u);
    if (mlen > 0u) {
        memcpy(buf + 32u, msg, mlen);
    }
    prpl_crypto_sha512_raw(buf, 32u + mlen, r_hash);
    prpl_ed_reduce(r_red, r_hash);
    prpl_ed_scalarbase(p, r_red);
    prpl_ed_pack(sig, p);
    memcpy(buf, sig, 32u);
    memcpy(buf + 32u, pk, 32u);
    if (mlen > 0u) {
        memcpy(buf + 64u, msg, mlen);
    }
    prpl_crypto_sha512_raw(buf, 64u + mlen, k_hash);
    free(buf);
    prpl_ed_reduce(k_red, k_hash);
    int64_t x[64] = {0};
    for (int i = 0; i < 32; i++) {
        x[i] = (int64_t)r_red[i];
    }
    for (int i = 0; i < 32; i++) {
        for (int j = 0; j < 32; j++) {
            x[i + j] += (int64_t)k_red[i] * (int64_t)d[j];
        }
    }
    prpl_ed_mod_l(sig + 32u, x);
}

static bool prpl_ed25519_verify_raw(const uint8_t pk[32], const uint8_t *msg, size_t mlen,
                                    const uint8_t sig[64]) {
    prpl_fe a[4], p[4], q[4];
    if (!prpl_ed_unpack(a, pk)) {
        return false;
    }
    uint8_t *buf = (uint8_t *)malloc(64u + mlen);
    if (!buf) {
        return false;
    }
    memcpy(buf, sig, 32u);
    memcpy(buf + 32u, pk, 32u);
    if (mlen > 0u) {
        memcpy(buf + 64u, msg, mlen);
    }
    uint8_t h[64], h_red[32], check[32];
    prpl_crypto_sha512_raw(buf, 64u + mlen, h);
    free(buf);
    prpl_ed_reduce(h_red, h);
    prpl_fe_sub(a[0], PRPL_FE_0, a[0]);
    prpl_fe_sub(a[3], PRPL_FE_0, a[3]);
    prpl_ed_scalarmult(p, a, h_red);
    prpl_ed_scalarbase(q, sig + 32u);
    prpl_ed_add(p, q);
    prpl_ed_pack(check, p);
    return pv_crypto_ct_bytes_eq(check, sig, 32u);
}
#endif
