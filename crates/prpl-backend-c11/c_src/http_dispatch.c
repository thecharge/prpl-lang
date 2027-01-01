/* g_prpl_http_mocks and g_prpl_snap_seq are declared in otel_types.c */

static const char *prpl_http_status_reason(int64_t code) {
    static const struct {
        int64_t code;
        const char *text;
    } reasons[] = {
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
        {405, "Method Not Allowed"},
        {409, "Conflict"},
        {413, "Payload Too Large"},
        {429, "Too Many Requests"},
        {500, "Internal Server Error"},
        {501, "Not Implemented"},
        {502, "Bad Gateway"},
        {503, "Service Unavailable"},
    };
    for (size_t i = 0; i < sizeof(reasons) / sizeof(reasons[0]); ++i) {
        if (reasons[i].code == code)
            return reasons[i].text;
    }
    return "";
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
static bool prpl_http_send_all(int fd, const char *buf, size_t len) {
    size_t sent = 0;
    int64_t deadline = 0;
    while (sent < len) {
#ifdef MSG_NOSIGNAL
        ssize_t n = send(fd, buf + sent, len - sent, MSG_NOSIGNAL);
#else
        ssize_t n = send(fd, buf + sent, len - sent, 0);
#endif
        if (n < 0) {
            if (errno == EINTR)
                continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                int64_t now = pv_monotonic_now_ns();
                if (!deadline)
                    deadline = now + PRPL_HTTP_IDLE * INT64_C(1000000000);
                int64_t left = deadline - now;
                if (left <= 0)
                    return false;
                int ms = (int)((left + 999999) / 1000000);
                struct pollfd pfd = {.fd = fd, .events = POLLOUT};
                if (poll(&pfd, 1, ms) > 0)
                    continue;
            }
            return false;
        }
        if (n == 0)
            return false;
        sent += (size_t)n;
    }
    return true;
}

static void prpl_http_set_cloexec(int fd) {
    int flags = fcntl(fd, F_GETFD, 0);
    if (flags >= 0)
        (void)fcntl(fd, F_SETFD, flags | FD_CLOEXEC);
}

static const char *prpl_http_listen(const char *addr, int *srv) {
    const char *colon = strrchr(addr, ':');
    if (!colon || colon == addr || !colon[1]) {
        return PRPL_MSG_HTTP_ADDRESS_FORMAT;
    }
    char host[256];
    size_t hlen = (size_t)(colon - addr);
    if (hlen >= sizeof(host))
        return PRPL_MSG_HOST_TOO_LONG;
    memcpy(host, addr, hlen);
    host[hlen] = '\0';

    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, colon + 1, &hints, &res) != 0 || !res) {
        return PRPL_MSG_FAILED_TO_RESOLVE_BIND_ADDRESS;
    }
    *srv = -1;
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
        int one = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
        if (bind(s, ai->ai_addr, ai->ai_addrlen) == 0 && listen(s, SOMAXCONN) == 0) {
            *srv = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (*srv < 0)
        return PRPL_MSG_FAILED_TO_BIND_LISTEN_ON_ADDRESS;

    return NULL;
}

static const char *prpl_http_value(const char *p, const char *end) {
    while (p < end && (*p == ' ' || *p == '\t'))
        ++p;
    return p;
}

static prpl_val_t prpl_http_headers(const char *fl_end, const char *end) {
    prpl_val_t hdrs = {.tag = PV_REC, .as.rec = pv_rec_alloc(8)};
    if (fl_end) {
        const char *cur = fl_end + 2u;
        const char *hend = end;
        while (cur < hend) {
            const char *eol = memchr(cur, '\r', (size_t)(hend - cur));
            if (!eol || eol + 1u >= hend || eol[1] != '\n')
                eol = hend;
            const char *col = memchr(cur, ':', (size_t)(eol - cur));
            if (col && col > cur) {
                size_t klen = (size_t)(col - cur);
                const char *vs = prpl_http_value(col + 1u, eol);
                size_t vlen = (size_t)(eol - vs);
                char *pair = (char *)prpl_rt_alloc_raw(klen + 1u + vlen + 1u);
                for (size_t i = 0; i < klen; ++i) {
                    char ch = cur[i];
                    pair[i] = (ch >= 'A' && ch <= 'Z') ? (char)(ch + 32) : ch;
                }
                pair[klen] = '\0';
                char *vbuf = pair + klen + 1u;
                memcpy(vbuf, vs, vlen);
                vbuf[vlen] = '\0';
                pv_rec_set_mut(hdrs.as.rec, pair, pv_text(vbuf));
            }
            cur = (eol < hend) ? (eol + 2u) : hend;
        }
    }

    return hdrs;
}

static int prpl_query_hex(char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

static char *prpl_query_text(const char *p, const char *end) {
    char *result = prpl_rt_alloc((size_t)(end - p) + 1);
    size_t n = 0;
    while (p < end) {
        char c = *p++;
        if (c == '+') {
            c = ' ';
        } else if (c == '%') {
            if (end - p < 2)
                return NULL;
            int hi = prpl_query_hex(*p++), lo = prpl_query_hex(*p++);
            if (hi < 0 || lo < 0 || !(hi | lo))
                return NULL;
            c = (char)((hi << 4) | lo);
        }
        result[n++] = c;
    }
    result[n] = 0;
    return http_utf8((const unsigned char *)result, n) ? result : NULL;
}

static inline void prpl_http_rec_push(prpl_vrec_t *r, const char *k, prpl_val_t v) {
    r->entries[r->len++] = (prpl_kv_t){.key = k, .val = v};
}

static bool prpl_http_query_params(const char *cur, prpl_val_t req) {
    if (!*cur) {
        prpl_val_t empty_p = {.tag = PV_REC, .as.rec = pv_rec_alloc(0)};
        prpl_val_t empty_d = {.tag = PV_REC, .as.rec = pv_rec_alloc(0)};
        prpl_http_rec_push(req.as.rec, "query_params", empty_p);
        prpl_http_rec_push(req.as.rec, "query_duplicates", empty_d);
        return true;
    }
    prpl_val_t params = pv_rec_new(), duplicates = pv_rec_new();
    while (*cur) {
        const char *amp = strchr(cur, '&');
        const char *end = amp ? amp : cur + strlen(cur);
        const char *eq = memchr(cur, '=', (size_t)(end - cur));
        char *key = prpl_query_text(cur, eq ? eq : end);
        char *value = prpl_query_text(eq ? eq + 1 : end, end);
        if (!key || !value)
            return false;
        if (*key) {
            if (pv_record_lookup(params.as.rec, key))
                pv_rec_set_mut(duplicates.as.rec, key, pv_bool(true));
            pv_rec_set_mut(params.as.rec, key, pv_text(value));
        }
        cur = amp ? amp + 1u : end;
    }
    pv_rec_set_mut(req.as.rec, "query_params", params);
    pv_rec_set_mut(req.as.rec, "query_duplicates", duplicates);
    return true;
}

static const char *prpl_http_method_intern(const char *buf, size_t mlen) {
    if (mlen == 3u && !memcmp(buf, "GET", 3u))
        return "GET";
    if (mlen == 4u && !memcmp(buf, "POST", 4u))
        return "POST";
    char *copy = (char *)prpl_rt_alloc_raw(mlen + 1u);
    memcpy(copy, buf, mlen);
    copy[mlen] = '\0';
    return copy;
}

static char *prpl_http_copy_slice(const char *src, size_t len) {
    char *copy = (char *)prpl_rt_alloc_raw(len + 1u);
    memcpy(copy, src, len);
    copy[len] = '\0';
    return copy;
}

static bool prpl_http_parse_req_line(const char *buf, size_t hdr_end, const char **fl_end_out,
                                     size_t *mlen_out, const char **start_out, size_t *tlen_out) {
    const char *fl_end = memchr(buf, '\r', hdr_end);
    if (!fl_end || fl_end + 1u >= buf + hdr_end || fl_end[1] != '\n')
        return false;
    const char *space = memchr(buf, ' ', (size_t)(fl_end - buf));
    if (!space || space == buf || (size_t)(space - buf) > PRPL_HTTP_METHOD)
        return false;
    const char *start = space + 1;
    const char *space2 = memchr(start, ' ', (size_t)(fl_end - start));
    if (!space2 || space2 == start || (size_t)(space2 - start) > PRPL_HTTP_TARGET)
        return false;
    *fl_end_out = fl_end;
    *mlen_out = (size_t)(space - buf);
    *start_out = start;
    *tlen_out = (size_t)(space2 - start);
    return true;
}

static prpl_val_t prpl_http_request(const prpl_http_input *input, prpl_val_t body) {
    if (!input || input->header < 4u || input->header > PRPL_HTTP_HEAD)
        return pv_null();
    const char *buf = input->bytes;
    const char *fl_end = NULL;
    const char *start = NULL;
    size_t mlen = 0;
    size_t tlen = 0;
    if (!prpl_http_parse_req_line(buf, input->header, &fl_end, &mlen, &start, &tlen))
        return pv_null();
    const char *qmark = memchr(start, '?', tlen);
    size_t plen = qmark ? (size_t)(qmark - start) : tlen;
    const char *path_str = prpl_http_copy_slice(start, plen);
    const char *query_str = qmark ? prpl_http_copy_slice(qmark + 1, tlen - plen - 1u) : "";
    prpl_val_t hdrs = prpl_http_headers(fl_end, buf + input->header - 4u);
    prpl_val_t req = {.tag = PV_REC, .as.rec = pv_rec_alloc(8)};
    prpl_http_rec_push(req.as.rec, "method", pv_text(prpl_http_method_intern(buf, mlen)));
    prpl_http_rec_push(req.as.rec, "path", pv_text(path_str));
    prpl_http_rec_push(req.as.rec, "query", pv_text(query_str));
    if (!prpl_http_query_params(query_str, req))
        return pv_null();
    if (input->upload[0])
        prpl_http_rec_push(req.as.rec, "upload", pv_text(prpl_rt_strdup(input->upload)));
    prpl_http_rec_push(req.as.rec, "body", pv_share(body));
    prpl_http_rec_push(req.as.rec, "headers", hdrs);
    return req;
}

// A response can outlive the request arena. Only the unsent suffix crosses that boundary.
static bool prpl_http_hold(prpl_http_tail *tail, size_t size) {
    if (size > tail->limit || size > prpl_http_remaining() || !prpl_credit)
        return false;
    int64_t left = atomic_load(prpl_credit);
    for (unsigned i = 0; i < PRPL_MAX_BUDGET_RETRIES && left >= (int64_t)size; ++i) {
        if (!atomic_compare_exchange_weak(prpl_credit, &left, left - (int64_t)size))
            continue;
        tail->bytes = malloc(size);
        if (!tail->bytes) {
            prpl_refund((int64_t)size);
            return false;
        }
        tail->size = size;
        return true;
    }
    return false;
}

static void prpl_http_release_tail(prpl_http_tail *tail) {
    if (tail->bytes) {
        free(tail->bytes);
        prpl_refund((int64_t)tail->size);
        *tail = (prpl_http_tail){0};
    }
}

static int prpl_http_send_flags(void) {
    int flags = MSG_DONTWAIT;
#ifdef MSG_NOSIGNAL
    flags |= MSG_NOSIGNAL;
#endif
    return flags;
}

static bool prpl_http_send_response(int fd, char *head, size_t n, const char *body, size_t len,
                                    prpl_http_tail *tail) {
    struct iovec parts[] = {{.iov_base = head, .iov_len = n},
                            {.iov_base = (void *)body, .iov_len = len}};
    struct msghdr message = {.msg_iov = parts, .msg_iovlen = 2};
    ssize_t written;
    do {
        written = sendmsg(fd, &message, prpl_http_send_flags());
    } while (written < 0 && errno == EINTR);
    if (written < 0 && errno != EAGAIN && errno != EWOULDBLOCK)
        return false;
    size_t sent = written < 0 ? 0 : (size_t)written;
    if (sent == n + len)
        return true;
    if (!tail || !prpl_http_hold(tail, n + len - sent))
        return false;
    size_t header = sent < n ? n - sent : 0;
    if (header)
        memcpy(tail->bytes, head + sent, header);
    if (len)
        memcpy(tail->bytes + header, body + (sent > n ? sent - n : 0), tail->size - header);
    return true;
}

typedef struct {
    int fd;
    char head[4096];
    prpl_http_tail *tail;
    int length;
    const char *body;
    size_t size;
} prpl_http_output;

static bool prpl_http_send_single(int fd, const char *buf, size_t total, prpl_http_tail *tail) {
    ssize_t written;
    do {
#ifdef MSG_NOSIGNAL
        written = send(fd, buf, total, MSG_DONTWAIT | MSG_NOSIGNAL);
#else
        written = send(fd, buf, total, MSG_DONTWAIT);
#endif
    } while (written < 0 && errno == EINTR);
    if (written < 0 && errno != EAGAIN && errno != EWOULDBLOCK)
        return false;
    size_t sent = written < 0 ? 0 : (size_t)written;
    if (sent == total)
        return true;
    if (!tail || !prpl_http_hold(tail, total - sent))
        return false;
    memcpy(tail->bytes, buf + sent, total - sent);
    return true;
}

static void prpl_http_reply(void *context) {
    prpl_http_output *out = context;
    if (out->length < 0)
        return;
    bool sent = false;
    if (out->length > 0 && (size_t)out->length < sizeof(out->head)) {
        size_t n = (size_t)out->length;
        if (out->size <= sizeof(out->head) - n) {
            if (out->size)
                memcpy(out->head + n, out->body, out->size);
            sent = prpl_http_send_single(out->fd, out->head, n + out->size, out->tail);
        } else {
            sent = prpl_http_send_response(out->fd, out->head, n, out->body, out->size, out->tail);
        }
    }
    if (out->tail)
        out->tail->failed = !sent;
}

static bool prpl_http_prepare_special(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                      bool reuse);
static void prpl_http_prepare_stream(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                     prpl_val_t stream, bool reuse);

static bool prpl_http_hdr_has_crlf(const char *s) {
    for (; s && *s; ++s) {
        unsigned char c = (unsigned char)*s;
        if (c == '\r' || c == '\n' || (c < 0x20u && c != '\t') || c == 0x7Fu)
            return true;
    }
    return false;
}

static bool prpl_http_val_has_ctl(prpl_val_t v) {
    if (v.tag == PV_TEXT) {
        if (!v.as.s)
            return false;
        size_t len = pv_text_bytes(v);
        if (memchr(v.as.s, 0, len) != NULL)
            return true;
        return prpl_http_hdr_has_crlf(v.as.s);
    }
    return prpl_http_hdr_has_crlf(pv_to_str(v));
}

static bool prpl_http_reserved_header(const char *k) {
    char c = (char)(k[0] | 32);
    if (c == 'c')
        return !strcasecmp(k, "content-type") || !strcasecmp(k, "content-length") ||
               !strcasecmp(k, "connection");
    return c == 't' && !strcasecmp(k, "transfer-encoding");
}

static bool prpl_http_headers_valid(prpl_val_t hv) {
    if (hv.tag != PV_REC || !hv.as.rec)
        return true;
    for (int64_t i = 0; i < hv.as.rec->len; ++i) {
        const char *k = hv.as.rec->entries[i].key;
        if (!k || !k[0] || !prpl_http_key(k, k + strlen(k)))
            return false;
        if (prpl_http_val_has_ctl(hv.as.rec->entries[i].val))
            return false;
    }
    return true;
}

static size_t prpl_http_append_bytes(char *buf, size_t cap, size_t pos, const char *s, size_t n) {
    if (pos + n < cap) {
        memcpy(buf + pos, s, n);
        return pos + n;
    }
    return pos;
}

static size_t prpl_http_append_u64(char *buf, size_t cap, size_t pos, uint64_t v) {
    char tmp[24];
    size_t n = 0;
    do {
        tmp[n++] = (char)('0' + (v % 10u));
        v /= 10u;
    } while (v);
    if (pos + n >= cap)
        return pos;
    for (size_t i = 0; i < n; ++i)
        buf[pos + i] = tmp[n - 1u - i];
    return pos + n;
}

static size_t prpl_http_append_headers(char *buf, size_t cap, size_t pos, prpl_val_t hv) {
    if (hv.tag != PV_REC || !hv.as.rec)
        return pos;
    for (int64_t i = 0; i < hv.as.rec->len; ++i) {
        const char *k = hv.as.rec->entries[i].key;
        const char *v = pv_to_str(hv.as.rec->entries[i].val);
        if (!k || !k[0] || !v || prpl_http_reserved_header(k))
            continue;
        size_t klen = strlen(k);
        size_t vlen = strlen(v);
        if (pos + klen + 2u + vlen + 2u < cap) {
            memcpy(buf + pos, k, klen);
            pos += klen;
            buf[pos++] = ':';
            buf[pos++] = ' ';
            memcpy(buf + pos, v, vlen);
            pos += vlen;
            buf[pos++] = '\r';
            buf[pos++] = '\n';
        }
    }
    return pos;
}

static const char *prpl_http_header_ctype(prpl_val_t hv, const char *fallback) {
    if (hv.tag != PV_REC || !hv.as.rec)
        return fallback;
    for (int64_t i = 0; i < hv.as.rec->len; ++i) {
        const char *k = hv.as.rec->entries[i].key;
        if (k && (k[0] | 32) == 'c' && !strcasecmp(k, "content-type")) {
            const char *v = pv_to_str(hv.as.rec->entries[i].val);
            if (v && v[0] && !prpl_http_val_has_ctl(hv.as.rec->entries[i].val))
                return v;
        }
    }
    return fallback;
}

typedef struct {
    prpl_val_t status, ctype, headers, body, body_b64;
    bool has_b64, has_special;
} prpl_http_resp_scan;

static void prpl_http_scan_resp(const prpl_vrec_t *r, prpl_http_resp_scan *s) {
    *s = (prpl_http_resp_scan){.status = pv_null(),
                               .ctype = pv_null(),
                               .headers = pv_null(),
                               .body = pv_null(),
                               .body_b64 = pv_null()};
    for (int64_t i = 0; i < r->len; ++i) {
        const char *k = r->entries[i].key;
        prpl_val_t v = r->entries[i].val;
        if (!strcmp(k, "status"))
            s->status = v;
        else if (!strcmp(k, "content_type"))
            s->ctype = v;
        else if (!strcmp(k, "headers"))
            s->headers = v;
        else if (!strcmp(k, "body"))
            s->body = v;
        else if (!strcmp(k, "body_base64")) {
            s->body_b64 = v;
            s->has_b64 = true;
        } else if (!strcmp(k, "download") || !strcmp(k, "sse") || !strcmp(k, "stream") ||
                   !strcmp(k, "file")) {
            s->has_special = true;
        }
    }
}

static bool prpl_http_apply_body(prpl_http_output *out, const prpl_http_resp_scan *s) {
    if (!s->has_b64) {
        out->body = s->body.tag == PV_NULL ? "" : pv_to_str(s->body);
        out->size = s->body.tag == PV_TEXT ? pv_text_bytes(s->body) : strlen(out->body);
        return true;
    }
    if (s->body_b64.tag != PV_TEXT || !s->body_b64.as.s)
        return false;
    prpl_val_t raw = pv_enc_b64_decode_bytes(s->body_b64.as.s, false, false, &out->size);
    if (raw.tag != PV_TEXT)
        return false;
    out->body = raw.as.s;
    return true;
}

static bool prpl_http_apply_scan(prpl_http_output *out, const prpl_http_resp_scan *s,
                                 int64_t *status, const char **ctype, prpl_val_t *hv) {
    if (s->status.tag == PV_INT) {
        if (s->status.as.i < 100 || s->status.as.i > 599)
            return false;
        *status = s->status.as.i;
    }
    if (s->ctype.tag == PV_TEXT && s->ctype.as.s && s->ctype.as.s[0]) {
        if (prpl_http_val_has_ctl(s->ctype))
            return false;
        *ctype = s->ctype.as.s;
    }
    *hv = s->headers;
    if (!prpl_http_headers_valid(*hv))
        return false;
    *ctype = prpl_http_header_ctype(*hv, *ctype);
    return strlen(*ctype) <= sizeof(out->head) / 2u && prpl_http_apply_body(out, s);
}

static void prpl_http_prepare(prpl_http_output *out, prpl_val_t resp, bool reuse) {
    int64_t status = 200;
    const char *ctype = "application/json";
    prpl_val_t hv = pv_null();
    if (resp.tag == PV_STREAM && resp.as.stream) {
        prpl_http_prepare_stream(out, pv_null(), 200, resp, reuse);
        return;
    }
    if (resp.tag == PV_REC && resp.as.rec) {
        prpl_http_resp_scan scan;
        prpl_http_scan_resp(resp.as.rec, &scan);
        if (scan.has_special) {
            int64_t sp_st =
                (scan.status.tag == PV_INT && scan.status.as.i >= 100 && scan.status.as.i <= 599)
                    ? scan.status.as.i
                    : 200;
            if (prpl_http_prepare_special(out, resp, sp_st, reuse))
                return;
        }
        if (!prpl_http_apply_scan(out, &scan, &status, &ctype, &hv)) {
            hv = pv_null();
            status = 500;
            ctype = "text/plain";
            out->body = "";
            out->size = 0;
        }
    } else {
        ctype = "text/plain; charset=utf-8";
        out->body = pv_to_str(resp);
        out->size = strlen(out->body);
    }
    const char *reason = prpl_http_status_reason(status);
    const char *conn = reuse ? PRPL_HTTP_REUSE : "close";
    size_t cap = sizeof(out->head) - 2u;
    size_t pos = 0;
    pos = prpl_http_append_bytes(out->head, cap, pos, "HTTP/1.1 ", 9u);
    pos = prpl_http_append_u64(out->head, cap, pos, (uint64_t)status);
    pos = prpl_http_append_bytes(out->head, cap, pos, " ", 1u);
    pos = prpl_http_append_bytes(out->head, cap, pos, reason, strlen(reason));
    pos = prpl_http_append_bytes(out->head, cap, pos, "\r\nContent-Type: ", 16u);
    pos = prpl_http_append_bytes(out->head, cap, pos, ctype, strlen(ctype));
    pos = prpl_http_append_bytes(out->head, cap, pos, "\r\nContent-Length: ", 18u);
    pos = prpl_http_append_u64(out->head, cap, pos, (uint64_t)out->size);
    pos = prpl_http_append_bytes(out->head, cap, pos, "\r\nConnection: ", 14u);
    pos = prpl_http_append_bytes(out->head, cap, pos, conn, strlen(conn));
    pos = prpl_http_append_bytes(out->head, cap, pos, "\r\n", 2u);
    pos = prpl_http_append_headers(out->head, cap, pos, hv);
    out->head[pos++] = '\r';
    out->head[pos++] = '\n';
    out->head[pos] = '\0';
    out->length = (int)pos;
}

static bool prpl_http_val_immutable(prpl_val_t v) {
    switch (v.tag) {
    case PV_NULL:
    case PV_INT:
    case PV_UINT:
    case PV_WORD:
    case PV_FLOAT:
    case PV_DECIMAL:
    case PV_BOOL:
    case PV_TEXT:
    case PV_QTY:
        return true;
    default:
        return false;
    }
}

static bool prpl_http_closure_stateless(prpl_val_t handler) {
    if (handler.tag != PV_FN)
        return false;
    prpl_vrec_t *env = handler.as.cl.env;
    if (!env)
        return true;
    for (int64_t i = 0; i < env->len; ++i) {
        if (!prpl_http_val_immutable(env->entries[i].val))
            return false;
    }
    return true;
}

static bool prpl_http_server_is_stateless(prpl_val_t handler, prpl_http_limits limits) {
#ifdef PRPL_MODULE_HAS_BOARDS
    (void)handler;
    (void)limits;
    return false;
#else
    return limits.maintenance.tag != PV_FN && limits.inputs.tag != PV_FN &&
           limits.targets.tag != PV_FN && prpl_http_closure_stateless(handler);
#endif
}

static bool prpl_http_replay(prpl_val_t task, size_t limit) {
    if (task.tag != PV_FN)
        return true;
    for (size_t tick = 0; tick < limit; ++tick) {
        prpl_scope scope;
        prpl_scope_begin(&scope);
        prpl_val_t more = pv_call_val(task, 0, NULL);
        prpl_scope_end(&scope, pv_null(), more.tag == PV_BOOL);
        if (more.tag != PV_BOOL)
            return false;
        if (!more.as.b)
            return true;
    }
    return false;
}

static bool prpl_http_startup(prpl_val_t task) {
    if (prpl_in_maintenance || prpl_dispatch_depth)
        return false;
    prpl_in_maintenance = true;
    bool ok = prpl_http_replay(task, PRPL_MAX_DRAIN_TICKS);
    prpl_in_maintenance = false;
    return ok;
}

#endif
