/* Freestanding RFC 4648 Base64, Base64URL, Base32, Hex, and RFC 7617 Basic Auth (`std/encoding`).
 * Uses 256-byte branchless decode LUTs, 64-bit SWAR fast paths, strict RFC 4648 §3.5 canonical
 * padding & non-zero trailing-bit validation, and full UTF-8 + NUL validation. */

static const char prpl_enc_b64_std[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char prpl_enc_b64_url[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
static const char prpl_enc_b32_tbl[33] = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
static const char prpl_enc_hex_tbl[17] = "0123456789abcdef";

static const uint8_t prpl_enc_b64_std_lut[256] = {
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 62,  255, 255, 255, 63,  52,  53,  54,  55,  56,  57,  58,  59,  60,
    61,  255, 255, 255, 255, 255, 255, 255, 0,   1,   2,   3,   4,   5,   6,   7,   8,   9,   10,
    11,  12,  13,  14,  15,  16,  17,  18,  19,  20,  21,  22,  23,  24,  25,  255, 255, 255, 255,
    255, 255, 26,  27,  28,  29,  30,  31,  32,  33,  34,  35,  36,  37,  38,  39,  40,  41,  42,
    43,  44,  45,  46,  47,  48,  49,  50,  51,  255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255};

static const uint8_t prpl_enc_b64_url_lut[256] = {
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 62,  255, 255, 52,  53,  54,  55,  56,  57,  58,  59,  60,
    61,  255, 255, 255, 255, 255, 255, 255, 0,   1,   2,   3,   4,   5,   6,   7,   8,   9,   10,
    11,  12,  13,  14,  15,  16,  17,  18,  19,  20,  21,  22,  23,  24,  25,  255, 255, 255, 255,
    63,  255, 26,  27,  28,  29,  30,  31,  32,  33,  34,  35,  36,  37,  38,  39,  40,  41,  42,
    43,  44,  45,  46,  47,  48,  49,  50,  51,  255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255};

static const uint8_t prpl_enc_hex_lut[256] = {
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0,   1,   2,   3,   4,   5,   6,   7,   8,
    9,   255, 255, 255, 255, 255, 255, 255, 10,  11,  12,  13,  14,  15,  255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 10,  11,  12,  13,  14,  15,  255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255};

static const uint8_t prpl_enc_b32_lut[256] = {
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 26,  27,  28,  29,  30,  31,  255,
    255, 255, 255, 255, 255, 255, 255, 255, 0,   1,   2,   3,   4,   5,   6,   7,   8,   9,   10,
    11,  12,  13,  14,  15,  16,  17,  18,  19,  20,  21,  22,  23,  24,  25,  255, 255, 255, 255,
    255, 255, 0,   1,   2,   3,   4,   5,   6,   7,   8,   9,   10,  11,  12,  13,  14,  15,  16,
    17,  18,  19,  20,  21,  22,  23,  24,  25,  255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255};

static int pv_enc_b64_val(unsigned char c, bool url_safe) {
    uint8_t v = (url_safe ? prpl_enc_b64_url_lut : prpl_enc_b64_std_lut)[c];
    return v == 255u ? -1 : (int)v;
}

static bool pv_enc_is_cont(uint8_t x) { return (x & 0xC0u) == 0x80u; }

static size_t pv_enc_utf8_3(const uint8_t *b, size_t i, size_t n) {
    uint8_t c = b[i];
    if (i + 2u >= n || !pv_enc_is_cont(b[i + 1u]) || !pv_enc_is_cont(b[i + 2u]))
        return 0u;
    if ((c == 0xE0u && b[i + 1u] < 0xA0u) || (c == 0xEDu && b[i + 1u] >= 0xA0u))
        return 0u;
    return 3u;
}

static size_t pv_enc_utf8_4(const uint8_t *b, size_t i, size_t n) {
    uint8_t c = b[i];
    if (i + 3u >= n || c > 0xF4u || !pv_enc_is_cont(b[i + 1u]) || !pv_enc_is_cont(b[i + 2u]) ||
        !pv_enc_is_cont(b[i + 3u]))
        return 0u;
    if ((c == 0xF0u && b[i + 1u] < 0x90u) || (c == 0xF4u && b[i + 1u] > 0x8Fu))
        return 0u;
    return 4u;
}

static size_t pv_enc_utf8_step(const uint8_t *b, size_t i, size_t n) {
    uint8_t c = b[i];
    if (c == 0u)
        return 0u;
    if (c < 0x80u)
        return 1u;
    if ((c & 0xE0u) == 0xC0u)
        return (i + 1u < n && c >= 0xC2u && pv_enc_is_cont(b[i + 1u])) ? 2u : 0u;
    if ((c & 0xF0u) == 0xE0u)
        return pv_enc_utf8_3(b, i, n);
    if ((c & 0xF8u) == 0xF0u)
        return pv_enc_utf8_4(b, i, n);
    return 0u;
}

static bool pv_enc_valid_utf8_no_nul(const uint8_t *b, size_t n) {
    size_t i = 0u;
    while (i < n) {
        size_t step = pv_enc_utf8_step(b, i, n);
        if (step == 0u)
            return false;
        i += step;
    }
    return true;
}

static size_t pv_enc_b64_write(const uint8_t *s, size_t n, const char *alpha, bool pad, char *out) {
    size_t p = 0, i = 0;
    while (i + 6u <= n) {
        uint64_t w = ((uint64_t)s[i] << 56u) | ((uint64_t)s[i + 1u] << 48u) |
                     ((uint64_t)s[i + 2u] << 40u) | ((uint64_t)s[i + 3u] << 32u) |
                     ((uint64_t)s[i + 4u] << 24u) | ((uint64_t)s[i + 5u] << 16u);
        out[p++] = alpha[(w >> 58u) & 0x3fu];
        out[p++] = alpha[(w >> 52u) & 0x3fu];
        out[p++] = alpha[(w >> 46u) & 0x3fu];
        out[p++] = alpha[(w >> 40u) & 0x3fu];
        out[p++] = alpha[(w >> 34u) & 0x3fu];
        out[p++] = alpha[(w >> 28u) & 0x3fu];
        out[p++] = alpha[(w >> 22u) & 0x3fu];
        out[p++] = alpha[(w >> 16u) & 0x3fu];
        i += 6u;
    }
    for (; i < n; i += 3u) {
        uint32_t b0 = s[i];
        uint32_t b1 = (i + 1u < n) ? s[i + 1u] : 0u;
        uint32_t b2 = (i + 2u < n) ? s[i + 2u] : 0u;
        uint32_t t = (b0 << 16u) | (b1 << 8u) | b2;
        out[p++] = alpha[(t >> 18u) & 0x3fu];
        out[p++] = alpha[(t >> 12u) & 0x3fu];
        if (i + 1u < n)
            out[p++] = alpha[(t >> 6u) & 0x3fu];
        else if (pad)
            out[p++] = '=';
        if (i + 2u < n)
            out[p++] = alpha[t & 0x3fu];
        else if (pad)
            out[p++] = '=';
    }
    out[p] = '\0';
    return p;
}

static prpl_val_t pv_enc_b64_bytes(const char *s, size_t n, const char *alpha, bool pad) {
    char *out = (char *)prpl_rt_alloc_raw(((n + 2u) / 3u) * 4u + 1u);
    pv_enc_b64_write((const uint8_t *)s, n, alpha, pad, out);
    return pv_text(out);
}

static prpl_val_t pv_enc_b64_encode_impl(const char *s, const char *alpha, bool pad) {
    return pv_enc_b64_bytes(s, strlen(s), alpha, pad);
}

static bool pv_enc_b64_check_len(const char *s, size_t raw_n, bool require_pad, size_t *out_n) {
    if (raw_n == 0u) {
        *out_n = 0u;
        return true;
    }
    size_t pad = 0u;
    while (pad < raw_n && s[raw_n - 1u - pad] == '=')
        pad++;
    if (pad > 2u)
        return false;
    size_t n = raw_n - pad;
    if (n == 0u || (n % 4u) == 1u)
        return false;
    if ((pad > 0u || require_pad) && (raw_n % 4u) != 0u)
        return false;
    *out_n = n;
    return true;
}

static prpl_val_t pv_enc_b64_decode_bytes(const char *s, bool url_safe, bool require_pad,
                                          size_t *size) {
    size_t n = 0u;
    if (!pv_enc_b64_check_len(s, strlen(s), require_pad, &n))
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    const uint8_t *lut = url_safe ? prpl_enc_b64_url_lut : prpl_enc_b64_std_lut;
    char *out = (char *)prpl_rt_alloc_raw((n * 3u) / 4u + 2u);
    size_t p = 0u, full = (n / 4u) * 4u;
    for (size_t i = 0u; i < full; i += 4u) {
        uint8_t v0 = lut[(uint8_t)s[i]], v1 = lut[(uint8_t)s[i + 1u]];
        uint8_t v2 = lut[(uint8_t)s[i + 2u]], v3 = lut[(uint8_t)s[i + 3u]];
        if (((v0 | v1 | v2 | v3) & 0x80u) != 0u)
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[p++] = (char)((v0 << 2u) | (v1 >> 4u));
        out[p++] = (char)((v1 << 4u) | (v2 >> 2u));
        out[p++] = (char)((v2 << 6u) | v3);
    }
    size_t rem = n - full;
    if (rem == 2u) {
        uint8_t v0 = lut[(uint8_t)s[full]], v1 = lut[(uint8_t)s[full + 1u]];
        if ((((v0 | v1) & 0x80u) != 0u) || ((v1 & 0x0fu) != 0u))
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[p++] = (char)((v0 << 2u) | (v1 >> 4u));
    } else if (rem == 3u) {
        uint8_t v0 = lut[(uint8_t)s[full]], v1 = lut[(uint8_t)s[full + 1u]];
        uint8_t v2 = lut[(uint8_t)s[full + 2u]];
        if ((((v0 | v1 | v2) & 0x80u) != 0u) || ((v2 & 0x03u) != 0u))
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[p++] = (char)((v0 << 2u) | (v1 >> 4u));
        out[p++] = (char)((v1 << 4u) | (v2 >> 2u));
    }
    if (size)
        *size = p;
    else if (!pv_enc_valid_utf8_no_nul((const uint8_t *)out, p))
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    out[p] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_enc_b64_decode_impl(const char *s, bool url_safe, bool require_pad) {
    return pv_enc_b64_decode_bytes(s, url_safe, require_pad, NULL);
}

static prpl_val_t pv_encoding_base32_encode(prpl_val_t v) {
    const uint8_t *s = (const uint8_t *)pv_to_str(v);
    size_t n = strlen((const char *)s);
    char *out = (char *)prpl_rt_alloc_raw(((n + 4u) / 5u) * 8u + 1u);
    size_t p = 0u;
    for (size_t i = 0u; i < n; i += 5u) {
        size_t rem = (n - i) < 5u ? (n - i) : 5u;
        uint64_t acc = 0u;
        for (size_t k = 0u; k < rem; k++)
            acc |= ((uint64_t)s[i + k]) << (32u - k * 8u);
        size_t emit = (rem * 8u + 4u) / 5u;
        for (size_t k = 0u; k < 8u; k++)
            out[p++] = (k < emit) ? prpl_enc_b32_tbl[(acc >> (35u - k * 5u)) & 0x1fu] : '=';
    }
    out[p] = '\0';
    return pv_text(out);
}

static bool pv_enc_b32_decode_chunk(const char *s, size_t chunk, char *out, size_t *p) {
    uint64_t acc = 0u;
    for (size_t k = 0u; k < chunk; k++) {
        uint8_t val = prpl_enc_b32_lut[(uint8_t)s[k]];
        if ((val & 0x80u) != 0u)
            return false;
        acc = (acc << 5u) | val;
    }
    size_t bits = chunk * 5u, extra = bits % 8u;
    if ((acc & (((uint64_t)1u << extra) - 1u)) != 0u)
        return false;
    uint64_t sh = acc >> extra;
    for (size_t k = bits / 8u; k > 0u; k--)
        out[(*p)++] = (char)((sh >> ((k - 1u) * 8u)) & 0xffu);
    return true;
}

static prpl_val_t pv_encoding_base32_decode(prpl_val_t v) {
    const char *s = pv_to_str(v);
    size_t raw_n = strlen(s);
    if (raw_n == 0u)
        return pv_text(prpl_rt_strdup(""));
    size_t pad = 0u;
    while (pad < raw_n && s[raw_n - 1u - pad] == '=')
        pad++;
    size_t n = raw_n - pad, rem = n % 8u;
    if (n == 0u || rem == 1u || rem == 3u || rem == 6u || (pad > 0u && (raw_n % 8u) != 0u))
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    char *out = (char *)prpl_rt_alloc_raw((n * 5u) / 8u + 2u);
    size_t p = 0u;
    for (size_t i = 0u; i < n; i += 8u) {
        size_t chunk = (n - i) < 8u ? (n - i) : 8u;
        if (!pv_enc_b32_decode_chunk(s + i, chunk, out, &p))
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    }
    if (!pv_enc_valid_utf8_no_nul((const uint8_t *)out, p))
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    out[p] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_encoding_hex_encode(prpl_val_t v) {
    const uint8_t *s = (const uint8_t *)pv_to_str(v);
    size_t n = strlen((const char *)s);
    char *out = (char *)prpl_rt_alloc_raw(n * 2u + 1u);
    for (size_t i = 0u; i < n; ++i) {
        out[i * 2u] = prpl_enc_hex_tbl[s[i] >> 4u];
        out[i * 2u + 1u] = prpl_enc_hex_tbl[s[i] & 0x0fu];
    }
    out[n * 2u] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_encoding_hex_decode(prpl_val_t v) {
    const char *s = pv_to_str(v);
    size_t n = strlen(s);
    if ((n & 1u) != 0u)
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    size_t out_n = n / 2u;
    char *out = (char *)prpl_rt_alloc_raw(out_n + 1u);
    for (size_t i = 0u; i < out_n; ++i) {
        uint8_t hi = prpl_enc_hex_lut[(uint8_t)s[i * 2u]];
        uint8_t lo = prpl_enc_hex_lut[(uint8_t)s[i * 2u + 1u]];
        if (((hi | lo) & 0x80u) != 0u)
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[i] = (char)((hi << 4u) | lo);
    }
    if (!pv_enc_valid_utf8_no_nul((const uint8_t *)out, out_n))
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    out[out_n] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_encoding_basic_auth(prpl_val_t user, prpl_val_t pass) {
    const char *u = pv_to_str(user);
    const char *p = pv_to_str(pass);
    size_t un = strlen(u), pn = strlen(p), jn = un + 1u + pn;
    uint8_t stack_buf[256];
    uint8_t *joined = jn <= sizeof(stack_buf) ? stack_buf : (uint8_t *)prpl_rt_alloc_raw(jn);
    memcpy(joined, u, un);
    joined[un] = ':';
    memcpy(joined + un + 1u, p, pn);
    char *out = (char *)prpl_rt_alloc_raw(6u + ((jn + 2u) / 3u) * 4u + 1u);
    memcpy(out, "Basic ", 6u);
    pv_enc_b64_write(joined, jn, prpl_enc_b64_std, true, out + 6u);
    return pv_text(out);
}

static prpl_val_t pv_std_encoding(const char *fn, int argc, const prpl_val_t *argv) {
    prpl_val_t a0 = argc >= 1 ? argv[0] : pv_text("");
    prpl_val_t a1 = argc >= 2 ? argv[1] : pv_text("");
    if (strcmp(fn, "base64_encode") == 0)
        return pv_enc_b64_encode_impl(pv_to_str(a0), prpl_enc_b64_std, true);
    if (strcmp(fn, "base64_decode") == 0)
        return pv_enc_b64_decode_impl(pv_to_str(a0), false, true);
    if (strcmp(fn, "base64url_encode") == 0)
        return pv_enc_b64_encode_impl(pv_to_str(a0), prpl_enc_b64_url, false);
    if (strcmp(fn, "base64url_decode") == 0)
        return pv_enc_b64_decode_impl(pv_to_str(a0), true, false);
    if (strcmp(fn, "base32_encode") == 0)
        return pv_encoding_base32_encode(a0);
    if (strcmp(fn, "base32_decode") == 0)
        return pv_encoding_base32_decode(a0);
    if (strcmp(fn, "hex_encode") == 0)
        return pv_encoding_hex_encode(a0);
    if (strcmp(fn, "hex_decode") == 0)
        return pv_encoding_hex_decode(a0);
    if (strcmp(fn, "basic_auth") == 0)
        return pv_encoding_basic_auth(a0, a1);
    return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
}
