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
#define PRPL_CLIENT_POOL_MAX 32u
static _Thread_local prpl_client_slot g_prpl_client_pool[PRPL_CLIENT_POOL_MAX];
static _Thread_local size_t g_prpl_client_pool_len = 0;
enum { PRPL_CLIENT_BUF_CAP = 4096u, PRPL_CLIENT_BUF_CACHE_MAX = 32 };
static _Thread_local char *g_prpl_client_buf_cache[PRPL_CLIENT_BUF_CACHE_MAX];
static _Thread_local size_t g_prpl_client_buf_cache_len = 0;
static char *prpl_client_buf_take(void) {
    return g_prpl_client_buf_cache_len ? g_prpl_client_buf_cache[--g_prpl_client_buf_cache_len]
                                       : malloc(PRPL_CLIENT_BUF_CAP);
}
static void prpl_client_buf_put(char *buf, size_t cap) {
    if (!buf)
        return;
    if (cap == PRPL_CLIENT_BUF_CAP && g_prpl_client_buf_cache_len < PRPL_CLIENT_BUF_CACHE_MAX)
        g_prpl_client_buf_cache[g_prpl_client_buf_cache_len++] = buf;
    else
        free(buf);
}
static void prpl_client_buf_cache_clear(void) {
    while (g_prpl_client_buf_cache_len)
        free(g_prpl_client_buf_cache[--g_prpl_client_buf_cache_len]);
}
static void prpl_client_dispose(prpl_client_slot *slot) {
#if defined(__linux__)
    if (slot->ssl)
        prpl_tls_close(slot->ssl, slot->ctx);
    if (slot->helper > 0)
        prpl_tls_reap(slot->helper);
#endif
    if (slot->fd >= 0) {
        prpl_reactor_forget_fd(slot->fd);
        close(slot->fd);
    }
    free(slot->bundle);
    *slot = (prpl_client_slot){.fd = -1};
}
static void prpl_client_pool_clear(void) {
    prpl_client_buf_cache_clear();
    for (size_t i = 0; i < g_prpl_client_pool_len; ++i)
        prpl_client_dispose(&g_prpl_client_pool[i]);
    g_prpl_client_pool_len = 0;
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
static void prpl_client_pool_remove(size_t idx) {
    size_t last = --g_prpl_client_pool_len;
    if (idx != last)
        g_prpl_client_pool[idx] = g_prpl_client_pool[last];
}
static void prpl_client_copy_slot(prpl_client_slot *dst, const prpl_client_slot *src, bool is_tls) {
    if (is_tls) {
        *dst = *src;
        return;
    }
    dst->fd = src->fd;
    dst->helper = 0;
    dst->ssl = dst->ctx = dst->bundle = NULL;
    dst->since = src->since;
    dst->timeout_ms = src->timeout_ms;
}
static bool prpl_client_pool_take(const prpl_http_target *t, const char *bundle,
                                  prpl_client_slot *out) {
    if (!g_prpl_client_pool_len)
        return false;
    int64_t now = prpl_reactor_now_ns();
    for (size_t i = g_prpl_client_pool_len; i > 0; --i) {
        prpl_client_slot *slot = &g_prpl_client_pool[i - 1u];
        if (now - slot->since >= PRPL_HTTP_IDLE * INT64_C(1000000000)) {
            prpl_client_dispose(slot);
            prpl_client_pool_remove(i - 1u);
            continue;
        }
        bool is_tls = slot->ssl != NULL || slot->helper > 0;
        if (t->is_tls != is_tls || strcmp(slot->port, t->port) || strcmp(slot->host, t->host))
            continue;
        if (is_tls && !prpl_client_trust_matches(slot, bundle)) {
            prpl_client_dispose(slot);
            prpl_client_pool_remove(i - 1u);
            continue;
        }
        prpl_client_copy_slot(out, slot, is_tls);
        prpl_client_pool_remove(i - 1u);
        return true;
    }
    return false;
}
static void prpl_client_pool_put(const prpl_http_target *t, prpl_client_slot *slot) {
    prpl_client_slot *idle = NULL;
    if (g_prpl_client_pool_len < PRPL_CLIENT_POOL_MAX) {
        idle = &g_prpl_client_pool[g_prpl_client_pool_len++];
    } else {
        idle = &g_prpl_client_pool[0];
        for (size_t i = 1; i < PRPL_CLIENT_POOL_MAX; ++i)
            if (g_prpl_client_pool[i].since < idle->since)
                idle = &g_prpl_client_pool[i];
        prpl_client_dispose(idle);
    }
    slot->since = prpl_reactor_now_ns();
    prpl_client_copy_slot(idle, slot, slot->ssl != NULL || slot->helper > 0);
    memcpy(idle->host, t->host, strlen(t->host) + 1u);
    memcpy(idle->port, t->port, strlen(t->port) + 1u);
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
static bool prpl_http_no_ctl_space(const char *s, size_t len) {
    for (size_t i = 0u; i < len; ++i)
        if ((unsigned char)s[i] <= 0x20u || (unsigned char)s[i] >= 0x7Fu)
            return false;
    return true;
}
static bool prpl_http_valid_port(const char *s, size_t len) {
    if (!len || len > 5u)
        return false;
    uint32_t v = 0u;
    for (size_t i = 0u; i < len; ++i) {
        if (s[i] < '0' || s[i] > '9')
            return false;
        v = v * 10u + (uint32_t)(s[i] - '0');
    }
    return v >= 1u && v <= 65535u;
}
static bool prpl_http_valid_host_chars(const char *s, size_t len) {
    if (!len || !prpl_http_no_ctl_space(s, len))
        return false;
    for (size_t i = 0u; i < len; ++i)
        if (s[i] == '/' || s[i] == '?' || s[i] == '#' || s[i] == '@')
            return false;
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
    const char *hash = strchr(p, '#');
    size_t rest_len = hash ? (size_t)(hash - p) : strlen(p);
    const char *slash = memchr(p, '/', rest_len);
    const char *end = slash ? slash : p + rest_len;
    const char *colon = NULL;
    if (!prpl_http_parse_host(p, end, out, &colon) ||
        !prpl_http_valid_host_chars(out->host, strlen(out->host)))
        return false;
    if (colon) {
        size_t plen = (size_t)(end - (colon + 1));
        if (!plen || plen >= sizeof(out->port) || !prpl_http_valid_port(colon + 1, plen))
            return false;
        memcpy(out->port, colon + 1, plen);
        out->port[plen] = '\0';
    } else {
        const char *def = out->is_tls ? "443" : "80";
        memcpy(out->port, def, strlen(def) + 1u);
    }
    if (slash) {
        size_t path_len = (size_t)((p + rest_len) - slash);
        if (path_len >= sizeof(out->path) || !prpl_http_no_ctl_space(slash, path_len))
            return false;
        memcpy(out->path, slash, path_len);
        out->path[path_len] = '\0';
    } else {
        memcpy(out->path, "/", 2u);
    }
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
#ifdef SOCK_CLOEXEC
        int s = socket(ai->ai_family, ai->ai_socktype | SOCK_CLOEXEC, ai->ai_protocol);
#else
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
#endif
        if (s < 0)
            continue;
#ifndef SOCK_CLOEXEC
        prpl_http_set_cloexec(s);
#endif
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
                prpl_async_wait_fd_pooled(fd, slot->timeout_ms))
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
static bool prpl_header_value_has_token(const char *val, const char *end, const char *tok,
                                        size_t tlen) {
    while (val < end) {
        const char *comma = memchr(val, ',', (size_t)(end - val));
        const char *seg_end = comma ? comma : end;
        const char *a = val;
        const char *b = seg_end;
        while (a < b && (*a == ' ' || *a == '\t'))
            ++a;
        while (b > a && (b[-1] == ' ' || b[-1] == '\t' || b[-1] == '\r'))
            --b;
        if ((size_t)(b - a) == tlen && strncasecmp(a, tok, tlen) == 0)
            return true;
        val = comma ? comma + 1 : end;
    }
    return false;
}
static bool prpl_has_header_token(const char *hdr, size_t hlen, const char *name, const char *tok) {
    size_t nlen = strlen(name);
    size_t tlen = strlen(tok);
    const char *p = hdr;
    const char *end = hdr + hlen;
    while (p < end) {
        const char *eol = memchr(p, '\n', (size_t)(end - p));
        size_t n = eol ? (size_t)(eol - p) : (size_t)(end - p);
        if (n > nlen && strncasecmp(p, name, nlen) == 0 &&
            prpl_header_value_has_token(p + nlen, p + n, tok, tlen))
            return true;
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
static bool prpl_http_parse_hex_size(const char *start, const char *end, size_t max_val,
                                     size_t *out) {
    const char *p = start;
    size_t acc = 0u;
    size_t digits = 0u;
    while (p < end) {
        int d = prpl_query_hex(*p);
        if (d < 0)
            break;
        if (acc > (max_val - (size_t)d) / 16u)
            return false;
        acc = acc * 16u + (size_t)d;
        ++digits;
        ++p;
    }
    if (digits == 0u || (p != end && *p != ';'))
        return false;
    *out = acc;
    return true;
}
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
        size_t n = 0u;
        if (!prpl_http_parse_hex_size(start, end, PRPL_HTTP_BODY - m->decoded, &n))
            return FRAME_INVALID;
        if (!n) {
            m->trailers = true;
            m->cursor = body;
            continue;
        }
        size_t next = body + n;
        if (next + 2 > len)
            return FRAME_MORE;
        if (memcmp(buf + next, "\r\n", 2))
            return FRAME_INVALID;
        m->decoded += n;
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
static bool prpl_frame_scan_line(const char *p, const char *eol, prpl_frame_meta *m,
                                 bool *conn_close) {
    size_t n = (size_t)(eol - p);
    unsigned char c = n ? (unsigned char)p[0] | 0x20u : 0u;
    if (c == 'c') {
        if (n >= 16u && !strncasecmp(p, "content-length:", 15u)) {
            size_t length = 0;
            if (m->content_len != -1 || prpl_http_length(p + 15u, eol - 1, &length) ||
                length > INT64_MAX)
                return false;
            m->content_len = (int64_t)length;
        } else if (n > 11u && !strncasecmp(p, "connection:", 11u)) {
            *conn_close |= prpl_header_value_has_token(p + 11u, eol, "close", 5u);
        }
    } else if (c == 't' && n > 18u && !strncasecmp(p, "transfer-encoding:", 18u)) {
        m->chunked |= prpl_header_value_has_token(p + 18u, eol, "chunked", 7u);
    }
    return true;
}
static bool prpl_frame_scan_headers(const char *buf, prpl_frame_meta *m) {
    const char *end = buf + m->head_end;
    bool conn_close = false;
    const char *p = memchr(buf, '\n', m->head_end);
    if (!p || p == buf || p[-1] != '\r')
        return false;
    for (++p; p < end;) {
        const char *eol = memchr(p, '\n', (size_t)(end - p));
        if (!eol || eol == p || eol[-1] != '\r' || !prpl_frame_scan_line(p, eol, m, &conn_close))
            return false;
        p = eol + 1;
    }
    m->can_reuse = buf[7] == '1' && !conn_close;
    return !(m->chunked && m->content_len != -1);
}
static prpl_frame_result prpl_frame_complete(const char *buf, size_t len, prpl_frame_meta *m) {
    if (!m->head_end) {
        const char *sep = strstr(buf, "\r\n\r\n");
        if (!sep)
            return len >= PRPL_HTTP_HEAD ? FRAME_INVALID : FRAME_MORE;
        m->cursor = m->head_end = (size_t)(sep - buf) + 4u;
        if (!prpl_client_status(buf, m->head_end) || !prpl_frame_scan_headers(buf, m))
            return FRAME_INVALID;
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
static char *prpl_http_read_framed(prpl_client_slot *slot, size_t *out_len, size_t *out_cap,
                                   prpl_frame_meta *out_meta, bool *can_reuse, bool head_only,
                                   bool *stale) {
    size_t cap = PRPL_CLIENT_BUF_CAP;
    size_t len = 0;
    char *buf = prpl_client_buf_take();
    if (!buf)
        return NULL;
    prpl_frame_meta m = {.content_len = -1, .head_only = head_only};
    for (;;) {
        size_t expected = m.content_len >= 0 ? m.head_end + (size_t)m.content_len : 0;
        if (!prpl_client_grow(&buf, &cap, len, expected)) {
            prpl_client_buf_put(buf, cap);
            return NULL;
        }
        ssize_t n = prpl_client_recv(slot, buf + len, cap - len - 1u);
        if (n < 0) {
            if (!slot->ssl && errno == EINTR)
                continue;
            *stale = !len && errno == ECONNRESET;
            prpl_client_buf_put(buf, cap);
            return NULL;
        }
        if (n == 0) {
            *stale = !len;
            if (!prpl_client_delimited_by_close(&m)) {
                prpl_client_buf_put(buf, cap);
                return NULL;
            }
            m.can_reuse = false;
            break;
        }
        len += (size_t)n;
        buf[len] = '\0';
        prpl_frame_result state = prpl_frame_complete(buf, len, &m);
        if (state == FRAME_INVALID) {
            prpl_client_buf_put(buf, cap);
            return NULL;
        }
        if (state == FRAME_READY)
            break;
    }
    *can_reuse = m.can_reuse;
    if (!len) {
        prpl_client_buf_put(buf, cap);
        return NULL;
    }
    *out_len = len;
    *out_cap = cap;
    *out_meta = m;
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
static prpl_val_t prpl_http_parse_reply(const char *raw, size_t len, const prpl_frame_meta *meta,
                                        const char *url, bool base64) {
    if (meta->head_end < 14u || meta->head_end > len)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    const char *sep = raw + meta->head_end - 4u;
    const char *fl_end = memchr(raw, '\r', meta->head_end);
    if (!fl_end || fl_end > sep || fl_end < raw + 12u)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int64_t status =
        (int64_t)(raw[9] - '0') * 100 + (int64_t)(raw[10] - '0') * 10 + (int64_t)(raw[11] - '0');
    if (status < 100 || status > 599)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t hdrs = prpl_http_headers(fl_end, sep);
    const char *body_start = raw + meta->head_end;
    size_t body_len = len - meta->head_end;
    const char *body = body_start;
    if (meta->chunked) {
        body = prpl_http_unchunk(body_start, body_len, &body_len);
    } else if (!base64) {
        char *copy = prpl_rt_alloc_raw(body_len + 1u);
        memcpy(copy, body_start, body_len);
        copy[body_len] = '\0';
        body = copy;
    }
    prpl_val_t resp = {.tag = PV_REC, .as.rec = pv_rec_alloc(8)};
    prpl_val_t value =
        base64 ? pv_enc_b64_bytes(body, body_len, prpl_enc_b64_std, true) : pv_text(body);
    prpl_http_rec_push(resp.as.rec, "status", pv_int(status));
    prpl_http_rec_push(resp.as.rec, "body", value);
    prpl_http_rec_push(resp.as.rec, "headers", hdrs);
    prpl_http_rec_push(resp.as.rec, "url", pv_text(url ? url : ""));
    return resp;
}
static bool prpl_client_method_ok(const char *method) {
    size_t len = method && method[0] ? strlen(method) : 0u;
    return len > 0u && len <= PRPL_HTTP_METHOD && prpl_http_key(method, method + len);
}
static inline char *prpl_put_mem(char *p, const char *s, size_t n) {
    memcpy(p, s, n);
    return p + n;
}
static char *prpl_build_req_wire_fast(char *dst, size_t cap, const char *method,
                                      const prpl_http_target *t, bool keep_alive, size_t *out_len) {
    size_t mlen = strlen(method), plen = strlen(t->path), hlen = strlen(t->host),
           port_len = strlen(t->port), clen = keep_alive ? 10u : 5u;
    size_t total = mlen + plen + hlen + port_len + clen + 37u;
    if (total >= cap)
        return NULL;
    char *p = prpl_put_mem(dst, method, mlen);
    *p++ = ' ';
    p = prpl_put_mem(p, t->path, plen);
    p = prpl_put_mem(p, " HTTP/1.1\r\nHost: ", 17u);
    p = prpl_put_mem(p, t->host, hlen);
    *p++ = ':';
    p = prpl_put_mem(p, t->port, port_len);
    p = prpl_put_mem(p, "\r\nConnection: ", 14u);
    p = prpl_put_mem(p, keep_alive ? "keep-alive" : "close", clen);
    p = prpl_put_mem(p, "\r\n\r\n", 4u);
    *p = '\0';
    *out_len = total;
    return dst;
}
static bool prpl_build_req_headers(prpl_sbuf_t *sb, prpl_val_t headers, bool forward_trace) {
    if (headers.tag == PV_REC && headers.as.rec) {
        for (int64_t i = 0; i < headers.as.rec->len; ++i) {
            const char *k = headers.as.rec->entries[i].key;
            forward_trace &= !!strcasecmp(k, "traceparent");
            sb_append(sb, k);
            sb_append_n(sb, ": ", 2);
            sb_append(sb, pv_to_str(headers.as.rec->entries[i].val));
            sb_append_n(sb, "\r\n", 2);
        }
    }
    return forward_trace;
}
static char *prpl_build_req_wire_simple(char *fast_buf, size_t fast_cap, const char *method,
                                        const prpl_http_target *t, bool keep_alive,
                                        size_t *out_len) {
    if (fast_buf)
        return prpl_build_req_wire_fast(fast_buf, fast_cap, method, t, keep_alive, out_len);
    PRPL_UNINIT_IO_BUF char line[PRPL_HTTP_TARGET + 384u];
    if (!prpl_build_req_wire_fast(line, sizeof(line), method, t, keep_alive, out_len))
        return NULL;
    char *wire = prpl_rt_alloc_raw(*out_len + 1u);
    if (wire)
        memcpy(wire, line, *out_len + 1u);
    return wire;
}
static char *prpl_build_req_wire_into(char *fast_buf, size_t fast_cap, const char *method,
                                      const prpl_http_target *t, prpl_val_t headers,
                                      const char *body, size_t blen, bool keep_alive,
                                      size_t *out_len) {
    if (!prpl_client_method_ok(method) || !prpl_http_headers_valid(headers))
        return NULL;
    bool forward_trace = g_prpl_otel_mode && g_prpl_otel_depth > 0;
    if (!blen && !forward_trace && (headers.tag != PV_REC || !headers.as.rec))
        return prpl_build_req_wire_simple(fast_buf, fast_cap, method, t, keep_alive, out_len);
    prpl_sbuf_t sb = {0};
    PRPL_UNINIT_IO_BUF char line[PRPL_HTTP_TARGET + 384u];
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
    if (prpl_build_req_headers(&sb, headers, forward_trace)) {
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
static char *prpl_build_req_wire(const char *method, const prpl_http_target *t, prpl_val_t headers,
                                 const char *body, size_t blen, bool keep_alive, size_t *out_len) {
    return prpl_build_req_wire_into(NULL, 0, method, t, headers, body, blen, keep_alive, out_len);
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
    if (!t->is_tls)
        return (slot->fd = prpl_http_connect(t, timeout_ms)) >= 0;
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
                                    const char *wire, size_t wlen, size_t *raw_len, size_t *raw_cap,
                                    prpl_frame_meta *meta, bool *stale) {
    bool sent = slot->ssl ? prpl_tls_write_all(slot->ssl, wire, wlen)
                          : prpl_http_send_all(slot->fd, wire, wlen);
    bool can_reuse = false;
    *stale = !sent && (errno == EPIPE || errno == ECONNRESET);
    char *raw = sent ? prpl_http_read_framed(slot, raw_len, raw_cap, meta, &can_reuse,
                                             !strncmp(wire, "HEAD ", 5), stale)
                     : NULL;
    if (raw && can_reuse)
        prpl_client_pool_put(t, slot);
    else
        prpl_client_dispose(slot);
    return raw;
}
static char *prpl_http_exchange_once(const prpl_http_target *t, const char *wire, size_t wlen,
                                     int64_t timeout_ms, bool pooled, size_t *raw_len,
                                     size_t *raw_cap, prpl_frame_meta *meta) {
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
    char *raw = prpl_client_round_trip(t, &slot, wire, wlen, raw_len, raw_cap, meta, &stale);
    // A missing response does not imply the server discarded the request.
    if (!raw && from_pool && stale && prpl_client_can_retry(wire))
        return prpl_http_exchange_once(t, wire, wlen, timeout_ms, false, raw_len, raw_cap, meta);
    return raw;
}
static prpl_val_t prpl_http_exchange_body(const char *method, const char *url, prpl_val_t headers,
                                          const char *body, int64_t timeout_ms, bool base64) {
    PRPL_UNINIT_IO_BUF prpl_http_target target;
    if (!prpl_http_parse_url(url, &target))
        return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t blen = body ? strlen(body) : 0;
    size_t wlen = 0;
    PRPL_UNINIT_IO_BUF char fast_wire[PRPL_HTTP_TARGET + 384u];
    char *wire = prpl_build_req_wire_into(fast_wire, sizeof(fast_wire), method, &target, headers,
                                          body, blen, true, &wlen);
    if (!wire)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t raw_len = 0;
    size_t raw_cap = 0;
    prpl_frame_meta meta = {0};
    int64_t ms = timeout_ms < 100 ? 100 : (timeout_ms > INT_MAX ? INT_MAX : timeout_ms);
    char *raw = prpl_http_exchange_once(&target, wire, wlen, ms, true, &raw_len, &raw_cap, &meta);
    if (!raw)
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t reply = prpl_http_parse_reply(raw, raw_len, &meta, url, base64);
    prpl_client_buf_put(raw, raw_cap);
    return reply;
}
static prpl_val_t prpl_http_request_live(const char *method, const char *url, prpl_val_t headers,
                                         const char *body, int64_t timeout_ms) {
    return prpl_http_exchange_body(method, url, headers, body, timeout_ms, false);
}
static bool prpl_is_scheme_alpha(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
}
static bool prpl_is_scheme_char(unsigned char c) {
    return prpl_is_scheme_alpha(c) || (c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.';
}
static bool prpl_loc_has_scheme(const char *loc) {
    const char *p = loc;
    if (!prpl_is_scheme_alpha((unsigned char)*p))
        return false;
    while (*p && *p != ':' && *p != '/' && *p != '?' && *p != '#') {
        if (!prpl_is_scheme_char((unsigned char)*p))
            return false;
        ++p;
    }
    return *p == ':';
}
static bool prpl_fetch_resolve_rel(const char *base, const char *loc, char *out, size_t cap) {
    if (loc[0] == '/' && loc[1] == '/') {
        int n = snprintf(out, cap, "%s%s", strncmp(base, "https://", 8) ? "http:" : "https:", loc);
        return n > 0 && (size_t)n < cap;
    }
    const char *p = strstr(base, "://");
    const char *slash = p ? strchr(p + 3, '/') : NULL;
    size_t olen = slash ? (size_t)(slash - base) : strlen(base);
    if (olen >= cap)
        return false;
    memcpy(out, base, olen);
    int n = snprintf(out + olen, cap - olen, "%s%s", loc[0] == '/' ? "" : "/", loc);
    return n > 0 && olen + (size_t)n < cap;
}
static bool prpl_fetch_resolve_loc(const char *base, const char *loc, char *out, size_t cap) {
    if (!loc || !loc[0] || prpl_http_hdr_has_crlf(loc))
        return false;
    if (strncasecmp(loc, "http://", 7) == 0 || strncasecmp(loc, "https://", 8) == 0) {
        int n = snprintf(out, cap, "%s", loc);
        return n > 0 && (size_t)n < cap;
    }
    if (prpl_loc_has_scheme(loc))
        return false;
    return prpl_fetch_resolve_rel(base, loc, out, cap);
}
static bool prpl_http_same_origin(const char *a, const char *b) {
    PRPL_UNINIT_IO_BUF prpl_http_target ta, tb;
    return prpl_http_parse_url(a, &ta) && prpl_http_parse_url(b, &tb) && ta.is_tls == tb.is_tls &&
           strcasecmp(ta.host, tb.host) == 0 && strcmp(ta.port, tb.port) == 0;
}
static bool prpl_http_is_sensitive_header(const char *k) {
    return !strcasecmp(k, "authorization") || !strcasecmp(k, "proxy-authorization") ||
           !strcasecmp(k, "cookie") || !strcasecmp(k, "api-key");
}
static prpl_val_t prpl_http_strip_sensitive_headers(prpl_val_t headers) {
    if (headers.tag != PV_REC || !headers.as.rec)
        return headers;
    prpl_val_t filtered = pv_rec_new();
    for (int64_t i = 0; i < headers.as.rec->len; ++i) {
        const char *k = headers.as.rec->entries[i].key;
        if (k && !prpl_http_is_sensitive_header(k))
            pv_rec_set_mut(filtered.as.rec, k, headers.as.rec->entries[i].val);
    }
    return filtered;
}
static prpl_val_t prpl_fetch_enrich(prpl_val_t resp, const char *final_url, bool redirected) {
    if (resp.tag != PV_REC || !resp.as.rec)
        return resp;
    prpl_vrec_t *r = resp.as.rec;
    prpl_val_t sv = (r->len > 0 && !strcmp(r->entries[0].key, "status"))
                        ? r->entries[0].val
                        : pv_rec_get_field(resp, "status");
    int64_t st = sv.tag == PV_INT ? sv.as.i : 0;
    if (redirected)
        pv_rec_set_mut(r, "url", pv_text(prpl_rt_strdup(final_url)));
    bool fast = !r->map && r->len + 4 <= r->cap && !redirected;
    prpl_kv_t extra[4] = {{"ok", pv_bool(st >= 200 && st <= 299)},
                          {"status_text", pv_text(prpl_http_status_reason(st))},
                          {"redirected", pv_bool(redirected)},
                          {"body_used", pv_bool(false)}};
    for (size_t i = 0; i < 4u; ++i)
        if (fast)
            r->entries[r->len++] = extra[i];
        else
            pv_rec_set_mut(r, extra[i].key, extra[i].val);
    return resp;
}
typedef struct {
    const char *verb, *body, *redir_mode;
    prpl_val_t headers;
    int64_t timeout, max_redir;
    bool base64;
} prpl_fetch_opts;
static const char *prpl_nonempty_text(prpl_val_t v, const char *fallback) {
    return (v.tag == PV_TEXT && v.as.s && v.as.s[0]) ? v.as.s : fallback;
}
static void prpl_fetch_apply_opt(prpl_fetch_opts *o, const char *k, prpl_val_t v) {
    if (!strcmp(k, "timeout_ms"))
        o->timeout = (v.tag == PV_INT && v.as.i > 0) ? v.as.i : o->timeout;
    else if (!strcmp(k, "redirect"))
        o->redir_mode = prpl_nonempty_text(v, o->redir_mode);
    else if (!strcmp(k, "method"))
        o->verb = prpl_nonempty_text(v, o->verb);
    else if (!strcmp(k, "body"))
        o->body = v.tag != PV_NULL ? pv_to_str(v) : o->body;
    else if (!strcmp(k, "headers"))
        o->headers = v;
    else if (!strcmp(k, "max_redirects"))
        o->max_redir = (v.tag == PV_INT && v.as.i >= 0) ? v.as.i : o->max_redir;
    else if (!strcmp(k, "response_base64") && v.tag == PV_BOOL)
        o->base64 = v.as.b;
}
static prpl_fetch_opts prpl_fetch_parse_opts(prpl_val_t init) {
    prpl_fetch_opts o = {"GET", NULL, "follow", pv_null(), 5000, 10, false};
    if (init.tag != PV_REC || !init.as.rec)
        return o;
    for (int64_t i = 0; i < init.as.rec->len; ++i)
        prpl_fetch_apply_opt(&o, init.as.rec->entries[i].key, init.as.rec->entries[i].val);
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
    PRPL_UNINIT_IO_BUF char cur[2048];
    const char *cur_url = url;
    bool redirected = false;
    bool manual = strcmp(o.redir_mode, "manual") == 0;
    for (int64_t hop = 0; hop <= o.max_redir; ++hop) {
        prpl_val_t resp =
            prpl_http_exchange_body(o.verb, cur_url, o.headers, o.body, o.timeout, o.base64);
        if (resp.tag != PV_REC || !resp.as.rec)
            return resp;
        if (manual)
            return prpl_fetch_enrich(resp, cur_url, redirected);
        int64_t st = 0;
        const char *loc = prpl_fetch_redir_loc(resp, &st);
        if (!loc)
            return prpl_fetch_enrich(resp, cur_url, redirected);
        if (strcmp(o.redir_mode, "error") == 0 || hop == o.max_redir)
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        PRPL_UNINIT_IO_BUF char next_url[2048];
        if (!prpl_fetch_resolve_loc(cur_url, loc, next_url, sizeof(next_url)))
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        if (!prpl_http_same_origin(cur_url, next_url))
            o.headers = prpl_http_strip_sensitive_headers(o.headers);
        snprintf(cur, sizeof(cur), "%s", next_url);
        cur_url = cur;
        redirected = true;
        if (st == 301 || st == 302 || st == 303)
            o.verb = "GET", o.body = NULL;
    }
    return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_http_get_live(const char *url) {
    return prpl_http_exchange_body("GET", url, pv_null(), NULL, 2000, false);
}
#endif
