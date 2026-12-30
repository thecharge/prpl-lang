/* Ergonomic std/http response constructors, route parameter extraction,
 * and SSE / chunked stream wire formatters. */

static prpl_val_t prpl_http_json(int argc, const prpl_val_t *argv) {
    int64_t status = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 200;
    prpl_val_t body = pv_text("null");
    if (argc >= 2) {
        if (argv[1].tag == PV_TEXT) {
            body = argv[1];
        } else {
            prpl_sbuf_t sb = {0};
            pv_json_fmt_into(&sb, argv[1]);
            body = pv_text(sb.data ? sb.data : "null");
        }
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(status));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text("application/json"));
    pv_rec_set_mut(rec.as.rec, "body", body);
    return rec;
}

static prpl_val_t prpl_http_text(int argc, const prpl_val_t *argv) {
    int64_t status = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 200;
    const char *text = (argc >= 2) ? pv_to_str(argv[1]) : "";
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(status));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text("text/plain; charset=utf-8"));
    pv_rec_set_mut(rec.as.rec, "body", pv_text(text));
    return rec;
}

static prpl_val_t prpl_http_sse(int argc, const prpl_val_t *argv) {
    if (argc >= 1 && argv[0].tag == PV_REC && argv[0].as.rec &&
        pv_record_lookup(argv[0].as.rec, "sse")) {
        return argv[0];
    }
    prpl_val_t events = (argc >= 1) ? argv[0] : pv_list_new();
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text("text/event-stream"));
    pv_rec_set_mut(rec.as.rec, "sse", events);
    return rec;
}

static prpl_val_t prpl_http_stream(int argc, const prpl_val_t *argv) {
    if (argc >= 1 && argv[0].tag == PV_REC && argv[0].as.rec &&
        pv_record_lookup(argv[0].as.rec, "stream")) {
        return argv[0];
    }
    prpl_val_t chunks = (argc >= 1) ? argv[0] : pv_list_new();
    const char *ct = "application/octet-stream";
    if (argc >= 2 && argv[1].tag == PV_TEXT && argv[1].as.s && argv[1].as.s[0])
        ct = argv[1].as.s;
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text(ct));
    pv_rec_set_mut(rec.as.rec, "stream", chunks);
    return rec;
}

static const char *prpl_http_next_seg(const char *p, const char **end) {
    while (*p == '/')
        p++;
    if (!*p)
        return NULL;
    const char *q = p;
    while (*q && *q != '/')
        q++;
    *end = q;
    return p;
}

static prpl_val_t prpl_http_params_extract(const char *pattern, const char *path) {
    prpl_val_t rec = pv_rec_new();
    if (!pattern || !path)
        return rec;
    const char *pp = pattern;
    const char *sp = path;
    while (1) {
        const char *pe = NULL;
        const char *se = NULL;
        const char *ps = prpl_http_next_seg(pp, &pe);
        if (!ps)
            break;
        size_t plen = (size_t)(pe - ps);
        if (plen == 2 && ps[0] == '*' && ps[1] == '*') {
            while (*sp == '/')
                sp++;
            pv_rec_set_mut(rec.as.rec, "wildcard", pv_text(sp));
            break;
        }
        const char *ss = prpl_http_next_seg(sp, &se);
        if (!ss)
            break;
        size_t slen = (size_t)(se - ss);
        if (plen > 1 && ps[0] == ':' && !(plen == 4 && memcmp(ps, ":int", 4) == 0)) {
            char *k = (char *)prpl_rt_alloc(plen);
            memcpy(k, ps + 1, plen - 1);
            k[plen - 1] = '\0';
            char *v = (char *)prpl_rt_alloc(slen + 1);
            memcpy(v, ss, slen);
            v[slen] = '\0';
            pv_rec_set_mut(rec.as.rec, k, pv_text(v));
        }
        pp = pe;
        sp = se;
    }
    return rec;
}

static prpl_val_t prpl_http_with_params(int argc, const prpl_val_t *argv) {
    prpl_val_t rec = pv_rec_new();
    if (argc >= 1 && argv[0].tag == PV_REC)
        pv_rec_spread_mut(rec.as.rec, argv[0]);
    const char *pat = (argc >= 2 && argv[1].tag == PV_TEXT) ? argv[1].as.s : "";
    prpl_val_t pv = pv_rec_get_field(rec, "path");
    const char *path = (pv.tag == PV_TEXT && pv.as.s) ? pv.as.s : "";
    pv_rec_set_mut(rec.as.rec, "params", prpl_http_params_extract(pat, path));
    return rec;
}

static bool prpl_http_sse_field_ok(prpl_val_t v) {
    if (v.tag != PV_TEXT || !v.as.s || !v.as.s[0])
        return false;
    size_t len = pv_text_bytes(v);
    for (size_t i = 0u; i < len; ++i) {
        unsigned char c = (unsigned char)v.as.s[i];
        if (c == '\0' || c == '\r' || c == '\n' || c < 0x20u || c == 0x7Fu)
            return false;
    }
    return true;
}

static void prpl_http_append_sse_data(prpl_sbuf_t *sb, const char *data) {
    const char *p = data ? data : "";
    for (;;) {
        const char *q = p;
        while (*q && *q != '\r' && *q != '\n')
            ++q;
        sb_append_n(sb, "data: ", 6);
        sb_append_n(sb, p, (size_t)(q - p));
        if (*q == '\r' || *q == '\n') {
            sb_append_n(sb, "\n", 1);
            p = (*q == '\r' && q[1] == '\n') ? q + 2 : q + 1;
        } else {
            sb_append_n(sb, "\n\n", 2);
            break;
        }
    }
}

static void prpl_http_append_sse_item(prpl_sbuf_t *sb, prpl_val_t item) {
    if (item.tag == PV_REC && item.as.rec) {
        prpl_val_t id = pv_rec_get_field(item, "id");
        if (prpl_http_sse_field_ok(id)) {
            sb_append_n(sb, "id: ", 4);
            sb_append_n(sb, id.as.s, strlen(id.as.s));
            sb_append_n(sb, "\n", 1);
        }
        prpl_val_t ev = pv_rec_get_field(item, "event");
        if (prpl_http_sse_field_ok(ev)) {
            sb_append_n(sb, "event: ", 7);
            sb_append_n(sb, ev.as.s, strlen(ev.as.s));
            sb_append_n(sb, "\n", 1);
        }
        prpl_val_t data = pv_rec_get_field(item, "data");
        prpl_http_append_sse_data(sb, data.tag == PV_NULL ? "" : pv_to_str(data));
        return;
    }
    prpl_http_append_sse_data(sb, pv_to_str(item));
}

static const char *prpl_http_format_sse(prpl_val_t events, size_t *out_len) {
    prpl_sbuf_t sb = {0};
    if (events.tag == PV_STREAM && events.as.stream) {
        prpl_val_t cursor = pv_stream_open(events);
        prpl_val_t item;
        while (pv_stream_next(cursor.as.stream, &item))
            prpl_http_append_sse_item(&sb, item);
        pv_stream_finish(cursor);
    } else if (events.tag == PV_LIST && events.as.list) {
        for (int64_t i = 0; i < events.as.list->len; i++)
            prpl_http_append_sse_item(&sb, pv_at(events.as.list, i));
    } else {
        prpl_http_append_sse_item(&sb, events);
    }
    *out_len = sb.len;
    return sb.data ? sb.data : "";
}

static void prpl_http_append_chunk(prpl_sbuf_t *sb, prpl_val_t c) {
    char hex[32];
    const char *s = pv_to_str(c);
    size_t n = strlen(s);
    if (n == 0)
        return;
    int hl = snprintf(hex, sizeof(hex), "%zx\r\n", n);
    if (hl > 0)
        sb_append_n(sb, hex, (size_t)hl);
    sb_append_n(sb, s, n);
    sb_append_n(sb, "\r\n", 2);
}

static const char *prpl_http_format_chunked(prpl_val_t chunks, size_t *out_len) {
    prpl_sbuf_t sb = {0};
    if (chunks.tag == PV_STREAM && chunks.as.stream) {
        prpl_val_t cursor = pv_stream_open(chunks);
        prpl_val_t item;
        while (pv_stream_next(cursor.as.stream, &item))
            prpl_http_append_chunk(&sb, item);
        pv_stream_finish(cursor);
    } else if (chunks.tag == PV_LIST && chunks.as.list) {
        for (int64_t i = 0; i < chunks.as.list->len; i++)
            prpl_http_append_chunk(&sb, pv_at(chunks.as.list, i));
    } else if (chunks.tag != PV_NULL) {
        prpl_http_append_chunk(&sb, chunks);
    }
    sb_append_n(&sb, "0\r\n\r\n", 5);
    *out_len = sb.len;
    return sb.data ? sb.data : "0\r\n\r\n";
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
static bool prpl_http_send_chunk_item(int fd, prpl_val_t item) {
    const char *s = pv_to_str(item);
    size_t n = strlen(s);
    if (n == 0u)
        return true;
    char hex[32];
    int hl = snprintf(hex, sizeof(hex), "%zx\r\n", n);
    if (hl <= 0)
        return false;
    return prpl_http_send_all(fd, hex, (size_t)hl) && prpl_http_send_all(fd, s, n) &&
           prpl_http_send_all(fd, "\r\n", 2u);
}

static void prpl_http_stream_live_sse(prpl_http_output *out, int64_t status, prpl_val_t events) {
    int hlen =
        snprintf(out->head, sizeof(out->head),
                 "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: text/event-stream\r\nCache-Control: "
                 "no-cache\r\nConnection: close\r\n\r\n",
                 status, prpl_http_status_reason(status));
    bool ok = hlen > 0 && (size_t)hlen < sizeof(out->head) &&
              prpl_http_send_all(out->fd, out->head, (size_t)hlen);
    prpl_val_t cursor = pv_stream_open(events);
    prpl_val_t item;
    while (ok && pv_stream_next(cursor.as.stream, &item)) {
        prpl_sbuf_t sb = {0};
        prpl_http_append_sse_item(&sb, item);
        if (sb.len > 0u)
            ok = prpl_http_send_all(out->fd, sb.data, sb.len);
    }
    pv_stream_finish(cursor);
    out->length = -1;
    out->size = 0u;
    out->body = "";
    if (out->tail)
        out->tail->failed = true;
}

static void prpl_http_stream_live_chunked(prpl_http_output *out, int64_t status, const char *ct,
                                          prpl_val_t chunks) {
    int hlen = snprintf(out->head, sizeof(out->head),
                        "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: %s\r\nTransfer-Encoding: "
                        "chunked\r\nConnection: close\r\n\r\n",
                        status, prpl_http_status_reason(status), ct);
    bool ok = hlen > 0 && (size_t)hlen < sizeof(out->head) &&
              prpl_http_send_all(out->fd, out->head, (size_t)hlen);
    prpl_val_t cursor = pv_stream_open(chunks);
    prpl_val_t item;
    while (ok && pv_stream_next(cursor.as.stream, &item))
        ok = prpl_http_send_chunk_item(out->fd, item);
    pv_stream_finish(cursor);
    if (ok)
        (void)prpl_http_send_all(out->fd, "0\r\n\r\n", 5u);
    out->length = -1;
    out->size = 0u;
    out->body = "";
    if (out->tail)
        out->tail->failed = true;
}

static void prpl_http_prepare_sse(prpl_http_output *out, int64_t status, prpl_val_t sse,
                                  bool reuse) {
    if (out->fd >= 0 && sse.tag == PV_STREAM && sse.as.stream) {
        prpl_http_stream_live_sse(out, status, sse);
        return;
    }
    out->body = prpl_http_format_sse(sse, &out->size);
    out->length = snprintf(
        out->head, sizeof(out->head),
        "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: text/event-stream\r\nCache-Control: "
        "no-cache\r\nContent-Length: %zu\r\nConnection: %s\r\n\r\n",
        status, prpl_http_status_reason(status), out->size, reuse ? PRPL_HTTP_REUSE : "close");
}

static void prpl_http_prepare_stream(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                     prpl_val_t stream, bool reuse) {
    const char *ct = "application/octet-stream";
    prpl_val_t cv = pv_rec_get_field(resp, "content_type");
    if (cv.tag == PV_TEXT && cv.as.s && cv.as.s[0]) {
        if (prpl_http_val_has_ctl(cv)) {
            out->body = "";
            out->size = 0u;
            out->length = snprintf(out->head, sizeof(out->head),
                                   "HTTP/1.1 500 Internal Server Error\r\nContent-Type: "
                                   "text/plain\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
        ct = cv.as.s;
    }
    if (out->fd >= 0 && stream.tag == PV_STREAM && stream.as.stream) {
        prpl_http_stream_live_chunked(out, status, ct, stream);
        return;
    }
    out->body = prpl_http_format_chunked(stream, &out->size);
    out->length =
        snprintf(out->head, sizeof(out->head),
                 "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: %s\r\nTransfer-Encoding: "
                 "chunked\r\nConnection: %s\r\n\r\n",
                 status, prpl_http_status_reason(status), ct, reuse ? PRPL_HTTP_REUSE : "close");
}

static bool prpl_http_prepare_special(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                      bool reuse) {
    if (resp.tag != PV_REC || !resp.as.rec)
        return false;
    const prpl_val_t *sse = pv_record_lookup(resp.as.rec, "sse");
    if (sse) {
        prpl_http_prepare_sse(out, status, *sse, reuse);
        return true;
    }
    const prpl_val_t *stream = pv_record_lookup(resp.as.rec, "stream");
    if (stream) {
        prpl_http_prepare_stream(out, resp, status, *stream, reuse);
        return true;
    }
    return false;
}
#endif
