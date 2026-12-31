/* Pure-MIT ISO C11 std/db native-socket PostgreSQL v3 (Simple + Extended Query)
 * and Redis RESP2 client. Zero external C DB library dependencies. */

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#define PRPL_ENABLE_DB 1

typedef struct {
    char user[128], pass[128], host[256], port[16], database[128];
    int ssl_mode; /* 0=disable, 1=prefer, 2=require, 3=verify-full */
} prpl_pg_dsn;
typedef struct {
    int fd;
    void *ssl, *ssl_ctx;
} prpl_pg_conn;

static void prpl_copy_slice(char *dst, size_t cap, const char *src, size_t len) {
    if (len > 0u && len < cap) {
        memcpy(dst, src, len);
        dst[len] = '\0';
    }
}

static int prpl_pg_parse_sslmode(const char *query) {
    const char *m = query ? strstr(query, "sslmode=") : NULL;
    if (!m)
        return 0;
    m += 8;
    if (strncmp(m, "verify-full", 11) == 0 || strncmp(m, "verify-ca", 9) == 0)
        return 3;
    return strncmp(m, "require", 7) == 0 ? 2 : (strncmp(m, "prefer", 6) == 0 ? 1 : 0);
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
        prpl_copy_slice(out->user, sizeof(out->user), p, (size_t)((col ? col : at) - p));
        if (col)
            prpl_copy_slice(out->pass, sizeof(out->pass), col + 1, (size_t)(at - (col + 1)));
        p = at + 1;
    }
    const char *slash = strchr(p, '/');
    const char *hp_end = slash ? slash : p + strlen(p);
    const char *col = memchr(p, ':', (size_t)(hp_end - p));
    prpl_copy_slice(out->host, sizeof(out->host), p, (size_t)((col ? col : hp_end) - p));
    if (col)
        prpl_copy_slice(out->port, sizeof(out->port), col + 1, (size_t)(hp_end - (col + 1)));
    if (slash && slash[1]) {
        const char *q = strchr(slash + 1, '?');
        prpl_copy_slice(out->database, sizeof(out->database), slash + 1,
                        q ? (size_t)(q - (slash + 1)) : strlen(slash + 1));
        out->ssl_mode = prpl_pg_parse_sslmode(q);
    }
    return true;
}
static bool prpl_db_connect_one(int s, const struct sockaddr *addr, socklen_t len) {
#if PRPL_ASYNC_FIBERS
    int fl = fcntl(s, F_GETFL, 0);
    if (fl < 0 || fcntl(s, F_SETFL, fl | O_NONBLOCK) != 0)
        return false;
    int rc = connect(s, addr, len);
    bool ok = (rc == 0);
    if (rc < 0 && errno == EINPROGRESS && prpl_async_wait_fd(s, EPOLLOUT, 5000)) {
        int err = 0;
        socklen_t elen = sizeof(err);
        ok = getsockopt(s, SOL_SOCKET, SO_ERROR, &err, &elen) == 0 && err == 0;
    }
    return ok && fcntl(s, F_SETFL, fl) == 0;
#else
    return connect(s, addr, len) == 0;
#endif
}

static int prpl_db_connect_tcp(const char *host, const char *port) {
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return -1;
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
#ifdef SOCK_CLOEXEC
        int s = socket(it->ai_family, it->ai_socktype | SOCK_CLOEXEC, it->ai_protocol);
#else
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
#endif
        if (s < 0)
            continue;
#ifndef SOCK_CLOEXEC
        int fd_fl = fcntl(s, F_GETFD, 0);
        if (fd_fl >= 0)
            (void)fcntl(s, F_SETFD, fd_fl | FD_CLOEXEC);
#endif
        if (prpl_db_connect_one(s, it->ai_addr, it->ai_addrlen)) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (fd >= 0) {
        int one = 1;
        struct timeval tv = {.tv_sec = 5, .tv_usec = 0};
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    }
    return fd;
}
static bool prpl_db_recv_exact(int fd, uint8_t *buf, size_t n) {
    size_t got = 0;
    while (got < n) {
#if PRPL_ASYNC_FIBERS
        int rflags = (g_prpl_reactor && g_prpl_reactor->current) ? MSG_DONTWAIT : 0;
        ssize_t r = recv(fd, buf + got, n - got, rflags);
        if (r < 0 && rflags != 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
            if (prpl_async_wait_fd(fd, EPOLLIN, 5000))
                continue;
            errno = ETIMEDOUT;
        }
#else
        ssize_t r = recv(fd, buf + got, n - got, 0);
#endif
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
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    while (sent < n) {
#if PRPL_ASYNC_FIBERS
        int wflags = flags | ((g_prpl_reactor && g_prpl_reactor->current) ? MSG_DONTWAIT : 0);
        ssize_t w = send(fd, buf + sent, n - sent, wflags);
        if (w < 0 && (wflags & MSG_DONTWAIT) != 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
            if (prpl_async_wait_fd(fd, EPOLLOUT, 5000))
                continue;
            errno = ETIMEDOUT;
        }
#else
        ssize_t w = send(fd, buf + sent, n - sent, flags);
#endif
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

static bool prpl_pg_io_send(const prpl_pg_conn *c, const uint8_t *buf, size_t n) {
#if defined(PRPL_ENABLE_HTTP) && defined(__linux__)
    for (size_t sent = 0u; c->ssl && sent < n;) {
        int w = g_prpl_tls.ssl_write(c->ssl, buf + sent, (int)(n - sent));
        if (w <= 0)
            return false;
        sent += (size_t)w;
    }
    if (c->ssl)
        return true;
#endif
    return prpl_db_send_all(c->fd, buf, n);
}
static bool prpl_pg_io_recv(const prpl_pg_conn *c, uint8_t *buf, size_t n) {
#if defined(PRPL_ENABLE_HTTP) && defined(__linux__)
    for (size_t got = 0u; c->ssl && got < n;) {
        int r = g_prpl_tls.ssl_read(c->ssl, buf + got, (int)(n - got));
        if (r <= 0)
            return false;
        got += (size_t)r;
    }
    if (c->ssl)
        return true;
#endif
    return prpl_db_recv_exact(c->fd, buf, n);
}
static void prpl_pg_close_conn(prpl_pg_conn *c) {
#if defined(PRPL_ENABLE_HTTP) && defined(__linux__)
    if (c->ssl) {
        g_prpl_tls.ssl_shutdown(c->ssl);
        g_prpl_tls.ssl_free(c->ssl);
    }
    if (c->ssl_ctx)
        g_prpl_tls.ctx_free(c->ssl_ctx);
    c->ssl = c->ssl_ctx = NULL;
#endif
    if (c->fd >= 0) {
        close(c->fd);
        c->fd = -1;
    }
}

#if defined(PRPL_ENABLE_HTTP) && defined(__linux__)
static bool prpl_pg_ssl_connect(prpl_pg_conn *c, const prpl_pg_dsn *dsn, const char **err_out) {
    if (!prpl_tls_init()) {
        *err_out = "OpenSSL (libssl.so.3) unavailable for PostgreSQL TLS";
        return false;
    }
    void *ctx = g_prpl_tls.ctx_new(g_prpl_tls.client_method());
    if (!ctx)
        return false;
    if (dsn->ssl_mode >= 3 && g_prpl_tls.ctx_default_paths)
        g_prpl_tls.ctx_default_paths(ctx);
    if (dsn->ssl_mode >= 3 && g_prpl_tls.ctx_set_verify)
        g_prpl_tls.ctx_set_verify(ctx, 1, NULL);
    void *ssl = g_prpl_tls.ssl_new(ctx);
    if (!ssl) {
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    if (dsn->ssl_mode >= 3 && g_prpl_tls.ssl_set1_host)
        g_prpl_tls.ssl_set1_host(ssl, dsn->host);
    if (g_prpl_tls.ssl_ctrl)
        g_prpl_tls.ssl_ctrl(ssl, 55, 0, (void *)dsn->host);
    g_prpl_tls.ssl_set_fd(ssl, c->fd);
    if (g_prpl_tls.ssl_connect(ssl) != 1) {
        g_prpl_tls.ssl_free(ssl);
        g_prpl_tls.ctx_free(ctx);
        *err_out = "PostgreSQL TLS handshake failed";
        return false;
    }
    c->ssl = ssl;
    c->ssl_ctx = ctx;
    return true;
}
#endif

static bool prpl_pg_upgrade_tls(prpl_pg_conn *c, const prpl_pg_dsn *dsn, const char **err_out) {
    if (dsn->ssl_mode <= 0)
        return true;
    uint8_t ssl_req[8] = {0, 0, 0, 8, 0x04, 0xD2, 0x16, 0x2F}, reply = 0u;
    if (!prpl_db_send_all(c->fd, ssl_req, 8u) || !prpl_db_recv_exact(c->fd, &reply, 1u))
        return false;
    if (reply != 'S') {
        if (dsn->ssl_mode >= 2)
            *err_out = "PostgreSQL server refused TLS (sslmode=require)";
        return dsn->ssl_mode < 2;
    }
#if defined(PRPL_ENABLE_HTTP) && defined(__linux__)
    return prpl_pg_ssl_connect(c, dsn, err_out);
#else
    if (dsn->ssl_mode >= 2)
        *err_out = "PostgreSQL TLS requires Linux OpenSSL runtime";
    return dsn->ssl_mode < 2;
#endif
}

static bool prpl_pg_send_frame(const prpl_pg_conn *c, uint8_t tag, const uint8_t *payload,
                               size_t len) {
    uint8_t hdr[5];
    hdr[0] = tag;
    prpl_be32_put(hdr + 1, (uint32_t)(len + 4u));
    return prpl_pg_io_send(c, hdr, 5u) && (len == 0u || prpl_pg_io_send(c, payload, len));
}
static uint8_t *prpl_pg_read_frame(const prpl_pg_conn *c, uint8_t *tag, size_t *out_len) {
    uint8_t hdr[5];
    if (!prpl_pg_io_recv(c, hdr, 5u))
        return NULL;
    uint32_t len = prpl_be32_get(hdr + 1);
    if (len < 4u || len > 16u * 1024u * 1024u)
        return NULL;
    *tag = hdr[0];
    *out_len = (size_t)(len - 4u);
    uint8_t *body = (uint8_t *)malloc(*out_len + 1u);
    if (!body || (*out_len > 0u && !prpl_pg_io_recv(c, body, *out_len))) {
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
        int v2 = i + 2u < slen ? pv_enc_b64_val((unsigned char)s[i + 2u], false) : 0;
        int v3 = i + 3u < slen ? pv_enc_b64_val((unsigned char)s[i + 3u], false) : 0;
        if (v0 < 0 || v1 < 0 || v2 < 0 || v3 < 0 || o >= cap)
            return 0u;
        out[o++] = (uint8_t)((v0 << 2) | (v1 >> 4));
        if (i + 2u < slen && o < cap)
            out[o++] = (uint8_t)(((v1 & 15) << 4) | (v2 >> 2));
        if (i + 3u < slen && o < cap)
            out[o++] = (uint8_t)(((v2 & 3) << 6) | v3);
    }
    return o;
}
static void prpl_pg_pbkdf2_sha256(const uint8_t *pass, size_t plen, const uint8_t *salt,
                                  size_t slen, uint32_t iters, uint8_t out[32]) {
    uint8_t sb[160];
    if (slen > sizeof(sb) - 4u)
        slen = sizeof(sb) - 4u;
    memcpy(sb, salt, slen);
    prpl_be32_put(sb + slen, 1u);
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
    return strncmp(r_full, c_nonce, strlen(c_nonce)) == 0 && s_b64[0] != '\0' && *iters_out > 0u &&
           *iters_out <= 600000u;
}

static bool prpl_pg_scram_continue(const prpl_pg_conn *c, const char *pass, const char *c_nonce,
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
    return cf_len > 0 && prpl_pg_send_frame(c, 'p', (const uint8_t *)c_final, (size_t)cf_len);
}

static bool prpl_pg_scram_init(const prpl_pg_conn *c, char *scram_nonce, char *scram_bare,
                               size_t bare_cap) {
    uint8_t rbytes[18];
    FILE *rf = fopen("/dev/urandom", "rb");
    bool ok = rf && fread(rbytes, 1u, sizeof(rbytes), rf) == sizeof(rbytes);
    if (rf)
        fclose(rf);
    if (!ok)
        return false;
    prpl_pg_b64_encode(rbytes, sizeof(rbytes), scram_nonce);
    snprintf(scram_bare, bare_cap, "n=,r=%s", scram_nonce);
    char cfirst[128];
    int cflen = snprintf(cfirst, sizeof(cfirst), "n,,%s", scram_bare);
    uint8_t init_msg[192];
    memcpy(init_msg, "SCRAM-SHA-256", 14u);
    prpl_be32_put(init_msg + 14u, (uint32_t)cflen);
    memcpy(init_msg + 18u, cfirst, (size_t)cflen);
    return prpl_pg_send_frame(c, 'p', init_msg, 18u + (size_t)cflen);
}

static bool prpl_pg_auth_step(const prpl_pg_conn *c, const prpl_pg_dsn *dsn, const uint8_t *body,
                              size_t len, char *nonce, char *bare, char *exp_v,
                              const char **err_out) {
    uint32_t auth = prpl_be32_get(body);
    if (auth == 0u)
        return true;
    if (auth == 3u)
        return prpl_pg_send_frame(c, 'p', (const uint8_t *)dsn->pass, strlen(dsn->pass) + 1u);
    if (auth == 10u)
        return prpl_pg_scram_init(c, nonce, bare, 96u);
    if (auth == 11u) {
        bool ok =
            prpl_pg_scram_continue(c, dsn->pass, nonce, bare, (const char *)(body + 4), exp_v, 96u);
        if (!ok)
            *err_out = "PostgreSQL SCRAM-SHA-256 auth failed";
        return ok;
    }
    if (auth == 12u) {
        bool ok = len > 4u && strcmp((const char *)(body + 4), exp_v) == 0;
        if (!ok)
            *err_out = "PostgreSQL SCRAM-SHA-256 server signature mismatch";
        return ok;
    }
    *err_out = "unsupported PostgreSQL auth";
    return false;
}

static bool prpl_pg_handshake(prpl_pg_conn *c, const prpl_pg_dsn *dsn, const char **err_out) {
    if (!prpl_pg_upgrade_tls(c, dsn, err_out))
        return false;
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
    if (!prpl_pg_io_send(c, buf, pos))
        return false;
    char scram_nonce[64] = {0}, scram_bare[96] = {0}, scram_exp_v[96] = {0};
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(c, &tag, &len);
        if (!body)
            return false;
        bool done = (tag == 'Z' || tag == 'E');
        bool ok = (tag == 'Z');
        if (tag == 'R' && len >= 4u) {
            ok =
                prpl_pg_auth_step(c, dsn, body, len, scram_nonce, scram_bare, scram_exp_v, err_out);
            done = !ok;
        } else if (tag == 'E') {
            *err_out = prpl_pg_err_text(body, len);
        }
        free(body);
        if (done)
            return ok;
    }
}

static bool prpl_pg_send_extended(const prpl_pg_conn *c, const char *sql,
                                  const prpl_vlist_t *params) {
    size_t slen = strlen(sql);
    uint8_t *pbuf = (uint8_t *)calloc(1u, slen + 4u);
    if (!pbuf)
        return false;
    memcpy(pbuf + 1, sql, slen + 1u);
    bool ok = prpl_pg_send_frame(c, 'P', pbuf, slen + 4u);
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
    uint8_t *bbuf = (uint8_t *)calloc(1u, bcap);
    if (!bbuf)
        return false;
    size_t pos = 4u;
    bbuf[pos++] = (uint8_t)((np >> 8) & 0xFF);
    bbuf[pos++] = (uint8_t)(np & 0xFF);
    for (int64_t i = 0; i < np; i++) {
        prpl_val_t v = pv_coll_item(params, i);
        if (v.tag == PV_NULL) {
            prpl_be32_put(bbuf + pos, 0xFFFFFFFFu);
            pos += 4u;
            continue;
        }
        const char *s = pv_to_str(v);
        size_t l = strlen(s);
        prpl_be32_put(bbuf + pos, (uint32_t)l);
        memcpy(bbuf + pos + 4u, s, l);
        pos += 4u + l;
    }
    ok = prpl_pg_send_frame(c, 'B', bbuf, pos + 2u);
    free(bbuf);
    uint8_t desc[2] = {'P', 0}, exec[5] = {0};
    return ok && prpl_pg_send_frame(c, 'D', desc, 2u) && prpl_pg_send_frame(c, 'E', exec, 5u) &&
           prpl_pg_send_frame(c, 'S', NULL, 0u);
}

static prpl_val_t prpl_pg_parse_row(const uint8_t *body, size_t len, const prpl_vlist_t *cols) {
    prpl_val_t rec = pv_rec_new();
    if (len < 2u)
        return rec;
    uint16_t count = prpl_be16_get(body);
    size_t i = 2u;
    for (uint16_t c = 0; c < count && i + 4u <= len; c++) {
        int32_t flen = (int32_t)prpl_be32_get(body + i);
        const char *cname = (cols && c < cols->len) ? pv_to_str(pv_coll_item(cols, c)) : "col";
        i += 4u;
        if (flen < 0) {
            pv_rec_set_mut(rec.as.rec, prpl_rt_strdup(cname), pv_null());
            continue;
        }
        size_t n = (size_t)flen > len - i ? len - i : (size_t)flen;
        char *s = (char *)prpl_rt_alloc(n + 1u);
        if (n > 0u)
            memcpy(s, body + i, n);
        s[n] = '\0';
        pv_rec_set_mut(rec.as.rec, prpl_rt_strdup(cname), pv_text(s));
        i += n;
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

#define PRPL_PG_POOL_SIZE 16
#define PRPL_PG_MAX_WRITERS 4
#define PRPL_PG_ADMIT_TIMEOUT_MS 4000
typedef struct {
    prpl_pg_conn conn;
    char dsn[512];
    bool open, in_use;
} prpl_pg_pool_slot;
typedef struct prpl_pg_waiter {
    struct prpl_pg_waiter *prev, *next;
    pthread_cond_t cv;
    bool is_fiber;
} prpl_pg_waiter;
typedef struct {
    prpl_pg_waiter *head, *tail;
} prpl_pg_wait_q;
static pthread_mutex_t g_prpl_pg_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_once_t g_prpl_pg_once = PTHREAD_ONCE_INIT;
static pthread_condattr_t g_prpl_pg_cattr;
static bool g_prpl_pg_monotonic = false;
static prpl_pg_wait_q g_prpl_pg_write_q = {NULL, NULL}, g_prpl_pg_read_q = {NULL, NULL};
static prpl_pg_pool_slot g_prpl_pg_pool[PRPL_PG_POOL_SIZE];
static int g_prpl_pg_active_writers = 0;
static void prpl_pg_init_condattr(void) {
    pthread_condattr_init(&g_prpl_pg_cattr);
#if defined(CLOCK_MONOTONIC) && !defined(__APPLE__)
    g_prpl_pg_monotonic = pthread_condattr_setclock(&g_prpl_pg_cattr, CLOCK_MONOTONIC) == 0;
#endif
}
static void prpl_pg_deadline(struct timespec *dl, int timeout_ms) {
    pthread_once(&g_prpl_pg_once, prpl_pg_init_condattr);
#if defined(CLOCK_MONOTONIC) && !defined(__APPLE__)
    clock_gettime(g_prpl_pg_monotonic ? CLOCK_MONOTONIC : CLOCK_REALTIME, dl);
#else
    clock_gettime(CLOCK_REALTIME, dl);
#endif
    int64_t ns = (int64_t)dl->tv_nsec + (int64_t)(timeout_ms % 1000) * INT64_C(1000000);
    dl->tv_sec += timeout_ms / 1000 + (time_t)(ns / INT64_C(1000000000));
    dl->tv_nsec = (long)(ns % INT64_C(1000000000));
}
static void prpl_pg_q_push(prpl_pg_wait_q *q, prpl_pg_waiter *w) {
    w->prev = q->tail;
    w->next = NULL;
    *(q->tail ? &q->tail->next : &q->head) = w;
    q->tail = w;
}
static void prpl_pg_q_unlink(prpl_pg_wait_q *q, prpl_pg_waiter *w) {
    *(w->prev ? &w->prev->next : &q->head) = w->next;
    *(w->next ? &w->next->prev : &q->tail) = w->prev;
    w->prev = w->next = NULL;
}
static bool prpl_pg_q_turn(const prpl_pg_wait_q *q, const prpl_pg_waiter *w, bool is_write) {
    int budget = is_write ? (PRPL_PG_MAX_WRITERS - g_prpl_pg_active_writers) : 1;
    for (const prpl_pg_waiter *it = q->head; it && budget > 0; it = it->next, budget--)
        if (it == w)
            return true;
    return false;
}
static void prpl_pg_wake_next_locked(void) {
    if (g_prpl_pg_read_q.head && !g_prpl_pg_read_q.head->is_fiber)
        pthread_cond_signal(&g_prpl_pg_read_q.head->cv);
    int budget = PRPL_PG_MAX_WRITERS - g_prpl_pg_active_writers;
    for (prpl_pg_waiter *it = g_prpl_pg_write_q.head; it && budget > 0; it = it->next, budget--)
        if (!it->is_fiber)
            pthread_cond_signal(&it->cv);
}
static bool prpl_pg_conn_alive(const prpl_pg_conn *c) {
    uint8_t b = 0;
    return c->fd >= 0 && recv(c->fd, &b, 1u, MSG_PEEK | MSG_DONTWAIT) < 0 &&
           (errno == EAGAIN || errno == EWOULDBLOCK);
}

static int prpl_pg_find_slot_locked(const char *dsn_raw, bool *is_reuse) {
    *is_reuse = false;
    int free_idx = -1;
    for (int i = 0; i < PRPL_PG_POOL_SIZE; i++) {
        if (g_prpl_pg_pool[i].in_use)
            continue;
        if (g_prpl_pg_pool[i].open && strcmp(g_prpl_pg_pool[i].dsn, dsn_raw) == 0) {
            *is_reuse = true;
            return i;
        }
        if (free_idx < 0 || !g_prpl_pg_pool[i].open)
            free_idx = i;
    }
    return free_idx;
}

static bool prpl_pg_claim_locked(const char *dsn_raw, bool is_write, prpl_pg_conn *out_conn,
                                 bool *reused, prpl_pg_conn *evicted, bool *has_evicted,
                                 int *slot_out, bool *writer_full_out) {
    *writer_full_out = is_write && g_prpl_pg_active_writers >= PRPL_PG_MAX_WRITERS;
    int idx = *writer_full_out ? -1 : prpl_pg_find_slot_locked(dsn_raw, reused);
    if (idx < 0)
        return false;
    g_prpl_pg_pool[idx].in_use = true;
    g_prpl_pg_active_writers += is_write ? 1 : 0;
    if (*reused) {
        *out_conn = g_prpl_pg_pool[idx].conn;
    } else if (g_prpl_pg_pool[idx].open) {
        *evicted = g_prpl_pg_pool[idx].conn;
        *has_evicted = true;
        g_prpl_pg_pool[idx].open = false;
        g_prpl_pg_pool[idx].dsn[0] = '\0';
    }
    *slot_out = idx;
    return true;
}

static bool prpl_pg_wait_step_locked(prpl_pg_waiter *node, const struct timespec *dl,
                                     int64_t end_ns) {
    if (!node->is_fiber)
        return pthread_cond_timedwait(&node->cv, &g_prpl_pg_mu, dl) != ETIMEDOUT;
    if (pv_monotonic_now_ns() >= end_ns)
        return false;
    pthread_mutex_unlock(&g_prpl_pg_mu);
    bool cont = true;
#if PRPL_ASYNC_FIBERS
    cont = prpl_async_yield_timer(1);
#endif
    pthread_mutex_lock(&g_prpl_pg_mu);
    return cont;
}

static bool prpl_pg_waiter_init(prpl_pg_waiter *w) {
    *w = (prpl_pg_waiter){NULL, NULL, PTHREAD_COND_INITIALIZER, false};
#if PRPL_ASYNC_FIBERS
    w->is_fiber = g_prpl_reactor && g_prpl_reactor->current &&
                  !g_prpl_reactor->current->holding_wrlock && g_prpl_reactor->active > 1;
#endif
    if (!w->is_fiber)
        pthread_cond_init(&w->cv, &g_prpl_pg_cattr);
    return w->is_fiber;
}

static bool prpl_pg_pool_reserve(const char *dsn_raw, bool is_write, prpl_pg_conn *out_conn,
                                 bool *reused, prpl_pg_conn *evicted, bool *has_evicted,
                                 int *slot_out, const char **err_out) {
    struct timespec dl;
    prpl_pg_deadline(&dl, PRPL_PG_ADMIT_TIMEOUT_MS);
    int64_t end_ns = pv_monotonic_now_ns() + (int64_t)PRPL_PG_ADMIT_TIMEOUT_MS * INT64_C(1000000);
    *reused = *has_evicted = false;
    *slot_out = -1;
    prpl_pg_wait_q *q = is_write ? &g_prpl_pg_write_q : &g_prpl_pg_read_q;
    bool writer_full = false;
    pthread_mutex_lock(&g_prpl_pg_mu);
    if (!q->head && prpl_pg_claim_locked(dsn_raw, is_write, out_conn, reused, evicted, has_evicted,
                                         slot_out, &writer_full)) {
        pthread_mutex_unlock(&g_prpl_pg_mu);
        return true;
    }
    prpl_pg_waiter node;
    prpl_pg_waiter_init(&node);
    prpl_pg_q_push(q, &node);
    bool ok = false;
    for (;;) {
        ok = prpl_pg_q_turn(q, &node, is_write) &&
             prpl_pg_claim_locked(dsn_raw, is_write, out_conn, reused, evicted, has_evicted,
                                  slot_out, &writer_full);
        if (ok || !prpl_pg_wait_step_locked(&node, &dl, end_ns))
            break;
    }
    if (!ok && prpl_pg_q_turn(q, &node, is_write))
        ok = prpl_pg_claim_locked(dsn_raw, is_write, out_conn, reused, evicted, has_evicted,
                                  slot_out, &writer_full);
    prpl_pg_q_unlink(q, &node);
    prpl_pg_wake_next_locked();
    pthread_mutex_unlock(&g_prpl_pg_mu);
    if (!node.is_fiber)
        pthread_cond_destroy(&node.cv);
    if (!ok)
        *err_out = writer_full ? "PostgreSQL write admission timeout (not sent)"
                               : "PostgreSQL connection pool timeout (not sent)";
    return ok;
}

static void prpl_pg_pool_release_mode(prpl_pg_conn *c, int slot, bool keep_alive, bool is_write) {
    if ((!keep_alive || slot < 0) && c) {
        if (keep_alive)
            prpl_pg_send_frame(c, 'X', NULL, 0u);
        prpl_pg_close_conn(c);
    }
    pthread_mutex_lock(&g_prpl_pg_mu);
    if (slot >= 0) {
        if (keep_alive && c) {
            g_prpl_pg_pool[slot].conn = *c;
        } else {
            g_prpl_pg_pool[slot].open = false;
            g_prpl_pg_pool[slot].dsn[0] = '\0';
        }
        g_prpl_pg_pool[slot].in_use = false;
    }
    if (is_write && g_prpl_pg_active_writers > 0)
        g_prpl_pg_active_writers--;
    prpl_pg_wake_next_locked();
    pthread_mutex_unlock(&g_prpl_pg_mu);
}

static bool prpl_pg_pool_checkout_mode(const char *dsn_raw, const prpl_pg_dsn *dsn,
                                       prpl_pg_conn *out, int *slot_out, bool is_write,
                                       bool *reused_out, const char **err_out) {
    prpl_pg_conn reused_conn = {-1, NULL, NULL}, evicted = {-1, NULL, NULL};
    bool reused = false, has_evicted = false;
    if (!prpl_pg_pool_reserve(dsn_raw, is_write, &reused_conn, &reused, &evicted, &has_evicted,
                              slot_out, err_out))
        return false;
    if (has_evicted) {
        prpl_pg_send_frame(&evicted, 'X', NULL, 0u);
        prpl_pg_close_conn(&evicted);
    }
    if (reused && prpl_pg_conn_alive(&reused_conn)) {
        *out = reused_conn;
        if (reused_out)
            *reused_out = true;
        return true;
    }
    if (reused)
        prpl_pg_close_conn(&reused_conn);
    if (reused_out)
        *reused_out = false;
    prpl_pg_conn fresh = {prpl_db_connect_tcp(dsn->host, dsn->port), NULL, NULL};
    if (fresh.fd < 0) {
        *err_out = PRPL_MSG_DB_CONNECT_FAILED;
        prpl_pg_pool_release_mode(NULL, *slot_out, false, is_write);
        return false;
    }
    if (!prpl_pg_handshake(&fresh, dsn, err_out)) {
        prpl_pg_pool_release_mode(&fresh, *slot_out, false, is_write);
        return false;
    }
    *out = fresh;
    pthread_mutex_lock(&g_prpl_pg_mu);
    g_prpl_pg_pool[*slot_out].conn = fresh;
    snprintf(g_prpl_pg_pool[*slot_out].dsn, sizeof(g_prpl_pg_pool[*slot_out].dsn), "%s", dsn_raw);
    g_prpl_pg_pool[*slot_out].open = true;
    pthread_mutex_unlock(&g_prpl_pg_mu);
    return true;
}

static void prpl_pg_apply_frame(uint8_t tag, const uint8_t *body, size_t len, bool want_rows,
                                prpl_val_t *cols, prpl_val_t *rows, int64_t *affected,
                                const char **err_msg) {
    if (tag == 'T' && want_rows)
        *cols = prpl_pg_parse_cols(body, len);
    else if (tag == 'D' && want_rows)
        pv_list_push_mut(rows->as.list, prpl_pg_parse_row(body, len, cols->as.list));
    else if (tag == 'C')
        *affected = prpl_pg_cmd_count(body);
    else if (tag == 'E')
        *err_msg = prpl_pg_err_text(body, len);
}

static prpl_val_t prpl_pg_collect(const prpl_pg_conn *c, bool want_rows, bool *conn_ok,
                                  bool *timed_out) {
    prpl_val_t cols = want_rows ? pv_list_new() : pv_null();
    prpl_val_t rows = want_rows ? pv_list_new() : pv_null();
    int64_t affected = 0;
    const char *err_msg = NULL;
    *conn_ok = false;
    if (timed_out)
        *timed_out = false;
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        errno = 0;
        uint8_t *body = prpl_pg_read_frame(c, &tag, &len);
        if (!body) {
            bool is_to = (errno == EAGAIN || errno == EWOULDBLOCK || errno == ETIMEDOUT);
            if (timed_out)
                *timed_out = is_to;
            err_msg = is_to ? "PostgreSQL query timed out (response incomplete)"
                            : "PostgreSQL connection closed";
            break;
        }
        prpl_pg_apply_frame(tag, body, len, want_rows, &cols, &rows, &affected, &err_msg);
        free(body);
        if (tag == 'Z') {
            *conn_ok = true;
            break;
        }
    }
    return err_msg ? pv_err("DbError", err_msg) : (want_rows ? rows : pv_int(affected));
}

static prpl_val_t prpl_pg_run(const char *dsn_raw, const char *sql, const prpl_vlist_t *params,
                              bool want_rows) {
    prpl_pg_dsn dsn;
    if (!prpl_pg_parse_dsn(dsn_raw, &dsn))
        return pv_err("DbError", PRPL_MSG_DB_DRIVER_UNAVAILABLE);
    bool is_write = !want_rows;
    for (int attempt = 0; attempt < 2; attempt++) {
        const char *err_msg = PRPL_MSG_DB_PROTOCOL_ERROR;
        prpl_pg_conn conn = {.fd = -1, .ssl = NULL, .ssl_ctx = NULL};
        int slot = -1;
        bool reused = false;
        if (!prpl_pg_pool_checkout_mode(dsn_raw, &dsn, &conn, &slot, is_write, &reused, &err_msg))
            return pv_err("DbError", err_msg);
        bool sent = params ? prpl_pg_send_extended(&conn, sql, params)
                           : prpl_pg_send_frame(&conn, 'Q', (const uint8_t *)sql, strlen(sql) + 1u);
        if (!sent) {
            prpl_pg_pool_release_mode(&conn, slot, false, is_write);
            if (reused && attempt == 0)
                continue;
            return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
        }
        bool conn_ok = false, timed_out = false;
        prpl_val_t res = prpl_pg_collect(&conn, want_rows, &conn_ok, &timed_out);
        prpl_pg_pool_release_mode(&conn, slot, conn_ok, is_write);
        if (!conn_ok && !timed_out && !is_write && attempt == 0)
            continue;
        return res;
    }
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
    if (line[0] == '$' || line[0] == '*') {
        int64_t n = strtoll(line + 1, NULL, 10);
        if (n < 0)
            return pv_null();
        if (line[0] == '*') {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < n; i++)
                pv_list_push_mut(out.as.list, prpl_resp_decode(fd));
            return out;
        }
        char *buf = (char *)prpl_rt_alloc((size_t)n + 1u);
        uint8_t crlf[2];
        if ((n > 0 && !prpl_db_recv_exact(fd, (uint8_t *)buf, (size_t)n)) ||
            !prpl_db_recv_exact(fd, crlf, 2u))
            return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
        buf[n] = '\0';
        return pv_text(buf);
    }
    return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
}

static prpl_val_t prpl_redis_run(const char *addr, const prpl_vlist_t *cmd) {
    const char *hp = strncmp(addr, "redis://", 8) == 0 ? addr + 8 : addr;
    const char *slash = strchr(hp, '/');
    size_t len = slash ? (size_t)(slash - hp) : strlen(hp);
    const char *col = memchr(hp, ':', len);
    char host[256] = "127.0.0.1", port[16] = "6379", hdr[64];
    prpl_copy_slice(host, sizeof(host), hp, col ? (size_t)(col - hp) : len);
    if (col)
        prpl_copy_slice(port, sizeof(port), col + 1, len - (size_t)(col - hp) - 1u);
    int fd = prpl_db_connect_tcp(host, port);
    if (fd < 0)
        return pv_err("DbError", PRPL_MSG_DB_CONNECT_FAILED);
    prpl_sbuf_t sb = {0};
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
    prpl_val_t res = (sb.data && prpl_db_send_all(fd, (const uint8_t *)sb.data, sb.len))
                         ? prpl_resp_decode(fd)
                         : pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
    close(fd);
    return res;
}

#endif
