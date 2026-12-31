/* Pure RFC 3986 URL, query, cookie, CORS, and RFC 6455 WebSocket helpers for std/http. */
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <fcntl.h>
#if defined(__linux__)
#include <sys/syscall.h>
#endif
#endif

#ifdef __wasm__
static const char *prpl_url_memchr(const void *s, int c, size_t n) {
    const unsigned char *p = (const unsigned char *)s;
    for (size_t i = 0u; i < n; ++i) {
        if (p[i] == (unsigned char)c)
            return (const char *)(p + i);
    }
    return NULL;
}
static const char *prpl_url_strrchr(const char *s, int c) {
    const char *last = NULL;
    for (; *s; ++s) {
        if (*s == (char)c)
            last = s;
    }
    return (c == 0) ? s : last;
}
#define memchr prpl_url_memchr
#define strrchr prpl_url_strrchr
#endif

static int prpl_hex_nibble(char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

static void prpl_pct_decode_query(const char *s, size_t len, prpl_sbuf_t *out) {
    for (size_t i = 0u; i < len;) {
        if (s[i] == '+') {
            sb_append_n(out, " ", 1u);
            ++i;
        } else if (s[i] == '%' && i + 2u < len) {
            int hi = prpl_hex_nibble(s[i + 1u]);
            int lo = prpl_hex_nibble(s[i + 2u]);
            if (hi >= 0 && lo >= 0) {
                char ch = (char)((hi << 4) | lo);
                sb_append_n(out, &ch, 1u);
                i += 3u;
                continue;
            }
            sb_append_n(out, s + i, 1u);
            ++i;
        } else {
            sb_append_n(out, s + i, 1u);
            ++i;
        }
    }
}

static void prpl_pct_encode(const char *s, prpl_sbuf_t *out) {
    static const char HEX[] = "0123456789ABCDEF";
    for (const unsigned char *p = (const unsigned char *)s; *p; ++p) {
        unsigned char b = *p;
        bool unreserved = (b >= 'A' && b <= 'Z') || (b >= 'a' && b <= 'z') ||
                          (b >= '0' && b <= '9') || b == '-' || b == '_' || b == '.' || b == '~';
        if (unreserved) {
            char c = (char)b;
            sb_append_n(out, &c, 1u);
        } else {
            char enc[3] = {'%', HEX[b >> 4], HEX[b & 0x0Fu]};
            sb_append_n(out, enc, 3u);
        }
    }
}

static bool prpl_parse_u16_span(const char *s, size_t len, int64_t *out) {
    if (!len || len > 5u)
        return false;
    int64_t v = 0;
    for (size_t i = 0u; i < len; ++i) {
        if (s[i] < '0' || s[i] > '9')
            return false;
        v = v * 10 + (s[i] - '0');
    }
    if (v > 65535)
        return false;
    *out = v;
    return true;
}

static bool prpl_url_split_hostport(const char *hp, size_t hplen, prpl_sbuf_t *host,
                                    int64_t *port) {
    *port = 0;
    if (!hplen)
        return false;
    if (hp[0] == '[') {
        const char *close = memchr(hp + 1, ']', hplen - 1u);
        if (!close)
            return false;
        sb_append_n(host, hp + 1, (size_t)(close - (hp + 1)));
        size_t rem = hplen - (size_t)(close - hp) - 1u;
        if (rem == 0u)
            return true;
        return close[1] == ':' && prpl_parse_u16_span(close + 2, rem - 1u, port);
    }
    const char *colon = NULL;
    for (size_t i = hplen; i > 0u; --i) {
        if (hp[i - 1u] == ':') {
            colon = hp + i - 1u;
            break;
        }
    }
    if (colon) {
        sb_append_n(host, hp, (size_t)(colon - hp));
        return prpl_parse_u16_span(colon + 1, hplen - (size_t)(colon - hp) - 1u, port);
    }
    sb_append_n(host, hp, hplen);
    return true;
}

static prpl_val_t prpl_http_util_err(void) {
    return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
}

static const char *prpl_find_last_char(const char *start, const char *end, char ch) {
    for (const char *p = end; p > start; --p) {
        if (p[-1] == ch)
            return p - 1;
    }
    return NULL;
}

static void prpl_url_parse_userinfo(const char *start, const char *at, prpl_sbuf_t *user,
                                    prpl_sbuf_t *pass) {
    const char *ucol = memchr(start, ':', (size_t)(at - start));
    if (ucol) {
        sb_append_n(user, start, (size_t)(ucol - start));
        sb_append_n(pass, ucol + 1, (size_t)(at - (ucol + 1)));
    } else {
        sb_append_n(user, start, (size_t)(at - start));
    }
}

static const char *prpl_sb_or(const prpl_sbuf_t *sb, const char *def) {
    return sb->data ? sb->data : def;
}

static prpl_val_t prpl_url_build_rec(const prpl_sbuf_t *scheme, const prpl_sbuf_t *user,
                                     const prpl_sbuf_t *pass, const prpl_sbuf_t *host, int64_t port,
                                     const prpl_sbuf_t *path, const prpl_sbuf_t *query,
                                     const prpl_sbuf_t *frag) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "scheme", pv_text(prpl_sb_or(scheme, "")));
    pv_rec_set_mut(rec.as.rec, "username", pv_text(prpl_sb_or(user, "")));
    pv_rec_set_mut(rec.as.rec, "password", pv_text(prpl_sb_or(pass, "")));
    pv_rec_set_mut(rec.as.rec, "host", pv_text(prpl_sb_or(host, "")));
    pv_rec_set_mut(rec.as.rec, "port", pv_int(port));
    pv_rec_set_mut(rec.as.rec, "path", pv_text(prpl_sb_or(path, "/")));
    pv_rec_set_mut(rec.as.rec, "query", pv_text(prpl_sb_or(query, "")));
    pv_rec_set_mut(rec.as.rec, "fragment", pv_text(prpl_sb_or(frag, "")));
    return rec;
}

static void prpl_url_lower_scheme(const char *raw, const char *sep, prpl_sbuf_t *scheme) {
    for (const char *p = raw; p < sep; ++p) {
        char c = (*p >= 'A' && *p <= 'Z') ? (char)(*p - 'A' + 'a') : *p;
        sb_append_n(scheme, &c, 1u);
    }
}

static bool prpl_url_is_alpha(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
}

static bool prpl_url_is_scheme_cont(unsigned char c) {
    return prpl_url_is_alpha(c) || (c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.';
}

static bool prpl_url_scheme_ok(const char *raw, const char *sep) {
    if (sep <= raw || !prpl_url_is_alpha((unsigned char)raw[0]))
        return false;
    for (const char *p = raw + 1; p < sep; ++p) {
        if (!prpl_url_is_scheme_cont((unsigned char)*p))
            return false;
    }
    return true;
}

static prpl_val_t prpl_http_url_parse(const char *raw) {
    const char *sep = strstr(raw, "://");
    if (!sep || !prpl_url_scheme_ok(raw, sep))
        return prpl_http_util_err();
    prpl_sbuf_t scheme = {0}, user = {0}, pass = {0}, host = {0}, path = {0}, query = {0},
                frag = {0};
    prpl_url_lower_scheme(raw, sep, &scheme);
    const char *rest = sep + 3;
    const char *hash = strchr(rest, '#');
    const char *end_frag = hash ? hash : rest + strlen(rest);
    const char *qmark = memchr(rest, '?', (size_t)(end_frag - rest));
    const char *end_q = qmark ? qmark : end_frag;
    const char *slash = memchr(rest, '/', (size_t)(end_q - rest));
    const char *end_auth = slash ? slash : end_q;
    const char *at = prpl_find_last_char(rest, end_auth, '@');
    if (at)
        prpl_url_parse_userinfo(rest, at, &user, &pass);
    const char *hp = at ? at + 1 : rest;
    int64_t port = 0;
    if (!prpl_url_split_hostport(hp, (size_t)(end_auth - hp), &host, &port))
        return prpl_http_util_err();
    sb_append_n(&path, slash ? slash : "/", slash ? (size_t)(end_q - slash) : 1u);
    if (qmark)
        sb_append_n(&query, qmark + 1, (size_t)(end_frag - (qmark + 1)));
    if (hash)
        sb_append(&frag, hash + 1);
    return prpl_url_build_rec(&scheme, &user, &pass, &host, port, &path, &query, &frag);
}

static const char *prpl_rec_str_or(prpl_val_t rec, const char *key, const char *def) {
    prpl_val_t v = pv_rec_get_field(rec, key);
    return (v.tag == PV_TEXT && v.as.s && v.as.s[0]) ? v.as.s : def;
}

static prpl_val_t prpl_http_url_format(prpl_val_t parts) {
    if (parts.tag != PV_REC || !parts.as.rec)
        return pv_text("");
    prpl_sbuf_t out = {0};
    sb_append(&out, prpl_rec_str_or(parts, "scheme", "http"));
    sb_append(&out, "://");
    const char *user = prpl_rec_str_or(parts, "username", "");
    const char *pass = prpl_rec_str_or(parts, "password", "");
    if (user[0]) {
        sb_append(&out, user);
        if (pass[0]) {
            sb_append_n(&out, ":", 1u);
            sb_append(&out, pass);
        }
        sb_append_n(&out, "@", 1u);
    }
    const char *host = prpl_rec_str_or(parts, "host", "");
    if (strchr(host, ':') && host[0] != '[') {
        sb_append_n(&out, "[", 1u);
        sb_append(&out, host);
        sb_append_n(&out, "]", 1u);
    } else {
        sb_append(&out, host);
    }
    prpl_val_t pv = pv_rec_get_field(parts, "port");
    if (pv.tag == PV_INT && pv.as.i > 0) {
        char pbuf[24];
        snprintf(pbuf, sizeof(pbuf), ":%" PRId64, pv.as.i);
        sb_append(&out, pbuf);
    }
    const char *path = prpl_rec_str_or(parts, "path", "/");
    if (path[0] != '/')
        sb_append_n(&out, "/", 1u);
    sb_append(&out, path);
    const char *query = prpl_rec_str_or(parts, "query", "");
    if (query[0]) {
        sb_append_n(&out, "?", 1u);
        sb_append(&out, query);
    }
    const char *frag = prpl_rec_str_or(parts, "fragment", "");
    if (frag[0]) {
        sb_append_n(&out, "#", 1u);
        sb_append(&out, frag);
    }
    return pv_text(out.data ? out.data : "");
}

static prpl_val_t prpl_url_merge_path(prpl_val_t b, const char *rpath) {
    prpl_sbuf_t merged = {0};
    if (rpath && rpath[0] == '/') {
        sb_append(&merged, rpath);
    } else {
        const char *bp = prpl_rec_str_or(b, "path", "/");
        const char *last = strrchr(bp, '/');
        if (last)
            sb_append_n(&merged, bp, (size_t)(last - bp) + 1u);
        else
            sb_append_n(&merged, "/", 1u);
        sb_append(&merged, rpath ? rpath : "");
    }
    return prpl_path_normalize(merged.data ? merged.data : "/");
}

static prpl_val_t prpl_http_url_resolve(const char *base, const char *rel) {
    if (strstr(rel, "://")) {
        prpl_val_t p = prpl_http_url_parse(rel);
        return p.tag == PV_ERR ? p : prpl_http_url_format(p);
    }
    prpl_val_t b = prpl_http_url_parse(base);
    if (b.tag == PV_ERR)
        return b;
    if (rel[0] == '/' && rel[1] == '/') {
        prpl_sbuf_t full = {0};
        sb_append(&full, prpl_rec_str_or(b, "scheme", "http"));
        sb_append(&full, ":");
        sb_append(&full, rel);
        prpl_val_t p = prpl_http_url_parse(full.data);
        return p.tag == PV_ERR ? p : prpl_http_url_format(p);
    }
    if (rel[0] == '#') {
        pv_rec_set_mut(b.as.rec, "fragment", pv_text(prpl_rt_strdup(rel + 1)));
        return prpl_http_url_format(b);
    }
    const char *hash = strchr(rel, '#');
    const char *end_f = hash ? hash : rel + strlen(rel);
    const char *q = memchr(rel, '?', (size_t)(end_f - rel));
    const char *end_q = q ? q : end_f;
    prpl_sbuf_t rpath = {0}, rq = {0}, rf = {0};
    sb_append_n(&rpath, rel, (size_t)(end_q - rel));
    if (q)
        sb_append_n(&rq, q + 1, (size_t)(end_f - (q + 1)));
    if (hash)
        sb_append(&rf, hash + 1);
    if (rel[0] != '?')
        pv_rec_set_mut(b.as.rec, "path", prpl_url_merge_path(b, rpath.data));
    pv_rec_set_mut(b.as.rec, "query", pv_text(rq.data ? rq.data : ""));
    pv_rec_set_mut(b.as.rec, "fragment", pv_text(rf.data ? rf.data : ""));
    return prpl_http_url_format(b);
}

static prpl_val_t prpl_http_query_parse(const char *qs) {
    prpl_val_t rec = pv_rec_new();
    if (qs[0] == '?')
        ++qs;
    const char *p = qs;
    while (*p) {
        const char *amp = strchr(p, '&');
        size_t plen = amp ? (size_t)(amp - p) : strlen(p);
        if (plen > 0u) {
            const char *eq = memchr(p, '=', plen);
            prpl_sbuf_t k = {0}, v = {0};
            if (eq) {
                prpl_pct_decode_query(p, (size_t)(eq - p), &k);
                prpl_pct_decode_query(eq + 1, plen - (size_t)(eq - p) - 1u, &v);
            } else {
                prpl_pct_decode_query(p, plen, &k);
            }
            pv_rec_set_mut(rec.as.rec, k.data ? k.data : "", pv_text(v.data ? v.data : ""));
        }
        p = amp ? amp + 1 : p + plen;
    }
    return rec;
}

static prpl_val_t prpl_http_query_stringify(prpl_val_t params) {
    if (params.tag != PV_REC || !params.as.rec)
        return pv_text("");
    prpl_sbuf_t out = {0};
    for (int64_t i = 0; i < params.as.rec->len; ++i) {
        if (i > 0)
            sb_append_n(&out, "&", 1u);
        prpl_pct_encode(params.as.rec->entries[i].key, &out);
        sb_append_n(&out, "=", 1u);
        prpl_pct_encode(pv_to_str(params.as.rec->entries[i].val), &out);
    }
    return pv_text(out.data ? out.data : "");
}

static void prpl_cookie_insert_pair(prpl_vrec_t *rec, const char *p, size_t plen) {
    const char *eq = memchr(p, '=', plen);
    if (!eq || eq == p)
        return;
    size_t kl = (size_t)(eq - p);
    while (kl > 0u && (p[kl - 1u] == ' ' || p[kl - 1u] == '\t'))
        --kl;
    const char *vs = eq + 1;
    size_t vl = plen - (size_t)(eq - p) - 1u;
    while (vl > 0u && (*vs == ' ' || *vs == '\t')) {
        ++vs;
        --vl;
    }
    while (vl > 0u && (vs[vl - 1u] == ' ' || vs[vl - 1u] == '\t'))
        --vl;
    prpl_sbuf_t kb = {0}, vb = {0};
    sb_append_n(&kb, p, kl);
    sb_append_n(&vb, vs, vl);
    if (kb.len)
        pv_rec_set_mut(rec, kb.data, pv_text(vb.data ? vb.data : ""));
}

static prpl_val_t prpl_http_parse_cookies(const char *hdr) {
    prpl_val_t rec = pv_rec_new();
    const char *p = hdr;
    while (*p) {
        while (*p == ' ' || *p == '\t' || *p == ';')
            ++p;
        if (!*p)
            break;
        const char *semi = strchr(p, ';');
        size_t plen = semi ? (size_t)(semi - p) : strlen(p);
        prpl_cookie_insert_pair(rec.as.rec, p, plen);
        p = semi ? semi + 1 : p + plen;
    }
    return rec;
}

static bool prpl_http_field_ctl_bad(prpl_val_t v, bool reject_semi) {
    const char *s = pv_to_str(v);
    size_t len = (v.tag == PV_TEXT && v.as.s) ? pv_text_bytes(v) : strlen(s);
    for (size_t i = 0u; i < len; ++i) {
        unsigned char c = (unsigned char)s[i];
        if (c == '\0' || c == '\r' || c == '\n' || c == 0x7Fu)
            return true;
        if (reject_semi && (c < 0x20u || c == ';'))
            return true;
        if (!reject_semi && c < 0x20u && c != '\t')
            return true;
    }
    return false;
}

static bool prpl_cookie_name_ok(prpl_val_t v) {
    const char *s = pv_to_str(v);
    size_t len = (v.tag == PV_TEXT && v.as.s) ? pv_text_bytes(v) : strlen(s);
    if (len == 0u)
        return false;
    for (size_t i = 0u; i < len; ++i) {
        unsigned char c = (unsigned char)s[i];
        if (c <= 0x20u || c >= 0x7Fu || c == ';' || c == '=')
            return false;
    }
    return true;
}

static bool prpl_cookie_append_opt(prpl_sbuf_t *out, prpl_val_t o, const char *key,
                                   const char *prefix) {
    prpl_val_t v = pv_rec_get_field(o, key);
    if (v.tag != PV_TEXT || !v.as.s || !v.as.s[0])
        return true;
    if (prpl_http_field_ctl_bad(v, true))
        return false;
    sb_append(out, prefix);
    sb_append(out, v.as.s);
    return true;
}

static bool prpl_cookie_append_attrs(prpl_sbuf_t *out, prpl_val_t o) {
    if (!prpl_cookie_append_opt(out, o, "path", "; Path=") ||
        !prpl_cookie_append_opt(out, o, "domain", "; Domain="))
        return false;
    prpl_val_t ma = pv_rec_get_field(o, "max_age");
    if (ma.tag == PV_INT) {
        char b[32];
        snprintf(b, sizeof(b), "; Max-Age=%" PRId64, ma.as.i);
        sb_append(out, b);
    }
    if (pv_truthy(pv_rec_get_field(o, "http_only")))
        sb_append(out, "; HttpOnly");
    if (pv_truthy(pv_rec_get_field(o, "secure")))
        sb_append(out, "; Secure");
    return prpl_cookie_append_opt(out, o, "same_site", "; SameSite=");
}

static prpl_val_t prpl_http_set_cookie(int argc, const prpl_val_t *argv) {
    if (argc < 1 || !prpl_cookie_name_ok(argv[0]))
        return prpl_http_util_err();
    if (argc >= 2 && prpl_http_field_ctl_bad(argv[1], true))
        return prpl_http_util_err();
    prpl_sbuf_t out = {0};
    sb_append(&out, pv_to_str(argv[0]));
    sb_append_n(&out, "=", 1u);
    sb_append(&out, argc >= 2 ? pv_to_str(argv[1]) : "");
    if (argc >= 3 && argv[2].tag == PV_REC && argv[2].as.rec &&
        !prpl_cookie_append_attrs(&out, argv[2]))
        return prpl_http_util_err();
    return pv_text(out.data ? out.data : "");
}

static bool prpl_cors_opt_str(prpl_val_t o, const char *key, const char *def, const char **out) {
    *out = def;
    if (o.tag != PV_REC || !o.as.rec)
        return true;
    prpl_val_t v = pv_rec_get_field(o, key);
    if (v.tag != PV_TEXT || !v.as.s || !v.as.s[0])
        return true;
    if (prpl_http_field_ctl_bad(v, false))
        return false;
    *out = v.as.s;
    return true;
}

static prpl_val_t prpl_http_cors_headers(int argc, const prpl_val_t *argv) {
    prpl_val_t o = (argc >= 1 && argv[0].tag == PV_REC) ? argv[0] : pv_null();
    const char *origin = "*";
    const char *methods = "GET, POST, PUT, PATCH, DELETE, OPTIONS";
    const char *headers = "Content-Type, Authorization";
    if (!prpl_cors_opt_str(o, "origin", "*", &origin) ||
        !prpl_cors_opt_str(o, "methods", methods, &methods) ||
        !prpl_cors_opt_str(o, "headers", headers, &headers))
        return prpl_http_util_err();
    bool creds = o.tag == PV_REC && pv_truthy(pv_rec_get_field(o, "credentials"));
    if (creds && strcmp(origin, "*") == 0)
        return prpl_http_util_err();
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "Access-Control-Allow-Origin", pv_text(prpl_rt_strdup(origin)));
    pv_rec_set_mut(rec.as.rec, "Access-Control-Allow-Methods", pv_text(prpl_rt_strdup(methods)));
    pv_rec_set_mut(rec.as.rec, "Access-Control-Allow-Headers", pv_text(prpl_rt_strdup(headers)));
    if (creds)
        pv_rec_set_mut(rec.as.rec, "Access-Control-Allow-Credentials", pv_text("true"));
    return rec;
}

static uint32_t prpl_rotl32(uint32_t x, unsigned n) { return (x << n) | (x >> (32u - n)); }

static void prpl_sha1_block(uint32_t h[5], const uint8_t blk[64]) {
    uint32_t w[80];
    for (int i = 0; i < 16; ++i)
        w[i] = ((uint32_t)blk[4 * i] << 24) | ((uint32_t)blk[4 * i + 1] << 16) |
               ((uint32_t)blk[4 * i + 2] << 8) | blk[4 * i + 3];
    for (int i = 16; i < 80; ++i)
        w[i] = prpl_rotl32(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1u);
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
    for (int i = 0; i < 80; ++i) {
        uint32_t f, k;
        if (i < 20) {
            f = (b & c) | ((~b) & d);
            k = 0x5A827999u;
        } else if (i < 40) {
            f = b ^ c ^ d;
            k = 0x6ED9EBA1u;
        } else if (i < 60) {
            f = (b & c) | (b & d) | (c & d);
            k = 0x8F1BBCDCu;
        } else {
            f = b ^ c ^ d;
            k = 0xCA62C1D6u;
        }
        uint32_t tmp = prpl_rotl32(a, 5u) + f + e + k + w[i];
        e = d;
        d = c;
        c = prpl_rotl32(b, 30u);
        b = a;
        a = tmp;
    }
    h[0] += a;
    h[1] += b;
    h[2] += c;
    h[3] += d;
    h[4] += e;
}

static void prpl_b64_encode_20(const uint8_t dig[20], char out[29]) {
    static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t w = 0u;
    for (size_t i = 0u; i < 20u; i += 3u) {
        uint32_t n = ((uint32_t)dig[i] << 16) | (i + 1u < 20u ? ((uint32_t)dig[i + 1u] << 8) : 0u) |
                     (i + 2u < 20u ? dig[i + 2u] : 0u);
        out[w++] = B64[(n >> 18) & 63u];
        out[w++] = B64[(n >> 12) & 63u];
        out[w++] = (i + 1u < 20u) ? B64[(n >> 6) & 63u] : '=';
        out[w++] = (i + 2u < 20u) ? B64[n & 63u] : '=';
    }
    out[w] = '\0';
}

static prpl_val_t prpl_http_ws_accept_key(const char *key) {
    while (*key == ' ' || *key == '\t')
        ++key;
    size_t klen = strlen(key);
    while (klen > 0u && (key[klen - 1u] == ' ' || key[klen - 1u] == '\t' ||
                         key[klen - 1u] == '\r' || key[klen - 1u] == '\n'))
        --klen;
    static const char GUID[] = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    size_t glen = sizeof(GUID) - 1u, mlen = klen + glen;
    size_t padded = ((mlen + 9u + 63u) / 64u) * 64u;
    uint8_t *buf = (uint8_t *)calloc(1u, padded);
    if (!buf)
        return pv_text("");
    memcpy(buf, key, klen);
    memcpy(buf + klen, GUID, glen);
    buf[mlen] = 0x80u;
    uint64_t bits = (uint64_t)mlen * 8u;
    for (int i = 0; i < 8; ++i)
        buf[padded - 1u - (size_t)i] = (uint8_t)(bits >> (8 * i));
    uint32_t h[5] = {0x67452301u, 0xEFCDAB89u, 0x98BADCFEu, 0x10325476u, 0xC3D2E1F0u};
    for (size_t off = 0u; off < padded; off += 64u)
        prpl_sha1_block(h, buf + off);
    free(buf);
    uint8_t dig[20];
    for (int i = 0; i < 5; ++i) {
        dig[4 * i] = (uint8_t)(h[i] >> 24);
        dig[4 * i + 1] = (uint8_t)(h[i] >> 16);
        dig[4 * i + 2] = (uint8_t)(h[i] >> 8);
        dig[4 * i + 3] = (uint8_t)(h[i] & 0xFFu);
    }
    char out[29];
    prpl_b64_encode_20(dig, out);
    return pv_text(prpl_rt_strdup(out));
}

static void prpl_ws_random_mask(uint8_t key[4]) {
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    ssize_t got = syscall(SYS_getrandom, key, 4u, 0u);
    if (got == 4)
        return;
#endif
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    int fd = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
    if (fd >= 0) {
        ssize_t n = read(fd, key, 4u);
        close(fd);
        if (n == 4)
            return;
    }
#endif
    static uint32_t fallback_state = 0x9E3779B9u;
    fallback_state ^= fallback_state << 13;
    fallback_state ^= fallback_state >> 17;
    fallback_state ^= fallback_state << 5;
    key[0] = (uint8_t)(fallback_state & 0xFFu);
    key[1] = (uint8_t)((fallback_state >> 8) & 0xFFu);
    key[2] = (uint8_t)((fallback_state >> 16) & 0xFFu);
    key[3] = (uint8_t)((fallback_state >> 24) & 0xFFu);
}

static prpl_val_t prpl_http_ws_frame_encode(int argc, const prpl_val_t *argv) {
    uint8_t op = (argc >= 1 && argv[0].tag == PV_INT) ? (uint8_t)(argv[0].as.i & 0x0F) : 1u;
    const char *payload = argc >= 2 ? pv_to_str(argv[1]) : "";
    bool masked = (argc >= 3 && argv[2].tag == PV_BOOL && argv[2].as.b);
    size_t plen = strlen(payload);
    prpl_val_t list = pv_list_new();
    pv_list_push_mut(list.as.list, pv_int((int64_t)(0x80u | op)));
    uint8_t mbit = masked ? 0x80u : 0u;
    if (plen < 126u) {
        pv_list_push_mut(list.as.list, pv_int((int64_t)(mbit | (uint8_t)plen)));
    } else if (plen <= 65535u) {
        pv_list_push_mut(list.as.list, pv_int((int64_t)(mbit | 126u)));
        pv_list_push_mut(list.as.list, pv_int((int64_t)((plen >> 8) & 0xFFu)));
        pv_list_push_mut(list.as.list, pv_int((int64_t)(plen & 0xFFu)));
    } else {
        pv_list_push_mut(list.as.list, pv_int((int64_t)(mbit | 127u)));
        for (int s = 56; s >= 0; s -= 8)
            pv_list_push_mut(list.as.list, pv_int((int64_t)(((uint64_t)plen >> s) & 0xFFu)));
    }
    if (masked) {
        uint8_t key[4];
        prpl_ws_random_mask(key);
        for (int i = 0; i < 4; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)key[i]));
        for (size_t i = 0u; i < plen; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)(((uint8_t)payload[i]) ^ key[i & 3u])));
    } else {
        for (size_t i = 0u; i < plen; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)(uint8_t)payload[i]));
    }
    return list;
}

static bool prpl_ws_byte(const prpl_vlist_t *xs, int64_t idx, uint8_t *out) {
    prpl_val_t v = pv_at(xs, idx);
    if (v.tag != PV_INT || v.as.i < 0 || v.as.i > 255)
        return false;
    *out = (uint8_t)v.as.i;
    return true;
}

static bool prpl_ws_read_len(const prpl_vlist_t *xs, int64_t *pos, int64_t *plen) {
    if (*plen == 126) {
        uint8_t hi = 0, lo = 0;
        if (xs->len < *pos + 2 || !prpl_ws_byte(xs, *pos, &hi) || !prpl_ws_byte(xs, *pos + 1, &lo))
            return false;
        *plen = ((int64_t)hi << 8) | lo;
        *pos += 2;
        return true;
    }
    if (*plen == 127) {
        if (xs->len < *pos + 8)
            return false;
        int64_t acc = 0;
        for (int i = 0; i < 8; ++i) {
            uint8_t b = 0;
            if (!prpl_ws_byte(xs, *pos + i, &b))
                return false;
            acc = (acc << 8) | b;
        }
        *plen = acc;
        *pos += 8;
    }
    return true;
}

static bool prpl_ws_read_mask(const prpl_vlist_t *xs, int64_t *pos, uint8_t mask[4]) {
    if (xs->len < *pos + 4)
        return false;
    for (int i = 0; i < 4; ++i) {
        if (!prpl_ws_byte(xs, *pos + i, &mask[i]))
            return false;
    }
    *pos += 4;
    return true;
}

static prpl_val_t prpl_http_ws_frame_decode(prpl_val_t arg) {
    if (arg.tag != PV_LIST || !arg.as.list || arg.as.list->len < 2)
        return prpl_http_util_err();
    const prpl_vlist_t *xs = arg.as.list;
    uint8_t b0 = 0, b1 = 0, mask[4] = {0, 0, 0, 0};
    if (!prpl_ws_byte(xs, 0, &b0) || !prpl_ws_byte(xs, 1, &b1))
        return prpl_http_util_err();
    int64_t pos = 2, plen = (int64_t)(b1 & 0x7Fu);
    bool masked = (b1 & 0x80u) != 0u;
    if (!prpl_ws_read_len(xs, &pos, &plen) || (masked && !prpl_ws_read_mask(xs, &pos, mask)))
        return prpl_http_util_err();
    if (plen < 0 || pos + plen > xs->len)
        return prpl_http_util_err();
    prpl_sbuf_t payload = {0};
    for (int64_t i = 0; i < plen; ++i) {
        uint8_t b = 0;
        if (!prpl_ws_byte(xs, pos + i, &b))
            return prpl_http_util_err();
        char ch = (char)(masked ? (b ^ mask[i & 3]) : b);
        sb_append_n(&payload, &ch, 1u);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "fin", pv_bool((b0 & 0x80u) != 0u));
    pv_rec_set_mut(rec.as.rec, "opcode", pv_int((int64_t)(b0 & 0x0Fu)));
    pv_rec_set_mut(rec.as.rec, "masked", pv_bool(masked));
    pv_rec_set_mut(rec.as.rec, "payload", pv_text(payload.data ? payload.data : ""));
    pv_rec_set_mut(rec.as.rec, "consumed", pv_int(pos + plen));
    return rec;
}

static prpl_val_t pv_std_http_ws_dispatch(const char *method, int argc, const prpl_val_t *argv,
                                          bool *handled) {
    *handled = true;
    if (!strcmp(method, "parse_cookies") && argc >= 1)
        return prpl_http_parse_cookies(pv_to_str(argv[0]));
    if (!strcmp(method, "set_cookie"))
        return prpl_http_set_cookie(argc, argv);
    if (!strcmp(method, "cors_headers"))
        return prpl_http_cors_headers(argc, argv);
    if (!strcmp(method, "ws_accept_key") && argc >= 1)
        return prpl_http_ws_accept_key(pv_to_str(argv[0]));
    if (!strcmp(method, "ws_frame_encode"))
        return prpl_http_ws_frame_encode(argc, argv);
    if (!strcmp(method, "ws_frame_decode") && argc >= 1)
        return prpl_http_ws_frame_decode(argv[0]);
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_http_url_ws(const char *method, int argc, const prpl_val_t *argv,
                                     bool *handled) {
    *handled = true;
    if (!strcmp(method, "url_parse") && argc >= 1)
        return prpl_http_url_parse(pv_to_str(argv[0]));
    if (!strcmp(method, "url_format") && argc >= 1)
        return prpl_http_url_format(argv[0]);
    if (!strcmp(method, "url_resolve") && argc >= 2)
        return prpl_http_url_resolve(pv_to_str(argv[0]), pv_to_str(argv[1]));
    if (!strcmp(method, "query_parse") && argc >= 1)
        return prpl_http_query_parse(pv_to_str(argv[0]));
    if (!strcmp(method, "query_stringify") && argc >= 1)
        return prpl_http_query_stringify(argv[0]);
    if (!strcmp(method, "url_decode") && argc >= 1) {
        const char *s = pv_to_str(argv[0]);
        prpl_sbuf_t out = {0};
        prpl_pct_decode_query(s, strlen(s), &out);
        return pv_text(out.data ? out.data : "");
    }
    return pv_std_http_ws_dispatch(method, argc, argv, handled);
}
#ifdef __wasm__
#undef memchr
#undef strrchr
#endif
