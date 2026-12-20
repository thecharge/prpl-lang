/* Freestanding RFC 4648 Base64, Base64URL, Hex, and RFC 7617 Basic Auth (`std/encoding`). */

static const char prpl_enc_b64_std[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char prpl_enc_b64_url[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
static const char prpl_enc_hex_tbl[17] = "0123456789abcdef";

static prpl_val_t pv_enc_b64_encode_impl(const char *s, const char *alpha, bool pad) {
    size_t n = strlen(s);
    size_t cap = ((n + 2u) / 3u) * 4u + 1u;
    char *out = (char *)prpl_rt_alloc_raw(cap);
    size_t p = 0;
    for (size_t i = 0; i < n; i += 3u) {
        uint32_t b0 = (uint8_t)s[i];
        uint32_t b1 = (i + 1u < n) ? (uint8_t)s[i + 1u] : 0u;
        uint32_t b2 = (i + 2u < n) ? (uint8_t)s[i + 2u] : 0u;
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
    return pv_text(out);
}

static int pv_enc_b64_val(unsigned char c, bool url_safe) {
    if (c >= 'A' && c <= 'Z')
        return c - 'A';
    if (c >= 'a' && c <= 'z')
        return c - 'a' + 26;
    if (c >= '0' && c <= '9')
        return c - '0' + 52;
    if (!url_safe && c == '+')
        return 62;
    if (!url_safe && c == '/')
        return 63;
    if (url_safe && c == '-')
        return 62;
    if (url_safe && c == '_')
        return 63;
    return -1;
}

static prpl_val_t pv_enc_b64_decode_impl(const char *s, bool url_safe) {
    size_t n = strlen(s);
    while (n > 0u && s[n - 1u] == '=')
        --n;
    if ((n % 4u) == 1u)
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    char *out = (char *)prpl_rt_alloc_raw((n * 3u) / 4u + 2u);
    size_t p = 0;
    for (size_t i = 0; i < n; i += 4u) {
        int v0 = pv_enc_b64_val((unsigned char)s[i], url_safe);
        int v1 = pv_enc_b64_val((unsigned char)s[i + 1u], url_safe);
        if (v0 < 0 || v1 < 0)
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[p++] = (char)((v0 << 2) | (v1 >> 4));
        if (i + 2u < n) {
            int v2 = pv_enc_b64_val((unsigned char)s[i + 2u], url_safe);
            if (v2 < 0)
                return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
            out[p++] = (char)(((v1 & 0x0f) << 4) | (v2 >> 2));
            if (i + 3u < n) {
                int v3 = pv_enc_b64_val((unsigned char)s[i + 3u], url_safe);
                if (v3 < 0)
                    return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
                out[p++] = (char)(((v2 & 0x03) << 6) | v3);
            }
        }
    }
    out[p] = '\0';
    return pv_text(out);
}

static int pv_enc_hex_val(unsigned char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

static prpl_val_t pv_encoding_base64_encode(prpl_val_t v) {
    return pv_enc_b64_encode_impl(pv_to_str(v), prpl_enc_b64_std, true);
}

static prpl_val_t pv_encoding_base64_decode(prpl_val_t v) {
    return pv_enc_b64_decode_impl(pv_to_str(v), false);
}

static prpl_val_t pv_encoding_base64url_encode(prpl_val_t v) {
    return pv_enc_b64_encode_impl(pv_to_str(v), prpl_enc_b64_url, false);
}

static prpl_val_t pv_encoding_base64url_decode(prpl_val_t v) {
    return pv_enc_b64_decode_impl(pv_to_str(v), true);
}

static prpl_val_t pv_encoding_hex_encode(prpl_val_t v) {
    const char *s = pv_to_str(v);
    size_t n = strlen(s);
    char *out = (char *)prpl_rt_alloc_raw(n * 2u + 1u);
    for (size_t i = 0; i < n; ++i) {
        unsigned char b = (unsigned char)s[i];
        out[i * 2u] = prpl_enc_hex_tbl[b >> 4u];
        out[i * 2u + 1u] = prpl_enc_hex_tbl[b & 0x0fu];
    }
    out[n * 2u] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_encoding_hex_decode(prpl_val_t v) {
    const char *s = pv_to_str(v);
    size_t n = strlen(s);
    if ((n & 1u) != 0u)
        return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
    char *out = (char *)prpl_rt_alloc_raw(n / 2u + 1u);
    for (size_t i = 0; i < n; i += 2u) {
        int hi = pv_enc_hex_val((unsigned char)s[i]);
        int lo = pv_enc_hex_val((unsigned char)s[i + 1u]);
        if (hi < 0 || lo < 0)
            return pv_err("ValidationError", PRPL_MSG_INVALID_ENCODING);
        out[i / 2u] = (char)((hi << 4) | lo);
    }
    out[n / 2u] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_encoding_basic_auth(prpl_val_t user, prpl_val_t pass) {
    const char *u = pv_to_str(user);
    const char *p = pv_to_str(pass);
    size_t un = strlen(u);
    size_t pn = strlen(p);
    char *joined = (char *)prpl_rt_alloc_raw(un + pn + 2u);
    memcpy(joined, u, un);
    joined[un] = ':';
    memcpy(joined + un + 1u, p, pn);
    joined[un + pn + 1u] = '\0';
    prpl_val_t b64 = pv_enc_b64_encode_impl(joined, prpl_enc_b64_std, true);
    const char *bs = b64.as.s;
    size_t bn = strlen(bs);
    char *out = (char *)prpl_rt_alloc_raw(6u + bn + 1u);
    memcpy(out, "Basic ", 6u);
    memcpy(out + 6u, bs, bn + 1u);
    return pv_text(out);
}

static prpl_val_t pv_std_encoding(const char *fn, int argc, const prpl_val_t *argv) {
    prpl_val_t a0 = argc >= 1 ? argv[0] : pv_text("");
    prpl_val_t a1 = argc >= 2 ? argv[1] : pv_text("");
    if (strcmp(fn, "base64_encode") == 0)
        return pv_encoding_base64_encode(a0);
    if (strcmp(fn, "base64_decode") == 0)
        return pv_encoding_base64_decode(a0);
    if (strcmp(fn, "base64url_encode") == 0)
        return pv_encoding_base64url_encode(a0);
    if (strcmp(fn, "base64url_decode") == 0)
        return pv_encoding_base64url_decode(a0);
    if (strcmp(fn, "hex_encode") == 0)
        return pv_encoding_hex_encode(a0);
    if (strcmp(fn, "hex_decode") == 0)
        return pv_encoding_hex_decode(a0);
    if (strcmp(fn, "basic_auth") == 0)
        return pv_encoding_basic_auth(a0, a1);
    return pv_null();
}
