/* Pure-MIT ISO C11 std/db native-socket PostgreSQL v3 (Simple + Extended Query)
 * and Redis RESP2 client. Zero external C DB library dependencies. */

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)

typedef struct {
    char user[128];
    char pass[128];
    char host[256];
    char port[16];
    char database[128];
} prpl_pg_dsn;

static void prpl_copy_slice(char *dst, size_t cap, const char *src, size_t len) {
    if (len > 0u && len < cap) {
        memcpy(dst, src, len);
        dst[len] = '\0';
    }
}

static bool prpl_pg_parse_dsn(const char *raw, prpl_pg_dsn *out) {
    memset(out, 0, sizeof(*out));
    const char *p = strncmp(raw, "postgres://", 11) == 0
                        ? raw + 11
                        : (strncmp(raw, "postgresql://", 13) == 0 ? raw + 13 : NULL);
    if (!p)
        return false;
    snprintf(out->user, sizeof(out->user), "postgres");
    snprintf(out->host, sizeof(out->host), "127.0.0.1");
    snprintf(out->port, sizeof(out->port), "5432");
    snprintf(out->database, sizeof(out->database), "postgres");
    const char *at = strchr(p, '@');
    if (at) {
        const char *col = memchr(p, ':', (size_t)(at - p));
        prpl_copy_slice(out->user, sizeof(out->user), p,
                        col ? (size_t)(col - p) : (size_t)(at - p));
        if (col)
            prpl_copy_slice(out->pass, sizeof(out->pass), col + 1, (size_t)(at - (col + 1)));
        p = at + 1;
    }
    const char *slash = strchr(p, '/');
    const char *hp_end = slash ? slash : p + strlen(p);
    const char *col = memchr(p, ':', (size_t)(hp_end - p));
    prpl_copy_slice(out->host, sizeof(out->host), p,
                    col ? (size_t)(col - p) : (size_t)(hp_end - p));
    if (col)
        prpl_copy_slice(out->port, sizeof(out->port), col + 1, (size_t)(hp_end - (col + 1)));
    if (slash && slash[1]) {
        const char *q = strchr(slash + 1, '?');
        prpl_copy_slice(out->database, sizeof(out->database), slash + 1,
                        q ? (size_t)(q - (slash + 1)) : strlen(slash + 1));
    }
    return true;
}

static int prpl_db_connect_tcp(const char *host, const char *port) {
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return -1;
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (s < 0)
            continue;
        if (connect(s, it->ai_addr, it->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (fd >= 0) {
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        struct timeval tv = {.tv_sec = 5, .tv_usec = 0};
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    }
    return fd;
}

static bool prpl_db_recv_exact(int fd, uint8_t *buf, size_t n) {
    size_t got = 0;
    while (got < n) {
        ssize_t r = recv(fd, buf + got, n - got, 0);
        if (r < 0 && errno == EINTR)
            continue;
        if (r <= 0)
            return false;
        got += (size_t)r;
    }
    return true;
}

static bool prpl_db_send_all(int fd, const uint8_t *buf, size_t n) {
    size_t sent = 0;
#ifdef MSG_NOSIGNAL
    const int flags = MSG_NOSIGNAL;
#else
    const int flags = 0;
#endif
    while (sent < n) {
        ssize_t w = send(fd, buf + sent, n - sent, flags);
        if (w < 0 && errno == EINTR)
            continue;
        if (w <= 0)
            return false;
        sent += (size_t)w;
    }
    return true;
}

static void prpl_be32_put(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24);
    p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8);
    p[3] = (uint8_t)(v & 0xFFu);
}

static uint32_t prpl_be32_get(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}

static uint16_t prpl_be16_get(const uint8_t *p) { return (uint16_t)(((uint16_t)p[0] << 8) | p[1]); }

static bool prpl_pg_send_frame(int fd, uint8_t tag, const uint8_t *payload, size_t len) {
    uint8_t hdr[5];
    hdr[0] = tag;
    prpl_be32_put(hdr + 1, (uint32_t)(len + 4u));
    return prpl_db_send_all(fd, hdr, 5u) && (len == 0u || prpl_db_send_all(fd, payload, len));
}

static uint8_t *prpl_pg_read_frame(int fd, uint8_t *tag, size_t *out_len) {
    uint8_t hdr[5];
    if (!prpl_db_recv_exact(fd, hdr, 5u))
        return NULL;
    uint32_t len = prpl_be32_get(hdr + 1);
    if (len < 4u || len > 16u * 1024u * 1024u)
        return NULL;
    *tag = hdr[0];
    *out_len = (size_t)(len - 4u);
    uint8_t *body = (uint8_t *)malloc(*out_len + 1u);
    if (!body)
        return NULL;
    if (*out_len > 0u && !prpl_db_recv_exact(fd, body, *out_len)) {
        free(body);
        return NULL;
    }
    body[*out_len] = 0u;
    return body;
}

static char *prpl_pg_err_text(const uint8_t *body, size_t len) {
    size_t i = 0;
    while (i < len && body[i] != 0u) {
        uint8_t code = body[i++];
        size_t start = i;
        while (i < len && body[i] != 0u)
            i++;
        if (code == 'M') {
            char *s = (char *)prpl_rt_alloc(i - start + 1u);
            memcpy(s, body + start, i - start);
            s[i - start] = '\0';
            return s;
        }
        if (i < len)
            i++;
    }
    return prpl_rt_strdup("PostgreSQL error");
}

static void prpl_pg_b64_encode(const uint8_t *in, size_t len, char *out) {
    size_t j = 0u;
    for (size_t i = 0u; i < len; i += 3u) {
        uint32_t v = ((uint32_t)in[i] << 16) | (i + 1u < len ? ((uint32_t)in[i + 1u] << 8) : 0u) |
                     (i + 2u < len ? (uint32_t)in[i + 2u] : 0u);
        out[j++] = prpl_enc_b64_std[(v >> 18) & 63u];
        out[j++] = prpl_enc_b64_std[(v >> 12) & 63u];
        out[j++] = (i + 1u < len) ? prpl_enc_b64_std[(v >> 6) & 63u] : '=';
        out[j++] = (i + 2u < len) ? prpl_enc_b64_std[v & 63u] : '=';
    }
    out[j] = '\0';
}

static size_t prpl_pg_b64_decode(const char *s, size_t slen, uint8_t *out, size_t cap) {
    size_t o = 0u;
    while (slen > 0u && s[slen - 1u] == '=')
        slen--;
    for (size_t i = 0u; i + 1u < slen; i += 4u) {
        int v0 = pv_enc_b64_val((unsigned char)s[i], false);
        int v1 = pv_enc_b64_val((unsigned char)s[i + 1u], false);
        if (v0 < 0 || v1 < 0 || o >= cap)
            return 0u;
        out[o++] = (uint8_t)((v0 << 2) | (v1 >> 4));
        if (i + 2u < slen && o < cap) {
            int v2 = pv_enc_b64_val((unsigned char)s[i + 2u], false);
            if (v2 < 0)
                return 0u;
            out[o++] = (uint8_t)(((v1 & 15) << 4) | (v2 >> 2));
            if (i + 3u < slen && o < cap) {
                int v3 = pv_enc_b64_val((unsigned char)s[i + 3u], false);
                if (v3 < 0)
                    return 0u;
                out[o++] = (uint8_t)(((v2 & 3) << 6) | v3);
            }
        }
    }
    return o;
}

static void prpl_pg_pbkdf2_sha256(const uint8_t *pass, size_t plen, const uint8_t *salt,
                                  size_t slen, uint32_t iters, uint8_t out[32]) {
    uint8_t sb[160];
    if (slen > sizeof(sb) - 4u)
        slen = sizeof(sb) - 4u;
    memcpy(sb, salt, slen);
    sb[slen] = 0u;
    sb[slen + 1u] = 0u;
    sb[slen + 2u] = 0u;
    sb[slen + 3u] = 1u;
    uint8_t u[32];
    pv_hmac_sha256_raw(pass, plen, sb, slen + 4u, u);
    memcpy(out, u, 32u);
    for (uint32_t k = 1u; k < iters; k++) {
        pv_hmac_sha256_raw(pass, plen, u, 32u, u);
        for (size_t j = 0u; j < 32u; j++)
            out[j] ^= u[j];
    }
}

static bool prpl_pg_scram_parse(const char *sf, const char *c_nonce, char *r_full, size_t r_cap,
                                char *s_b64, size_t s_cap, uint32_t *iters_out) {
    const char *p = sf;
    while (*p) {
        const char *comma = strchr(p, ',');
        size_t flen = comma ? (size_t)(comma - p) : strlen(p);
        if (flen > 2u && p[1] == '=') {
            if (p[0] == 'r')
                prpl_copy_slice(r_full, r_cap, p + 2, flen - 2u);
            else if (p[0] == 's')
                prpl_copy_slice(s_b64, s_cap, p + 2, flen - 2u);
            else if (p[0] == 'i')
                *iters_out = (uint32_t)strtoul(p + 2, NULL, 10);
        }
        p = comma ? comma + 1 : p + flen;
    }
    return strncmp(r_full, c_nonce, strlen(c_nonce)) == 0 && s_b64[0] != '\0' && *iters_out > 0u;
}

static bool prpl_pg_scram_continue(int fd, const char *pass, const char *c_nonce,
                                   const char *c_bare, const char *sf, char *expected_v,
                                   size_t exp_cap) {
    char r_full[256] = {0};
    char s_b64[128] = {0};
    uint32_t iters = 0u;
    if (!prpl_pg_scram_parse(sf, c_nonce, r_full, sizeof(r_full), s_b64, sizeof(s_b64), &iters))
        return false;
    uint8_t salt[128];
    size_t slen = prpl_pg_b64_decode(s_b64, strlen(s_b64), salt, sizeof(salt));
    if (slen == 0u)
        return false;
    uint8_t salted[32], ckey[32], skey[32], stored[32], csig[32], proof[32], ssig[32];
    prpl_pg_pbkdf2_sha256((const uint8_t *)pass, strlen(pass), salt, slen, iters, salted);
    pv_hmac_sha256_raw(salted, 32u, (const uint8_t *)"Client Key", 10u, ckey);
    pv_sha256_raw(ckey, 32u, stored);
    char no_proof[320], auth_msg[1024];
    snprintf(no_proof, sizeof(no_proof), "c=biws,r=%s", r_full);
    int am_len = snprintf(auth_msg, sizeof(auth_msg), "%s,%s,%s", c_bare, sf, no_proof);
    if (am_len <= 0 || (size_t)am_len >= sizeof(auth_msg))
        return false;
    pv_hmac_sha256_raw(stored, 32u, (const uint8_t *)auth_msg, (size_t)am_len, csig);
    for (size_t i = 0u; i < 32u; i++)
        proof[i] = (uint8_t)(ckey[i] ^ csig[i]);
    pv_hmac_sha256_raw(salted, 32u, (const uint8_t *)"Server Key", 10u, skey);
    pv_hmac_sha256_raw(skey, 32u, (const uint8_t *)auth_msg, (size_t)am_len, ssig);
    char proof_b64[64], ssig_b64[64], c_final[420];
    prpl_pg_b64_encode(proof, 32u, proof_b64);
    prpl_pg_b64_encode(ssig, 32u, ssig_b64);
    snprintf(expected_v, exp_cap, "v=%s", ssig_b64);
    int cf_len = snprintf(c_final, sizeof(c_final), "%s,p=%s", no_proof, proof_b64);
    return cf_len > 0 && prpl_pg_send_frame(fd, 'p', (const uint8_t *)c_final, (size_t)cf_len);
}

static bool prpl_pg_scram_init(int fd, char *scram_nonce, char *scram_bare, size_t bare_cap) {
    uint8_t rbytes[18];
    FILE *rf = fopen("/dev/urandom", "rb");
    if (!rf || fread(rbytes, 1u, sizeof(rbytes), rf) != sizeof(rbytes)) {
        if (rf)
            fclose(rf);
        return false;
    }
    fclose(rf);
    prpl_pg_b64_encode(rbytes, sizeof(rbytes), scram_nonce);
    snprintf(scram_bare, bare_cap, "n=,r=%s", scram_nonce);
    char cfirst[128];
    int cflen = snprintf(cfirst, sizeof(cfirst), "n,,%s", scram_bare);
    uint8_t init_msg[192];
    memcpy(init_msg, "SCRAM-SHA-256", 14u);
    prpl_be32_put(init_msg + 14u, (uint32_t)cflen);
    memcpy(init_msg + 18u, cfirst, (size_t)cflen);
    return prpl_pg_send_frame(fd, 'p', init_msg, 18u + (size_t)cflen);
}

static bool prpl_pg_auth_step(int fd, const prpl_pg_dsn *dsn, const uint8_t *body, size_t len,
                              char *nonce, char *bare, char *exp_v, const char **err_out) {
    uint32_t auth = prpl_be32_get(body);
    if (auth == 0u)
        return true;
    if (auth == 3u)
        return prpl_pg_send_frame(fd, 'p', (const uint8_t *)dsn->pass, strlen(dsn->pass) + 1u);
    if (auth == 10u)
        return prpl_pg_scram_init(fd, nonce, bare, 96u);
    if (auth == 11u) {
        if (prpl_pg_scram_continue(fd, dsn->pass, nonce, bare, (const char *)(body + 4), exp_v,
                                   96u))
            return true;
        *err_out = "PostgreSQL SCRAM-SHA-256 auth failed";
        return false;
    }
    if (auth == 12u) {
        if (len > 4u && strcmp((const char *)(body + 4), exp_v) == 0)
            return true;
        *err_out = "PostgreSQL SCRAM-SHA-256 server signature mismatch";
        return false;
    }
    *err_out = "unsupported PostgreSQL auth";
    return false;
}

static bool prpl_pg_handshake(int fd, const prpl_pg_dsn *dsn, const char **err_out) {
    uint8_t buf[600];
    size_t pos = 4u;
    prpl_be32_put(buf + pos, 196608u);
    pos += 4u;
    pos += (size_t)snprintf((char *)buf + pos, sizeof(buf) - pos, "user") + 1u;
    pos += (size_t)snprintf((char *)buf + pos, sizeof(buf) - pos, "%s", dsn->user) + 1u;
    pos += (size_t)snprintf((char *)buf + pos, sizeof(buf) - pos, "database") + 1u;
    pos += (size_t)snprintf((char *)buf + pos, sizeof(buf) - pos, "%s", dsn->database) + 1u;
    buf[pos++] = 0u;
    prpl_be32_put(buf, (uint32_t)pos);
    if (!prpl_db_send_all(fd, buf, pos))
        return false;
    char scram_nonce[64] = {0}, scram_bare[96] = {0}, scram_exp_v[96] = {0};
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(fd, &tag, &len);
        if (!body)
            return false;
        if (tag == 'R' && len >= 4u) {
            bool ok = prpl_pg_auth_step(fd, dsn, body, len, scram_nonce, scram_bare, scram_exp_v,
                                        err_out);
            free(body);
            if (!ok)
                return false;
        } else if (tag == 'Z') {
            free(body);
            return true;
        } else if (tag == 'E') {
            *err_out = prpl_pg_err_text(body, len);
            free(body);
            return false;
        } else {
            free(body);
        }
    }
}

static bool prpl_pg_send_extended(int fd, const char *sql, const prpl_vlist_t *params) {
    size_t slen = strlen(sql);
    uint8_t *pbuf = (uint8_t *)malloc(slen + 4u);
    if (!pbuf)
        return false;
    pbuf[0] = 0u;
    memcpy(pbuf + 1, sql, slen + 1u);
    pbuf[slen + 2u] = 0u;
    pbuf[slen + 3u] = 0u;
    bool ok = prpl_pg_send_frame(fd, 'P', pbuf, slen + 4u);
    free(pbuf);
    if (!ok)
        return false;
    int64_t np = params ? params->len : 0;
    size_t bcap = 64u + (size_t)np * 64u;
    for (int64_t i = 0; i < np; i++) {
        prpl_val_t v = pv_coll_item(params, i);
        if (v.tag != PV_NULL)
            bcap += strlen(pv_to_str(v)) + 8u;
    }
    uint8_t *bbuf = (uint8_t *)malloc(bcap);
    if (!bbuf)
        return false;
    size_t pos = 0u;
    bbuf[pos++] = 0u;
    bbuf[pos++] = 0u;
    bbuf[pos++] = 0u;
    bbuf[pos++] = 0u;
    bbuf[pos++] = (uint8_t)((np >> 8) & 0xFF);
    bbuf[pos++] = (uint8_t)(np & 0xFF);
    for (int64_t i = 0; i < np; i++) {
        prpl_val_t v = pv_coll_item(params, i);
        if (v.tag == PV_NULL) {
            prpl_be32_put(bbuf + pos, 0xFFFFFFFFu);
            pos += 4u;
        } else {
            const char *s = pv_to_str(v);
            size_t l = strlen(s);
            prpl_be32_put(bbuf + pos, (uint32_t)l);
            pos += 4u;
            memcpy(bbuf + pos, s, l);
            pos += l;
        }
    }
    bbuf[pos++] = 0u;
    bbuf[pos++] = 0u;
    ok = prpl_pg_send_frame(fd, 'B', bbuf, pos);
    free(bbuf);
    uint8_t desc[2] = {'P', 0};
    uint8_t exec[5] = {0, 0, 0, 0, 0};
    return ok && prpl_pg_send_frame(fd, 'D', desc, 2u) && prpl_pg_send_frame(fd, 'E', exec, 5u) &&
           prpl_pg_send_frame(fd, 'S', NULL, 0u);
}

static prpl_val_t prpl_pg_parse_row(const uint8_t *body, size_t len, const prpl_vlist_t *cols) {
    prpl_val_t rec = pv_rec_new();
    if (len < 2u)
        return rec;
    uint16_t count = prpl_be16_get(body);
    size_t i = 2u;
    for (uint16_t c = 0; c < count && i + 4u <= len; c++) {
        int32_t flen = (int32_t)prpl_be32_get(body + i);
        i += 4u;
        const char *cname = (cols && c < cols->len) ? pv_to_str(pv_coll_item(cols, c)) : "col";
        if (flen < 0) {
            pv_rec_set_mut(rec.as.rec, prpl_rt_strdup(cname), pv_null());
        } else {
            size_t n = (size_t)flen;
            if (n > len - i)
                n = len - i;
            char *s = (char *)prpl_rt_alloc(n + 1u);
            if (n > 0u)
                memcpy(s, body + i, n);
            s[n] = '\0';
            pv_rec_set_mut(rec.as.rec, prpl_rt_strdup(cname), pv_text(s));
            i += n;
        }
    }
    return rec;
}

static prpl_val_t prpl_pg_parse_cols(const uint8_t *body, size_t len) {
    prpl_val_t cols = pv_list_new();
    if (len < 2u)
        return cols;
    uint16_t count = prpl_be16_get(body);
    size_t i = 2u;
    for (uint16_t c = 0; c < count && i < len; c++) {
        size_t start = i;
        while (i < len && body[i] != 0u)
            i++;
        char *name = (char *)prpl_rt_alloc(i - start + 1u);
        memcpy(name, body + start, i - start);
        name[i - start] = '\0';
        pv_list_push_mut(cols.as.list, pv_text(name));
        i += 19u;
    }
    return cols;
}

static int64_t prpl_pg_cmd_count(const uint8_t *body) {
    const char *s = (const char *)body;
    const char *sp = strrchr(s, ' ');
    return sp ? strtoll(sp + 1, NULL, 10) : 0;
}

static pthread_mutex_t g_prpl_pg_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_prpl_pg_fd = -1;
static char g_prpl_pg_dsn[512] = {0};

static int prpl_pg_acquire(const char *dsn_raw, const prpl_pg_dsn *dsn, const char **err_out) {
    if (g_prpl_pg_fd >= 0 && strcmp(g_prpl_pg_dsn, dsn_raw) == 0)
        return g_prpl_pg_fd;
    if (g_prpl_pg_fd >= 0) {
        prpl_pg_send_frame(g_prpl_pg_fd, 'X', NULL, 0u);
        close(g_prpl_pg_fd);
        g_prpl_pg_fd = -1;
        g_prpl_pg_dsn[0] = '\0';
    }
    int fd = prpl_db_connect_tcp(dsn->host, dsn->port);
    if (fd < 0) {
        *err_out = PRPL_MSG_DB_CONNECT_FAILED;
        return -1;
    }
    if (!prpl_pg_handshake(fd, dsn, err_out)) {
        close(fd);
        return -1;
    }
    g_prpl_pg_fd = fd;
    snprintf(g_prpl_pg_dsn, sizeof(g_prpl_pg_dsn), "%s", dsn_raw);
    return fd;
}

static void prpl_pg_drop_cached(void) {
    if (g_prpl_pg_fd >= 0) {
        close(g_prpl_pg_fd);
        g_prpl_pg_fd = -1;
        g_prpl_pg_dsn[0] = '\0';
    }
}

static prpl_val_t prpl_pg_collect(int fd, bool want_rows, bool *conn_ok) {
    prpl_val_t cols = pv_list_new();
    prpl_val_t rows = pv_list_new();
    int64_t affected = 0;
    const char *err_msg = NULL;
    *conn_ok = false;
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(fd, &tag, &len);
        if (!body) {
            err_msg = "PostgreSQL connection closed";
            break;
        }
        if (tag == 'T')
            cols = prpl_pg_parse_cols(body, len);
        else if (tag == 'D')
            pv_list_push_mut(rows.as.list, prpl_pg_parse_row(body, len, cols.as.list));
        else if (tag == 'C')
            affected = prpl_pg_cmd_count(body);
        else if (tag == 'E')
            err_msg = prpl_pg_err_text(body, len);
        free(body);
        if (tag == 'Z') {
            *conn_ok = true;
            break;
        }
    }
    if (err_msg)
        return pv_err("DbError", err_msg);
    return want_rows ? rows : pv_int(affected);
}

static prpl_val_t prpl_pg_run(const char *dsn_raw, const char *sql, const prpl_vlist_t *params,
                              bool want_rows) {
    prpl_pg_dsn dsn;
    if (!prpl_pg_parse_dsn(dsn_raw, &dsn))
        return pv_err("DbError", PRPL_MSG_DB_DRIVER_UNAVAILABLE);
    pthread_mutex_lock(&g_prpl_pg_mu);
    for (int attempt = 0; attempt < 2; attempt++) {
        const char *err_msg = PRPL_MSG_DB_PROTOCOL_ERROR;
        int fd = prpl_pg_acquire(dsn_raw, &dsn, &err_msg);
        if (fd < 0) {
            pthread_mutex_unlock(&g_prpl_pg_mu);
            return pv_err("DbError", err_msg);
        }
        bool sent = params ? prpl_pg_send_extended(fd, sql, params)
                           : prpl_pg_send_frame(fd, 'Q', (const uint8_t *)sql, strlen(sql) + 1u);
        if (!sent) {
            prpl_pg_drop_cached();
            continue;
        }
        bool conn_ok = false;
        prpl_val_t res = prpl_pg_collect(fd, want_rows, &conn_ok);
        if (!conn_ok) {
            prpl_pg_drop_cached();
            if (attempt == 0)
                continue;
        }
        pthread_mutex_unlock(&g_prpl_pg_mu);
        return res;
    }
    pthread_mutex_unlock(&g_prpl_pg_mu);
    return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
}

static bool prpl_resp_read_line(int fd, char *buf, size_t cap) {
    size_t pos = 0;
    while (pos + 1u < cap) {
        char c = 0;
        ssize_t r = recv(fd, &c, 1u, 0);
        if (r < 0 && errno == EINTR)
            continue;
        if (r <= 0)
            return false;
        if (c == '\n') {
            if (pos > 0u && buf[pos - 1u] == '\r')
                pos--;
            buf[pos] = '\0';
            return true;
        }
        buf[pos++] = c;
    }
    buf[pos] = '\0';
    return true;
}

static prpl_val_t prpl_resp_decode(int fd) {
    char line[4096];
    if (!prpl_resp_read_line(fd, line, sizeof(line)))
        return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
    if (line[0] == '+')
        return pv_text(prpl_rt_strdup(line + 1));
    if (line[0] == '-')
        return pv_err("DbError", prpl_rt_strdup(line + 1));
    if (line[0] == ':')
        return pv_int(strtoll(line + 1, NULL, 10));
    if (line[0] == '$') {
        int64_t n = strtoll(line + 1, NULL, 10);
        if (n < 0)
            return pv_null();
        char *buf = (char *)prpl_rt_alloc((size_t)n + 1u);
        if (n > 0 && !prpl_db_recv_exact(fd, (uint8_t *)buf, (size_t)n))
            return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
        uint8_t crlf[2];
        (void)prpl_db_recv_exact(fd, crlf, 2u);
        buf[n] = '\0';
        return pv_text(buf);
    }
    if (line[0] == '*') {
        int64_t n = strtoll(line + 1, NULL, 10);
        if (n < 0)
            return pv_null();
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < n; i++)
            pv_list_push_mut(out.as.list, prpl_resp_decode(fd));
        return out;
    }
    return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
}

static prpl_val_t prpl_redis_run(const char *addr, const prpl_vlist_t *cmd) {
    const char *hp = strncmp(addr, "redis://", 8) == 0 ? addr + 8 : addr;
    const char *slash = strchr(hp, '/');
    size_t len = slash ? (size_t)(slash - hp) : strlen(hp);
    const char *col = memchr(hp, ':', len);
    char host[256] = "127.0.0.1", port[16] = "6379";
    size_t hlen = col ? (size_t)(col - hp) : len;
    if (hlen > 0u && hlen < sizeof(host)) {
        memcpy(host, hp, hlen);
        host[hlen] = '\0';
    }
    if (col) {
        size_t plen = len - (size_t)(col - hp) - 1u;
        if (plen > 0u && plen < sizeof(port)) {
            memcpy(port, col + 1, plen);
            port[plen] = '\0';
        }
    }
    int fd = prpl_db_connect_tcp(host, port);
    if (fd < 0)
        return pv_err("DbError", PRPL_MSG_DB_CONNECT_FAILED);
    prpl_sbuf_t sb = {0};
    char hdr[64];
    int64_t n = cmd ? cmd->len : 0;
    snprintf(hdr, sizeof(hdr), "*%lld\r\n", (long long)n);
    sb_append(&sb, hdr);
    for (int64_t i = 0; i < n; i++) {
        const char *arg = pv_to_str(pv_coll_item(cmd, i));
        snprintf(hdr, sizeof(hdr), "$%zu\r\n", strlen(arg));
        sb_append(&sb, hdr);
        sb_append(&sb, arg);
        sb_append_n(&sb, "\r\n", 2u);
    }
    bool ok = sb.data && prpl_db_send_all(fd, (const uint8_t *)sb.data, sb.len);
    prpl_val_t res = ok ? prpl_resp_decode(fd) : pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
    close(fd);
    return res;
}

#endif
