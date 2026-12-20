/* g_prpl_http_mocks and g_prpl_snap_seq are declared in otel_types.c */

static const char *prpl_http_status_reason(int64_t code) {
    switch (code) {
    case 200:
        return "OK";
    case 201:
        return "Created";
    case 204:
        return "No Content";
    case 400:
        return "Bad Request";
    case 401:
        return "Unauthorized";
    case 403:
        return "Forbidden";
    case 404:
        return "Not Found";
    case 405:
        return "Method Not Allowed";
    case 413:
        return "Payload Too Large";
    case 409:
        return "Conflict";
    case 501:
        return "Not Implemented";
    case 502:
        return "Bad Gateway";
    case 503:
        return "Service Unavailable";
    case 500:
        return "Internal Server Error";
    default:
        return "OK";
    }
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
static bool prpl_http_send_all(int fd, const char *buf, size_t len) {
    size_t sent = 0;
    while (sent < len) {
#ifdef MSG_NOSIGNAL
        ssize_t n = send(fd, buf + sent, len - sent, MSG_NOSIGNAL);
#else
        ssize_t n = send(fd, buf + sent, len - sent, 0);
#endif
        if (n < 0) {
            if (errno == EINTR)
                continue;
            return false;
        }
        if (n == 0)
            return false;
        sent += (size_t)n;
    }
    return true;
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
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0)
            continue;
        int one = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
        if (bind(s, ai->ai_addr, ai->ai_addrlen) == 0 && listen(s, 64) == 0) {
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
    prpl_val_t hdrs = pv_rec_new();
    if (fl_end) {
        const char *cur = fl_end + 2u;
        const char *hend = end;
        while (cur < hend) {
            const char *eol = strstr(cur, "\r\n");
            if (!eol || eol > hend)
                eol = hend;
            const char *col = memchr(cur, ':', (size_t)(eol - cur));
            if (col && col > cur) {
                size_t klen = (size_t)(col - cur);
                char *kbuf = (char *)prpl_rt_alloc(klen + 1u);
                for (size_t i = 0; i < klen; ++i) {
                    char ch = cur[i];
                    kbuf[i] = (ch >= 'A' && ch <= 'Z') ? (char)(ch + 32) : ch;
                }
                kbuf[klen] = '\0';
                const char *vs = prpl_http_value(col + 1u, eol);
                size_t vlen = (size_t)(eol - vs);
                char *vbuf = (char *)prpl_rt_alloc(vlen + 1u);
                memcpy(vbuf, vs, vlen);
                vbuf[vlen] = '\0';
                pv_rec_set_mut(hdrs.as.rec, kbuf, pv_text(vbuf));
            }
            cur = (eol < hend) ? (eol + 2u) : hend;
        }
    }

    return hdrs;
}

static prpl_val_t prpl_http_query_params(const char *query) {
    prpl_val_t params = pv_rec_new();
    const char *cur = query;
    while (cur && *cur) {
        const char *amp = strchr(cur, '&');
        const char *end = amp ? amp : cur + strlen(cur);
        const char *eq = memchr(cur, '=', (size_t)(end - cur));
        size_t klen = eq ? (size_t)(eq - cur) : (size_t)(end - cur);
        if (klen > 0) {
            char *kbuf = (char *)prpl_rt_alloc(klen + 1u);
            memcpy(kbuf, cur, klen);
            kbuf[klen] = '\0';
            const char *vstart = eq ? eq + 1u : end;
            size_t vlen = (size_t)(end - vstart);
            char *vbuf = (char *)prpl_rt_alloc(vlen + 1u);
            memcpy(vbuf, vstart, vlen);
            vbuf[vlen] = '\0';
            pv_rec_set_mut(params.as.rec, kbuf, pv_text(vbuf));
        }
        cur = amp ? amp + 1u : end;
    }
    return params;
}

static prpl_val_t prpl_http_request(const prpl_http_input *input, prpl_val_t body) {
    const char *buf = input->bytes;
    size_t hdr_end = input->header;
    char method[PRPL_HTTP_METHOD + 1u] = {0};
    char target[PRPL_HTTP_TARGET + 1u] = {0};
    // The framing pass checked both separators and lengths before dispatch.
    const char *fl_end = strstr(buf, "\r\n");
    const char *space = strchr(buf, ' ');
    const char *start = space + 1;
    memcpy(method, buf, (size_t)(space - buf));
    memcpy(target, start, (size_t)(strchr(start, ' ') - start));
    char *qmark = strchr(target, '?');
    const char *path_str = target;
    const char *query_str = "";
    if (qmark) {
        *qmark = '\0';
        query_str = qmark + 1;
    }

    prpl_val_t hdrs = prpl_http_headers(fl_end, buf + hdr_end - 4u);

    prpl_val_t req = pv_rec_new();
    pv_rec_set_mut(req.as.rec, "method", pv_text(prpl_rt_strdup(method)));
    pv_rec_set_mut(req.as.rec, "path", pv_text(prpl_rt_strdup(path_str)));
    pv_rec_set_mut(req.as.rec, "query", pv_text(prpl_rt_strdup(query_str)));
    pv_rec_set_mut(req.as.rec, "query_params", prpl_http_query_params(query_str));
    if (input->upload[0])
        pv_rec_set_mut(req.as.rec, "upload", pv_text(prpl_rt_strdup(input->upload)));
    pv_rec_set_mut(req.as.rec, "body", body);
    pv_rec_set_mut(req.as.rec, "headers", hdrs);

    return req;
}

static void prpl_http_send_response(int fd, char *head, size_t n, const char *body, size_t len) {
    struct iovec parts[] = {{.iov_base = head, .iov_len = n},
                            {.iov_base = (void *)body, .iov_len = len}};
    struct msghdr message = {.msg_iov = parts, .msg_iovlen = 2};
    int flags = 0;
#ifdef MSG_NOSIGNAL
    flags = MSG_NOSIGNAL;
#endif
    ssize_t written;
    do {
        written = sendmsg(fd, &message, flags);
    } while (written < 0 && errno == EINTR);
    if (written < 0)
        return;
    size_t sent = (size_t)written;
    if (sent < n && !prpl_http_send_all(fd, head + sent, n - sent))
        return;
    size_t offset = sent > n ? sent - n : 0;
    if (offset < len)
        prpl_http_send_all(fd, body + offset, len - offset);
}

typedef struct {
    int fd;
    char head[512];
    int length;
    const char *body;
    size_t size;
} prpl_http_output;

static void prpl_http_reply(void *context) {
    prpl_http_output *out = context;
    if (out->length > 0 && (size_t)out->length < sizeof(out->head))
        prpl_http_send_response(out->fd, out->head, (size_t)out->length, out->body, out->size);
}

static bool prpl_http_prepare_special(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                      bool reuse);

static bool prpl_http_hdr_has_crlf(const char *s) {
    for (; s && *s; ++s) {
        if (*s == '\r' || *s == '\n')
            return true;
    }
    return false;
}

static size_t prpl_http_append_headers(char *buf, size_t cap, size_t pos, prpl_val_t hv) {
    if (hv.tag != PV_REC || !hv.as.rec)
        return pos;
    for (int64_t i = 0; i < hv.as.rec->len; ++i) {
        const char *k = hv.as.rec->entries[i].key;
        const char *v = pv_to_str(hv.as.rec->entries[i].val);
        if (!k || !k[0] || !v || prpl_http_hdr_has_crlf(k) || prpl_http_hdr_has_crlf(v))
            continue;
        if (strcasecmp(k, "content-type") == 0 || strcasecmp(k, "content-length") == 0 ||
            strcasecmp(k, "connection") == 0)
            continue;
        int n = snprintf(buf + pos, cap - pos, "%s: %s\r\n", k, v);
        if (n > 0 && (size_t)n < cap - pos)
            pos += (size_t)n;
    }
    return pos;
}

static const char *prpl_http_header_ctype(prpl_val_t hv, const char *fallback) {
    if (hv.tag != PV_REC || !hv.as.rec)
        return fallback;
    for (int64_t i = 0; i < hv.as.rec->len; ++i) {
        const char *k = hv.as.rec->entries[i].key;
        if (k && strcasecmp(k, "content-type") == 0) {
            const char *v = pv_to_str(hv.as.rec->entries[i].val);
            if (v && v[0] && !prpl_http_hdr_has_crlf(v))
                return v;
        }
    }
    return fallback;
}

static void prpl_http_prepare(prpl_http_output *out, prpl_val_t resp, bool reuse) {
    int64_t status = 200;
    const char *ctype = "application/json";
    const char *rbody = "";
    prpl_val_t hv = pv_null();
    if (resp.tag == PV_REC && resp.as.rec) {
        prpl_val_t sv = pv_rec_get_field(resp, "status");
        if (sv.tag == PV_INT)
            status = sv.as.i;
        if (prpl_http_prepare_special(out, resp, status, reuse))
            return;
        prpl_val_t cv = pv_rec_get_field(resp, "content_type");
        if (cv.tag == PV_TEXT && cv.as.s && cv.as.s[0])
            ctype = cv.as.s;
        hv = pv_rec_get_field(resp, "headers");
        ctype = prpl_http_header_ctype(hv, ctype);
        prpl_val_t bv = pv_rec_get_field(resp, "body");
        if (bv.tag != PV_NULL)
            rbody = pv_to_str(bv);
    } else {
        ctype = "text/plain; charset=utf-8";
        rbody = pv_to_str(resp);
    }
    out->body = rbody;
    out->size = strlen(rbody);
    int head_n = snprintf(out->head, sizeof(out->head),
                          "HTTP/1.1 %" PRId64
                          " %s\r\nContent-Type: %s\r\nContent-Length: %zu\r\nConnection: %s\r\n",
                          status, prpl_http_status_reason(status), ctype, out->size,
                          reuse ? PRPL_HTTP_REUSE : "close");
    size_t pos = (head_n > 0 && (size_t)head_n < sizeof(out->head)) ? (size_t)head_n : 0;
    pos = prpl_http_append_headers(out->head, sizeof(out->head) - 2, pos, hv);
    out->head[pos++] = '\r';
    out->head[pos++] = '\n';
    out->head[pos] = '\0';
    out->length = (int)pos;
}

#endif
