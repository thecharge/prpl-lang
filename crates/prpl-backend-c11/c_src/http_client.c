#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    bool is_tls;
    char host[256];
    char port[16];
    char path[PRPL_HTTP_TARGET + 1u];
} prpl_http_target;

typedef struct {
    int fd;
    char host[256];
    char port[16];
} prpl_client_slot;

#define PRPL_CLIENT_POOL_MAX 8u
static _Thread_local prpl_client_slot g_prpl_client_pool[PRPL_CLIENT_POOL_MAX];
static _Thread_local bool g_prpl_client_pool_init = false;

static void prpl_client_pool_ensure(void) {
    if (g_prpl_client_pool_init)
        return;
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i)
        g_prpl_client_pool[i].fd = -1;
    g_prpl_client_pool_init = true;
}

static int prpl_client_pool_take(const prpl_http_target *t) {
    prpl_client_pool_ensure();
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i) {
        if (g_prpl_client_pool[i].fd >= 0 && strcmp(g_prpl_client_pool[i].host, t->host) == 0 &&
            strcmp(g_prpl_client_pool[i].port, t->port) == 0) {
            int fd = g_prpl_client_pool[i].fd;
            g_prpl_client_pool[i].fd = -1;
            return fd;
        }
    }
    return -1;
}

static void prpl_client_pool_put(const prpl_http_target *t, int fd) {
    if (fd < 0)
        return;
    prpl_client_pool_ensure();
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i) {
        if (g_prpl_client_pool[i].fd < 0) {
            g_prpl_client_pool[i].fd = fd;
            memcpy(g_prpl_client_pool[i].host, t->host, sizeof(t->host));
            memcpy(g_prpl_client_pool[i].port, t->port, sizeof(t->port));
            return;
        }
    }
    close(fd);
}

static bool prpl_http_parse_url(const char *url, prpl_http_target *out) {
    const char *p = NULL;
    if (strncmp(url, "http://", 7) == 0) {
        out->is_tls = false;
        p = url + 7;
    } else if (strncmp(url, "https://", 8) == 0) {
        out->is_tls = true;
        p = url + 8;
    } else {
        return false;
    }
    const char *slash = strchr(p, '/');
    const char *end = slash ? slash : p + strlen(p);
    const char *colon = memchr(p, ':', (size_t)(end - p));
    size_t hlen = colon ? (size_t)(colon - p) : (size_t)(end - p);
    if (!hlen || hlen >= sizeof(out->host))
        return false;
    memcpy(out->host, p, hlen);
    out->host[hlen] = '\0';
    if (colon) {
        size_t plen = (size_t)(end - (colon + 1));
        if (!plen || plen >= sizeof(out->port))
            return false;
        memcpy(out->port, colon + 1, plen);
        out->port[plen] = '\0';
    } else {
        const char *def = out->is_tls ? "443" : "80";
        memcpy(out->port, def, strlen(def) + 1u);
    }
    const char *path = slash ? slash : "/";
    size_t path_len = strlen(path);
    if (path_len >= sizeof(out->path))
        return false;
    memcpy(out->path, path, path_len + 1u);
    return true;
}

static bool prpl_connect_nonblock(int s, const struct sockaddr *addr, socklen_t len, int ms) {
    int flags = fcntl(s, F_GETFL, 0);
    if (flags < 0 || fcntl(s, F_SETFL, flags | O_NONBLOCK) < 0)
        return false;
    int rc = connect(s, addr, len);
    bool ok = (rc == 0);
    if (rc < 0 && errno == EINPROGRESS) {
        int err = 0;
        socklen_t elen = sizeof(err);
#if PRPL_ASYNC_FIBERS
        int ready = prpl_async_wait_fd(s, EPOLLOUT, ms);
#else
        struct pollfd pfd = {.fd = s, .events = POLLOUT};
        int ready = poll(&pfd, 1, ms) > 0 ? 1 : 0;
#endif
        ok = ready > 0 && getsockopt(s, SOL_SOCKET, SO_ERROR, &err, &elen) == 0 && err == 0;
    }
    if (ok && fcntl(s, F_SETFL, flags) < 0)
        return false;
    return ok;
}

static int prpl_http_connect(const prpl_http_target *target, int64_t timeout_ms) {
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(target->host, target->port, &hints, &res) != 0 || !res)
        return -1;
    int64_t ms = timeout_ms > 0 ? timeout_ms : 2000;
    struct timeval tv = {.tv_sec = ms / 1000, .tv_usec = (ms % 1000) * 1000};
    int fd = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0)
            continue;
        int yes = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        if (prpl_connect_nonblock(s, ai->ai_addr, ai->ai_addrlen, (int)ms)) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

static ssize_t prpl_client_recv(int fd, void *ssl, char *buf, size_t cap) {
#if defined(__linux__)
    if (ssl)
        return (ssize_t)g_prpl_tls.ssl_read(ssl, buf, (int)(cap > 16384u ? 16384u : cap));
#else
    (void)ssl;
#endif
#if PRPL_ASYNC_FIBERS
    if (g_prpl_reactor && g_prpl_reactor->current) {
        for (;;) {
            ssize_t n = recv(fd, buf, cap, MSG_DONTWAIT);
            if (n >= 0)
                return n;
            if (errno == EINTR)
                continue;
            if ((errno == EAGAIN || errno == EWOULDBLOCK) && prpl_async_wait_fd(fd, EPOLLIN, 2000))
                continue;
            return -1;
        }
    }
#endif
    return recv(fd, buf, cap, 0);
}

static int64_t prpl_find_content_length(const char *hdr, size_t hlen) {
    const char *p = hdr;
    const char *end = hdr + hlen;
    while (p < end) {
        const char *eol = memchr(p, '\n', (size_t)(end - p));
        size_t n = eol ? (size_t)(eol - p) : (size_t)(end - p);
        if (n > 15u && strncasecmp(p, "content-length:", 15) == 0) {
            const char *v = p + 15;
            while (v < p + n && (*v == ' ' || *v == '\t'))
                ++v;
            return strtoll(v, NULL, 10);
        }
        p = eol ? eol + 1 : end;
    }
    return -1;
}

static bool prpl_has_header_token(const char *hdr, size_t hlen, const char *name, const char *tok) {
    size_t nlen = strlen(name);
    size_t tlen = strlen(tok);
    const char *p = hdr;
    const char *end = hdr + hlen;
    while (p < end) {
        const char *eol = memchr(p, '\n', (size_t)(end - p));
        size_t n = eol ? (size_t)(eol - p) : (size_t)(end - p);
        if (n > nlen && strncasecmp(p, name, nlen) == 0) {
            for (const char *q = p + nlen; q + tlen <= p + n; ++q) {
                if (strncasecmp(q, tok, tlen) == 0)
                    return true;
            }
        }
        p = eol ? eol + 1 : end;
    }
    return false;
}

static bool prpl_client_grow(char **buf, size_t *cap, size_t len) {
    if (len + 1u < *cap)
        return true;
    if (*cap >= PRPL_HTTP_BODY)
        return false;
    size_t next = (*cap) * 2u;
    if (next > PRPL_HTTP_BODY)
        next = PRPL_HTTP_BODY;
    char *grown = realloc(*buf, next);
    if (!grown)
        return false;
    *buf = grown;
    *cap = next;
    return true;
}

typedef struct {
    size_t head_end;
    int64_t content_len;
    bool chunked;
    bool can_reuse;
} prpl_frame_meta;

static bool prpl_frame_complete(const char *buf, size_t len, bool is_tls, prpl_frame_meta *m) {
    if (!m->head_end) {
        const char *sep = strstr(buf, "\r\n\r\n");
        if (!sep)
            return false;
        m->head_end = (size_t)(sep - buf) + 4u;
        m->content_len = prpl_find_content_length(buf, m->head_end);
        m->chunked = prpl_has_header_token(buf, m->head_end, "transfer-encoding:", "chunked");
        m->can_reuse = !is_tls && !prpl_has_header_token(buf, m->head_end, "connection:", "close");
    }
    if (m->content_len >= 0 && len >= m->head_end + (size_t)m->content_len)
        return true;
    return m->chunked && strstr(buf + m->head_end, "0\r\n\r\n") != NULL;
}

static char *prpl_http_read_framed(int fd, void *ssl, size_t *out_len, bool *can_reuse) {
    size_t cap = 4096u;
    size_t len = 0;
    char *buf = malloc(cap);
    if (!buf)
        return NULL;
    prpl_frame_meta m = {.content_len = -1};
    for (;;) {
        if (!prpl_client_grow(&buf, &cap, len)) {
            free(buf);
            return NULL;
        }
        ssize_t n = prpl_client_recv(fd, ssl, buf + len, cap - len - 1u);
        if (n < 0) {
            if (!ssl && errno == EINTR)
                continue;
            free(buf);
            return NULL;
        }
        if (n == 0)
            break;
        len += (size_t)n;
        buf[len] = '\0';
        if (prpl_frame_complete(buf, len, ssl != NULL, &m))
            break;
    }
    *can_reuse = m.can_reuse;
    if (!len) {
        free(buf);
        return NULL;
    }
    *out_len = len;
    return buf;
}

static char *prpl_http_unchunk(const char *src, size_t len, size_t *out_len) {
    char *dst = prpl_rt_alloc(len + 1u);
    size_t pos = 0;
    size_t out = 0;
    while (pos < len) {
        const char *eol = memchr(src + pos, '\n', len - pos);
        if (!eol)
            break;
        size_t chunk = (size_t)strtoull(src + pos, NULL, 16);
        pos = (size_t)(eol - src) + 1u;
        if (!chunk || pos + chunk > len)
            break;
        memcpy(dst + out, src + pos, chunk);
        out += chunk;
        pos += chunk;
        if (pos + 2u <= len && src[pos] == '\r' && src[pos + 1u] == '\n')
            pos += 2u;
    }
    dst[out] = '\0';
    *out_len = out;
    return dst;
}

static prpl_val_t prpl_http_parse_reply(const char *raw, size_t len, const char *url) {
    const char *sep = strstr(raw, "\r\n\r\n");
    const char *fl_end = strstr(raw, "\r\n");
    if (!sep || !fl_end || sep < fl_end)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    const char *sp = memchr(raw, ' ', (size_t)(fl_end - raw));
    if (!sp || sp + 4 > fl_end)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    char code_buf[4] = {sp[1], sp[2], sp[3], '\0'};
    int64_t status = strtoll(code_buf, NULL, 10);
    if (status < 100 || status > 599)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t hdrs = prpl_http_headers(fl_end, sep);
    prpl_val_t te = pv_rec_get_field(hdrs, "transfer-encoding");
    const char *body_start = sep + 4u;
    size_t body_len = len - (size_t)(body_start - raw);
    char *body = NULL;
    if (te.tag == PV_TEXT && te.as.s && strstr(te.as.s, "chunked")) {
        size_t decoded_len = 0;
        body = prpl_http_unchunk(body_start, body_len, &decoded_len);
    } else {
        body = prpl_rt_alloc(body_len + 1u);
        memcpy(body, body_start, body_len);
        body[body_len] = '\0';
    }
    prpl_val_t resp = pv_rec_new();
    pv_rec_set_mut(resp.as.rec, "status", pv_int(status));
    pv_rec_set_mut(resp.as.rec, "body", pv_text(body));
    pv_rec_set_mut(resp.as.rec, "headers", hdrs);
    pv_rec_set_mut(resp.as.rec, "url", pv_text(url ? url : ""));
    return resp;
}

static char *prpl_build_req_wire(const char *method, const prpl_http_target *t, prpl_val_t headers,
                                 const char *body, size_t blen, bool keep_alive, size_t *out_len) {
    prpl_sbuf_t sb = {0};
    char line[PRPL_HTTP_TARGET + 384u];
    int n = snprintf(line, sizeof(line), "%s %s HTTP/1.1\r\nHost: %s:%s\r\nConnection: %s\r\n",
                     method, t->path, t->host, t->port, keep_alive ? "keep-alive" : "close");
    if (n <= 0)
        return NULL;
    sb_append_n(&sb, line, (size_t)n);
    if (blen > 0) {
        int cn = snprintf(line, sizeof(line), "Content-Length: %zu\r\n", blen);
        if (cn > 0)
            sb_append_n(&sb, line, (size_t)cn);
    }
    if (headers.tag == PV_REC && headers.as.rec) {
        for (int64_t i = 0; i < headers.as.rec->len; ++i) {
            const char *k = headers.as.rec->entries[i].key;
            const char *v = pv_to_str(headers.as.rec->entries[i].val);
            sb_append(&sb, k);
            sb_append_n(&sb, ": ", 2);
            sb_append(&sb, v);
            sb_append_n(&sb, "\r\n", 2);
        }
    }
    sb_append_n(&sb, "\r\n", 2);
    if (blen > 0)
        sb_append_n(&sb, body, blen);
    *out_len = sb.len;
    return sb.data;
}

static bool prpl_http_open_tls(const prpl_http_target *t, int fd, void **ssl, void **ctx) {
    if (!t->is_tls)
        return true;
#if defined(__linux__)
    return prpl_tls_client_open(fd, t->host, ssl, ctx);
#else
    (void)fd;
    (void)ssl;
    (void)ctx;
    return false;
#endif
}

static void prpl_http_finish_conn(const prpl_http_target *t, int fd, void *ssl, void *ctx,
                                  bool keep) {
#if defined(__linux__)
    if (ssl)
        prpl_tls_close(ssl, ctx);
#else
    (void)ssl;
    (void)ctx;
#endif
    if (keep)
        prpl_client_pool_put(t, fd);
    else
        close(fd);
}

static char *prpl_http_exchange_once(const prpl_http_target *t, const char *wire, size_t wlen,
                                     int64_t timeout_ms, bool pooled, size_t *raw_len) {
#if defined(__linux__)
    if (t->is_tls && !prpl_tls_init())
        return prpl_tls_sclient_exec(t->host, t->port, wire, wlen, raw_len);
#endif
    int fd = pooled ? prpl_client_pool_take(t) : -1;
    bool from_pool = fd >= 0;
    if (fd < 0)
        fd = prpl_http_connect(t, timeout_ms);
    if (fd < 0)
        return NULL;
    void *ssl = NULL;
    void *ctx = NULL;
    if (!prpl_http_open_tls(t, fd, &ssl, &ctx)) {
        close(fd);
        return NULL;
    }
    bool sent = ssl ? prpl_tls_write_all(ssl, wire, wlen) : prpl_http_send_all(fd, wire, wlen);
    bool can_reuse = false;
    char *raw = sent ? prpl_http_read_framed(fd, ssl, raw_len, &can_reuse) : NULL;
    prpl_http_finish_conn(t, fd, ssl, ctx, raw && can_reuse && !t->is_tls);
    if (!raw && from_pool)
        return prpl_http_exchange_once(t, wire, wlen, timeout_ms, false, raw_len);
    return raw;
}

static prpl_val_t prpl_http_request_live(const char *method, const char *url, prpl_val_t headers,
                                         const char *body, int64_t timeout_ms) {
    prpl_http_target target;
    if (!prpl_http_parse_url(url, &target))
        return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t blen = body ? strlen(body) : 0;
    size_t wlen = 0;
    char *wire = prpl_build_req_wire(method, &target, headers, body, blen, !target.is_tls, &wlen);
    if (!wire)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t raw_len = 0;
    char *raw = prpl_http_exchange_once(&target, wire, wlen, timeout_ms, !target.is_tls, &raw_len);
    if (!raw)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t reply = prpl_http_parse_reply(raw, raw_len, url);
    free(raw);
    return reply;
}

static const char *prpl_http_status_text(int64_t s) {
    static const struct {
        int64_t code;
        const char *text;
    } REASONS[] = {
        {200, "OK"},
        {201, "Created"},
        {202, "Accepted"},
        {204, "No Content"},
        {301, "Moved Permanently"},
        {302, "Found"},
        {303, "See Other"},
        {304, "Not Modified"},
        {307, "Temporary Redirect"},
        {308, "Permanent Redirect"},
        {400, "Bad Request"},
        {401, "Unauthorized"},
        {403, "Forbidden"},
        {404, "Not Found"},
        {500, "Internal Server Error"},
    };
    for (size_t i = 0; i < sizeof(REASONS) / sizeof(REASONS[0]); ++i) {
        if (REASONS[i].code == s)
            return REASONS[i].text;
    }
    return "";
}

static void prpl_fetch_resolve_loc(const char *base, const char *loc, char *out, size_t cap) {
    if (strncmp(loc, "http://", 7) == 0 || strncmp(loc, "https://", 8) == 0) {
        snprintf(out, cap, "%s", loc);
        return;
    }
    const char *p = strstr(base, "://");
    const char *slash = p ? strchr(p + 3, '/') : NULL;
    size_t olen = slash ? (size_t)(slash - base) : strlen(base);
    if (olen >= cap - 2u)
        olen = cap - 2u;
    memcpy(out, base, olen);
    out[olen] = '\0';
    snprintf(out + olen, cap - olen, "%s%s", loc[0] == '/' ? "" : "/", loc);
}

static prpl_val_t prpl_fetch_enrich(prpl_val_t resp, const char *final_url, bool redirected) {
    if (resp.tag != PV_REC || !resp.as.rec)
        return resp;
    prpl_val_t sv = pv_rec_get_field(resp, "status");
    int64_t st = sv.tag == PV_INT ? sv.as.i : 0;
    pv_rec_set_mut(resp.as.rec, "ok", pv_bool(st >= 200 && st <= 299));
    pv_rec_set_mut(resp.as.rec, "status_text", pv_text(prpl_rt_strdup(prpl_http_status_text(st))));
    pv_rec_set_mut(resp.as.rec, "url", pv_text(prpl_rt_strdup(final_url)));
    pv_rec_set_mut(resp.as.rec, "redirected", pv_bool(redirected));
    pv_rec_set_mut(resp.as.rec, "body_used", pv_bool(false));
    return resp;
}

typedef struct {
    const char *verb;
    const char *body;
    prpl_val_t headers;
    int64_t timeout;
    const char *redir_mode;
    int64_t max_redir;
} prpl_fetch_opts;

static prpl_fetch_opts prpl_fetch_parse_opts(prpl_val_t init) {
    prpl_fetch_opts o = {"GET", NULL, pv_null(), 5000, "follow", 10};
    if (init.tag != PV_REC || !init.as.rec)
        return o;
    prpl_val_t mv = pv_rec_get_field(init, "method");
    if (mv.tag == PV_TEXT && mv.as.s && mv.as.s[0])
        o.verb = mv.as.s;
    prpl_val_t bv = pv_rec_get_field(init, "body");
    if (bv.tag != PV_NULL)
        o.body = pv_to_str(bv);
    o.headers = pv_rec_get_field(init, "headers");
    prpl_val_t tv = pv_rec_get_field(init, "timeout_ms");
    if (tv.tag == PV_INT && tv.as.i > 0)
        o.timeout = tv.as.i;
    prpl_val_t rv = pv_rec_get_field(init, "redirect");
    if (rv.tag == PV_TEXT && rv.as.s && rv.as.s[0])
        o.redir_mode = rv.as.s;
    prpl_val_t mrv = pv_rec_get_field(init, "max_redirects");
    if (mrv.tag == PV_INT && mrv.as.i >= 0)
        o.max_redir = mrv.as.i;
    return o;
}

static const char *prpl_fetch_redir_loc(prpl_val_t resp, int64_t *out_status) {
    prpl_val_t sv = pv_rec_get_field(resp, "status");
    int64_t st = sv.tag == PV_INT ? sv.as.i : 0;
    *out_status = st;
    if (st != 301 && st != 302 && st != 303 && st != 307 && st != 308)
        return NULL;
    prpl_val_t hdrs = pv_rec_get_field(resp, "headers");
    if (hdrs.tag != PV_REC || !hdrs.as.rec)
        return NULL;
    prpl_val_t loc = pv_rec_get_field(hdrs, "location");
    return (loc.tag == PV_TEXT && loc.as.s && loc.as.s[0]) ? loc.as.s : NULL;
}

static prpl_val_t prpl_http_fetch_live(const char *url, prpl_val_t init) {
    prpl_fetch_opts o = prpl_fetch_parse_opts(init);
    char cur[2048];
    snprintf(cur, sizeof(cur), "%s", url);
    bool redirected = false;
    for (int64_t hop = 0; hop <= o.max_redir; ++hop) {
        prpl_val_t resp = prpl_http_request_live(o.verb, cur, o.headers, o.body, o.timeout);
        if (resp.tag != PV_REC || !resp.as.rec)
            return resp;
        int64_t st = 0;
        const char *loc = prpl_fetch_redir_loc(resp, &st);
        if (!loc || strcmp(o.redir_mode, "manual") == 0)
            return prpl_fetch_enrich(resp, cur, redirected);
        if (strcmp(o.redir_mode, "error") == 0 || hop == o.max_redir)
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        char next_url[2048];
        prpl_fetch_resolve_loc(cur, loc, next_url, sizeof(next_url));
        snprintf(cur, sizeof(cur), "%s", next_url);
        redirected = true;
        if (st == 301 || st == 302 || st == 303) {
            o.verb = "GET";
            o.body = NULL;
        }
    }
    return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_http_fetch_stream_live(const char *url, prpl_val_t init) {
    prpl_val_t resp = prpl_http_fetch_live(url, init);
    if (resp.tag != PV_REC || !resp.as.rec)
        return resp;
    prpl_val_t bv = pv_rec_get_field(resp, "body");
    const char *s = (bv.tag == PV_TEXT && bv.as.s) ? bv.as.s : "";
    prpl_val_t out = pv_list_new();
    const char *p = s;
    while (*p) {
        const char *nl = strchr(p, '\n');
        size_t len = nl ? (size_t)(nl - p) : strlen(p);
        if (len > 0u && p[len - 1u] == '\r')
            len--;
        char *line = (char *)prpl_rt_alloc(len + 1u);
        if (len > 0u)
            memcpy(line, p, len);
        line[len] = '\0';
        pv_list_push_mut(out.as.list, pv_text(line));
        if (!nl)
            break;
        p = nl + 1;
    }
    return out;
}

static prpl_val_t prpl_http_get_live(const char *url) {
    return prpl_http_request_live("GET", url, pv_null(), NULL, 2000);
}
#endif
