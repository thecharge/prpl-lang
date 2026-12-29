#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    bool is_tls;
    char host[256];
    char port[16];
    char path[PRPL_HTTP_TARGET + 1u];
} prpl_http_target;

typedef struct {
    int fd;
    pid_t helper;
    void *ssl, *ctx;
    int64_t since, timeout_ms;
    char *bundle;
    struct stat identity;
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

static void prpl_client_dispose(prpl_client_slot *slot) {
#if defined(__linux__)
    if (slot->ssl)
        prpl_tls_close(slot->ssl, slot->ctx);
    if (slot->helper > 0)
        prpl_tls_reap(slot->helper);
#endif
    if (slot->fd >= 0)
        close(slot->fd);
    free(slot->bundle);
    *slot = (prpl_client_slot){.fd = -1};
}

static void prpl_client_pool_clear(void) {
    if (!g_prpl_client_pool_init)
        return;
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i)
        prpl_client_dispose(&g_prpl_client_pool[i]);
    g_prpl_client_pool_init = false;
}

static bool prpl_client_trust_matches(const prpl_client_slot *slot, const char *bundle) {
    if (!bundle || !slot->bundle)
        return !bundle && !slot->bundle;
#ifdef __linux__
    struct stat now;
    const struct stat *prev = &slot->identity;
    return !strcmp(slot->bundle, bundle) && !stat(bundle, &now) && now.st_ino == prev->st_ino &&
           now.st_dev == prev->st_dev && now.st_mtim.tv_sec == prev->st_mtim.tv_sec &&
           now.st_mtim.tv_nsec == prev->st_mtim.tv_nsec && now.st_size == prev->st_size;
#else
    return false;
#endif
}

static bool prpl_client_pool_take(const prpl_http_target *t, const char *bundle,
                                  prpl_client_slot *out) {
    prpl_client_pool_ensure();
    int64_t now = pv_monotonic_now_ns();
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i) {
        prpl_client_slot *slot = &g_prpl_client_pool[i];
        if (slot->fd < 0)
            continue;
        if (now - slot->since >= PRPL_HTTP_IDLE * INT64_C(1000000000)) {
            prpl_client_dispose(slot);
            continue;
        }
        if (t->is_tls != (slot->ssl != NULL || slot->helper > 0) || strcmp(slot->host, t->host) ||
            strcmp(slot->port, t->port))
            continue;
        if (!prpl_client_trust_matches(slot, bundle)) {
            prpl_client_dispose(slot);
            continue;
        }
        *out = *slot;
        *slot = (prpl_client_slot){.fd = -1};
        return true;
    }
    return false;
}

static void prpl_client_pool_put(const prpl_http_target *t, prpl_client_slot *slot) {
    prpl_client_pool_ensure();
    prpl_client_slot *idle = &g_prpl_client_pool[0];
    for (size_t i = 0; i < PRPL_CLIENT_POOL_MAX; ++i) {
        prpl_client_slot *entry = &g_prpl_client_pool[i];
        if (entry->fd < 0) {
            idle = entry;
            break;
        }
        if (entry->since < idle->since)
            idle = entry;
    }
    // Let a recovered origin displace idle connections to the failover origin.
    if (idle->fd >= 0)
        prpl_client_dispose(idle);
    slot->since = pv_monotonic_now_ns();
    memcpy(slot->host, t->host, strlen(t->host) + 1);
    memcpy(slot->port, t->port, strlen(t->port) + 1);
    *idle = *slot;
}

static bool prpl_http_parse_host(const char *p, const char *end, prpl_http_target *out,
                                 const char **colon_out) {
    *colon_out = NULL;
    if (*p == '[') {
        const char *close_b = memchr(p + 1, ']', (size_t)(end - (p + 1)));
        if (!close_b)
            return false;
        size_t hlen = (size_t)(close_b - (p + 1));
        if (!hlen || hlen >= sizeof(out->host))
            return false;
        memcpy(out->host, p + 1, hlen);
        out->host[hlen] = '\0';
        if (close_b + 1 < end) {
            if (close_b[1] != ':')
                return false;
            *colon_out = close_b + 1;
        }
        return true;
    }
    const char *colon = memchr(p, ':', (size_t)(end - p));
    size_t hlen = colon ? (size_t)(colon - p) : (size_t)(end - p);
    if (!hlen || hlen >= sizeof(out->host))
        return false;
    memcpy(out->host, p, hlen);
    out->host[hlen] = '\0';
    *colon_out = colon;
    return true;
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
    const char *colon = NULL;
    if (!prpl_http_parse_host(p, end, out, &colon))
        return false;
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

static bool prpl_client_timeout(int fd, int64_t ms) {
    struct timeval tv = {.tv_sec = ms / 1000, .tv_usec = (ms % 1000) * 1000};
    return !setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv)) &&
           !setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
}

static int prpl_http_connect(const prpl_http_target *target, int64_t timeout_ms) {
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(target->host, target->port, &hints, &res) != 0 || !res)
        return -1;
    int64_t ms = timeout_ms > 0 ? timeout_ms : 2000;
    int fd = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0)
            continue;
        int yes = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
        if (prpl_client_timeout(s, ms) &&
            prpl_connect_nonblock(s, ai->ai_addr, ai->ai_addrlen, (int)ms)) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

#if defined(__linux__)
static ssize_t prpl_client_recv_ssl(prpl_client_slot *slot, char *buf, size_t cap) {
    int chunk = (int)(cap > 16384u ? 16384u : cap);
    for (;;) {
        int n = g_prpl_tls.ssl_read(slot->ssl, buf, chunk);
        if (n > 0)
            return (ssize_t)n;
        int err = g_prpl_tls.ssl_get_error ? g_prpl_tls.ssl_get_error(slot->ssl, n) : 0;
#if PRPL_ASYNC_FIBERS
        if (err == 2 && prpl_async_wait_fd(slot->fd, EPOLLIN, slot->timeout_ms))
            continue;
        if (err == 3 && prpl_async_wait_fd(slot->fd, EPOLLOUT, slot->timeout_ms))
            continue;
#else
        (void)err;
#endif
        return (ssize_t)n;
    }
}
#endif

static ssize_t prpl_client_recv(prpl_client_slot *slot, char *buf, size_t cap) {
    int fd = slot->fd;
#if defined(__linux__)
    if (slot->ssl)
        return prpl_client_recv_ssl(slot, buf, cap);
#endif
#if PRPL_ASYNC_FIBERS
    if (g_prpl_reactor && g_prpl_reactor->current) {
        for (;;) {
            ssize_t n = recv(fd, buf, cap, MSG_DONTWAIT);
            if (n >= 0)
                return n;
            if (errno == EINTR)
                continue;
            if ((errno == EAGAIN || errno == EWOULDBLOCK) &&
                prpl_async_wait_fd(fd, EPOLLIN, slot->timeout_ms))
                continue;
            return -1;
        }
    }
#endif
    return recv(fd, buf, cap, 0);
}

static int64_t prpl_find_content_length(const char *hdr, size_t hlen) {
    const char *end = hdr + hlen;
    int64_t found = -1;
    for (const char *p = hdr; p < end;) {
        const char *eol = memchr(p, '\n', (size_t)(end - p));
        if (!eol || eol == p || eol[-1] != '\r')
            return -2;
        if (eol - p >= 16 && !strncasecmp(p, "content-length:", 15)) {
            size_t length = 0;
            if (found != -1 || prpl_http_length(p + 15, eol - 1, &length) || length > INT64_MAX)
                return -2;
            found = (int64_t)length;
        }
        p = eol + 1;
    }
    return found;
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

// Account separately for the response head, chunk framing and decoded body.
// Keep space for a terminator and the EOF probe on close-delimited replies.
static bool prpl_client_grow(char **buf, size_t *cap, size_t len, size_t expected) {
    const size_t limit = PRPL_HTTP_BODY + 2u * PRPL_HTTP_HEAD + 2u;
    if (len + 1u < *cap && expected < *cap)
        return true;
    if (*cap >= limit || expected >= limit)
        return false;
    size_t next = expected ? expected + 1u : (*cap) * 2u;
    if (next > limit)
        next = limit;
    char *grown = realloc(*buf, next);
    if (!grown)
        return false;
    *buf = grown;
    *cap = next;
    return true;
}

typedef struct {
    size_t head_end, decoded;
    int64_t content_len;
    size_t cursor;
    bool chunked, can_reuse, trailers, head_only;
} prpl_frame_meta;

typedef enum { FRAME_MORE, FRAME_READY, FRAME_INVALID } prpl_frame_result;

static prpl_frame_result prpl_chunk_end(const char *buf, size_t len, prpl_frame_meta *m) {
    while (m->cursor < len) {
        const char *start = buf + m->cursor;
        const char *end = strstr(start, "\r\n");
        if (!end)
            return FRAME_MORE;
        size_t body = (size_t)(end - buf) + 2;
        if (body - m->head_end - m->decoded > PRPL_HTTP_HEAD)
            return FRAME_INVALID;
        if (m->trailers) {
            if (start == end)
                return body == len ? FRAME_READY : FRAME_INVALID;
            m->cursor = body;
            continue;
        }
        char *after;
        unsigned long long n = strtoull(start, &after, 16);
        if (after == start || after > end || (after != end && *after != ';') ||
            n > PRPL_HTTP_BODY - m->decoded)
            return FRAME_INVALID;
        if (!n) {
            m->trailers = true;
            m->cursor = body;
            continue;
        }
        size_t next = body + (size_t)n;
        if (next + 2 > len)
            return FRAME_MORE;
        if (memcmp(buf + next, "\r\n", 2))
            return FRAME_INVALID;
        m->decoded += (size_t)n;
        m->cursor = next + 2;
    }
    return FRAME_MORE;
}

static bool prpl_client_no_body(const char *buf, bool head) {
    return head || !memcmp(buf + 9, "204", 3) || !memcmp(buf + 9, "304", 3);
}

static bool prpl_client_status(const char *buf, size_t size) {
    return size >= 14 && size <= PRPL_HTTP_HEAD && !strncmp(buf, "HTTP/1.", 7) &&
           (buf[7] == '0' || buf[7] == '1') && buf[8] == ' ' && buf[9] >= '2' && buf[9] <= '5' &&
           buf[10] >= '0' && buf[10] <= '9' && buf[11] >= '0' && buf[11] <= '9' &&
           (buf[12] == ' ' || buf[12] == '\r');
}

static prpl_frame_result prpl_fixed_end(size_t size, int64_t expected) {
    if (expected > PRPL_HTTP_BODY || size > PRPL_HTTP_BODY)
        return FRAME_INVALID;
    if (expected < 0 || size < (uint64_t)expected)
        return FRAME_MORE;
    return size == (uint64_t)expected ? FRAME_READY : FRAME_INVALID;
}

static prpl_frame_result prpl_frame_complete(const char *buf, size_t len, prpl_frame_meta *m) {
    if (!m->head_end) {
        const char *sep = strstr(buf, "\r\n\r\n");
        if (!sep)
            return len >= PRPL_HTTP_HEAD ? FRAME_INVALID : FRAME_MORE;
        m->cursor = m->head_end = (size_t)(sep - buf) + 4u;
        if (!prpl_client_status(buf, m->head_end))
            return FRAME_INVALID;
        m->content_len = prpl_find_content_length(buf, m->head_end);
        m->chunked = prpl_has_header_token(buf, m->head_end, "transfer-encoding:", "chunked");
        if (m->content_len < -1 || (m->chunked && m->content_len != -1))
            return FRAME_INVALID;
        m->can_reuse =
            buf[7] == '1' && !prpl_has_header_token(buf, m->head_end, "connection:", "close");
        if (prpl_client_no_body(buf, m->head_only)) {
            m->chunked = false;
            m->content_len = 0;
        }
    }
    if (m->chunked)
        return prpl_chunk_end(buf, len, m);
    return prpl_fixed_end(len - m->head_end, m->content_len);
}

static bool prpl_client_delimited_by_close(const prpl_frame_meta *m) {
    return m->head_end && m->content_len < 0 && !m->chunked;
}

static char *prpl_http_read_framed(prpl_client_slot *slot, size_t *out_len, bool *can_reuse,
                                   bool head_only, bool *stale) {
    size_t cap = 4096u;
    size_t len = 0;
    char *buf = malloc(cap);
    if (!buf)
        return NULL;
    prpl_frame_meta m = {.content_len = -1, .head_only = head_only};
    for (;;) {
        size_t expected = m.content_len >= 0 ? m.head_end + (size_t)m.content_len : 0;
        if (!prpl_client_grow(&buf, &cap, len, expected)) {
            free(buf);
            return NULL;
        }
        ssize_t n = prpl_client_recv(slot, buf + len, cap - len - 1u);
        if (n < 0) {
            if (!slot->ssl && errno == EINTR)
                continue;
            *stale = !len && errno == ECONNRESET;
            free(buf);
            return NULL;
        }
        if (n == 0) {
            *stale = !len;
            if (!prpl_client_delimited_by_close(&m)) {
                free(buf);
                return NULL;
            }
            m.can_reuse = false;
            break;
        }
        len += (size_t)n;
        buf[len] = '\0';
        prpl_frame_result state = prpl_frame_complete(buf, len, &m);
        if (state == FRAME_INVALID) {
            free(buf);
            return NULL;
        }
        if (state == FRAME_READY)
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

static prpl_val_t prpl_http_parse_reply(const char *raw, size_t len, const char *url, bool base64) {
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
    const char *body_start = sep + 4u;
    size_t body_len = len - (size_t)(body_start - raw);
    const char *body = body_start;
    if (prpl_has_header_token(raw, (size_t)(body_start - raw), "transfer-encoding:", "chunked")) {
        body = prpl_http_unchunk(body_start, body_len, &body_len);
    } else if (!base64) {
        char *copy = prpl_rt_alloc(body_len + 1u);
        memcpy(copy, body_start, body_len);
        copy[body_len] = '\0';
        body = copy;
    }
    prpl_val_t resp = pv_rec_new();
    pv_rec_set_mut(resp.as.rec, "status", pv_int(status));
    prpl_val_t value =
        base64 ? pv_enc_b64_bytes(body, body_len, prpl_enc_b64_std, true) : pv_text(body);
    pv_rec_set_mut(resp.as.rec, "body", value);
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
    if (n <= 0 || (size_t)n >= sizeof(line))
        return NULL;
    sb_append_n(&sb, line, (size_t)n);
    if (blen > 0) {
        int cn = snprintf(line, sizeof(line), "Content-Length: %zu\r\n", blen);
        if (cn > 0)
            sb_append_n(&sb, line, (size_t)cn);
    }
    bool forward_trace = g_prpl_otel_mode && g_prpl_otel_depth > 0;
    if (headers.tag == PV_REC && headers.as.rec) {
        for (int64_t i = 0; i < headers.as.rec->len; ++i) {
            const char *k = headers.as.rec->entries[i].key;
            if (!strcasecmp(k, "traceparent"))
                forward_trace = false;
            const char *v = pv_to_str(headers.as.rec->entries[i].val);
            sb_append(&sb, k);
            sb_append_n(&sb, ": ", 2);
            sb_append(&sb, v);
            sb_append_n(&sb, "\r\n", 2);
        }
    }
    if (forward_trace) {
        char trace[56];
        prpl_otel_format_active_traceparent(trace, sizeof(trace));
        sb_append(&sb, "traceparent: ");
        sb_append(&sb, trace);
        sb_append_n(&sb, "\r\n", 2);
    }
    sb_append_n(&sb, "\r\n", 2);
    if (blen > 0)
        sb_append_n(&sb, body, blen);
    *out_len = sb.len;
    return sb.data;
}

static bool prpl_http_open_tls(const prpl_http_target *t, const char *bundle, int64_t timeout_ms,
                               prpl_client_slot *slot) {
#if defined(__linux__)
    if (*t->host == '.')
        return false;
    if (bundle) {
        if (stat(bundle, &slot->identity) || !S_ISREG(slot->identity.st_mode))
            return false;
        slot->bundle = strdup(bundle);
        if (!slot->bundle)
            return false;
    }
    if (prpl_tls_init()) {
        slot->fd = prpl_http_connect(t, timeout_ms);
        if (slot->fd < 0 ||
            !prpl_tls_client_open(slot->fd, t->host, bundle, &slot->ssl, &slot->ctx))
            return false;
    } else {
        slot->fd = prpl_tls_helper(t->host, t->port, bundle, &slot->helper);
        if (slot->fd < 0 || !prpl_client_timeout(slot->fd, timeout_ms))
            return false;
    }
    static _Thread_local bool registered;
    if (!g_prpl_is_worker_thread && !registered) {
        if (atexit(prpl_client_pool_clear))
            return false;
        registered = true;
    }
    return prpl_client_trust_matches(slot, bundle);
#else
    (void)t;
    (void)bundle;
    (void)timeout_ms;
    (void)slot;
    return false;
#endif
}

static bool prpl_client_connect(const prpl_http_target *t, const char *bundle, int64_t timeout_ms,
                                prpl_client_slot *slot) {
    if (!t->is_tls) {
        slot->fd = prpl_http_connect(t, timeout_ms);
        return slot->fd >= 0;
    }
    if (!prpl_http_open_tls(t, bundle, timeout_ms, slot)) {
        prpl_client_dispose(slot);
        return false;
    }
    return true;
}

static bool prpl_client_can_retry(const char *wire) {
    return !strncmp(wire, "GET ", 4) || !strncmp(wire, "HEAD ", 5);
}

static char *prpl_client_round_trip(const prpl_http_target *t, prpl_client_slot *slot,
                                    const char *wire, size_t wlen, size_t *raw_len, bool *stale) {
    bool sent = slot->ssl ? prpl_tls_write_all(slot->ssl, wire, wlen)
                          : prpl_http_send_all(slot->fd, wire, wlen);
    bool can_reuse = false;
    *stale = !sent && (errno == EPIPE || errno == ECONNRESET);
    char *raw =
        sent ? prpl_http_read_framed(slot, raw_len, &can_reuse, !strncmp(wire, "HEAD ", 5), stale)
             : NULL;
    if (raw && can_reuse)
        prpl_client_pool_put(t, slot);
    else
        prpl_client_dispose(slot);
    return raw;
}

static char *prpl_http_exchange_once(const prpl_http_target *t, const char *wire, size_t wlen,
                                     int64_t timeout_ms, bool pooled, size_t *raw_len) {
    const char *bundle = t->is_tls ? getenv(PRPL_ENV_HTTP_CA_FILE) : NULL;
    prpl_client_slot slot = {.fd = -1};
    bool from_pool = pooled && prpl_client_pool_take(t, bundle, &slot);
    if (!from_pool && !prpl_client_connect(t, bundle, timeout_ms, &slot))
        return NULL;
    if (from_pool && slot.timeout_ms != timeout_ms && !prpl_client_timeout(slot.fd, timeout_ms)) {
        prpl_client_dispose(&slot);
        return NULL;
    }
    slot.timeout_ms = timeout_ms;
    bool stale;
    char *raw = prpl_client_round_trip(t, &slot, wire, wlen, raw_len, &stale);
    // A missing response does not imply the server discarded the request.
    if (!raw && from_pool && stale && prpl_client_can_retry(wire))
        return prpl_http_exchange_once(t, wire, wlen, timeout_ms, false, raw_len);
    return raw;
}

static prpl_val_t prpl_http_exchange_body(const char *method, const char *url, prpl_val_t headers,
                                          const char *body, int64_t timeout_ms, bool base64) {
    prpl_http_target target;
    if (!prpl_http_parse_url(url, &target))
        return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t blen = body ? strlen(body) : 0;
    size_t wlen = 0;
    char *wire = prpl_build_req_wire(method, &target, headers, body, blen, true, &wlen);
    if (!wire)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t raw_len = 0;
    int64_t ms = timeout_ms < 100 ? 100 : (timeout_ms > INT_MAX ? INT_MAX : timeout_ms);
    char *raw = prpl_http_exchange_once(&target, wire, wlen, ms, true, &raw_len);
    if (!raw)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t reply = prpl_http_parse_reply(raw, raw_len, url, base64);
    free(raw);
    return reply;
}

static prpl_val_t prpl_http_request_live(const char *method, const char *url, prpl_val_t headers,
                                         const char *body, int64_t timeout_ms) {
    return prpl_http_exchange_body(method, url, headers, body, timeout_ms, false);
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
    pv_rec_set_mut(resp.as.rec, "status_text", pv_text(prpl_http_status_reason(st)));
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
    prpl_val_t mode = pv_rec_get_field(init, "response_base64");
    bool base64 = mode.tag == PV_BOOL && mode.as.b;
    char cur[2048];
    snprintf(cur, sizeof(cur), "%s", url);
    bool redirected = false;
    for (int64_t hop = 0; hop <= o.max_redir; ++hop) {
        prpl_val_t resp =
            prpl_http_exchange_body(o.verb, cur, o.headers, o.body, o.timeout, base64);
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
