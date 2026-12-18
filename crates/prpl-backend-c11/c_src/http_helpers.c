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

static void prpl_http_append_sse_data(prpl_sbuf_t *sb, const char *data) {
    const char *p = data ? data : "";
    while (1) {
        const char *nl = strchr(p, '\n');
        sb_append_n(sb, "data: ", 6);
        if (nl) {
            sb_append_n(sb, p, (size_t)(nl - p));
            sb_append_n(sb, "\n", 1);
            p = nl + 1;
        } else {
            sb_append_n(sb, p, strlen(p));
            sb_append_n(sb, "\n\n", 2);
            break;
        }
    }
}

static void prpl_http_append_sse_item(prpl_sbuf_t *sb, prpl_val_t item) {
    if (item.tag == PV_REC && item.as.rec) {
        prpl_val_t id = pv_rec_get_field(item, "id");
        if (id.tag == PV_TEXT && id.as.s && id.as.s[0]) {
            sb_append_n(sb, "id: ", 4);
            sb_append_n(sb, id.as.s, strlen(id.as.s));
            sb_append_n(sb, "\n", 1);
        }
        prpl_val_t ev = pv_rec_get_field(item, "event");
        if (ev.tag == PV_TEXT && ev.as.s && ev.as.s[0]) {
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
    if (events.tag == PV_LIST && events.as.list) {
        for (int64_t i = 0; i < events.as.list->len; i++)
            prpl_http_append_sse_item(&sb, pv_at(events.as.list, i));
    } else {
        prpl_http_append_sse_item(&sb, events);
    }
    *out_len = sb.len;
    return sb.data ? sb.data : "";
}

static const char *prpl_http_format_chunked(prpl_val_t chunks, size_t *out_len) {
    prpl_sbuf_t sb = {0};
    char hex[32];
    if (chunks.tag == PV_LIST && chunks.as.list) {
        for (int64_t i = 0; i < chunks.as.list->len; i++) {
            prpl_val_t c = pv_at(chunks.as.list, i);
            const char *s = pv_to_str(c);
            size_t n = strlen(s);
            if (n > 0) {
                int hl = snprintf(hex, sizeof(hex), "%zx\r\n", n);
                if (hl > 0)
                    sb_append_n(&sb, hex, (size_t)hl);
                sb_append_n(&sb, s, n);
                sb_append_n(&sb, "\r\n", 2);
            }
        }
    }
    sb_append_n(&sb, "0\r\n\r\n", 5);
    *out_len = sb.len;
    return sb.data ? sb.data : "0\r\n\r\n";
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
static bool prpl_http_prepare_special(prpl_http_output *out, prpl_val_t resp, int64_t status,
                                      bool reuse) {
    if (resp.tag != PV_REC || !resp.as.rec)
        return false;
    const prpl_val_t *sse = pv_record_lookup(resp.as.rec, "sse");
    if (sse) {
        out->body = prpl_http_format_sse(*sse, &out->size);
        out->length = snprintf(
            out->head, sizeof(out->head),
            "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: text/event-stream\r\nCache-Control: "
            "no-cache\r\nContent-Length: %zu\r\nConnection: %s\r\n\r\n",
            status, prpl_http_status_reason(status), out->size, reuse ? PRPL_HTTP_REUSE : "close");
        return true;
    }
    const prpl_val_t *stream = pv_record_lookup(resp.as.rec, "stream");
    if (stream) {
        const char *ct = "application/octet-stream";
        prpl_val_t cv = pv_rec_get_field(resp, "content_type");
        if (cv.tag == PV_TEXT && cv.as.s && cv.as.s[0])
            ct = cv.as.s;
        out->body = prpl_http_format_chunked(*stream, &out->size);
        out->length = snprintf(out->head, sizeof(out->head),
                               "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: %s\r\nTransfer-Encoding: "
                               "chunked\r\nConnection: %s\r\n\r\n",
                               status, prpl_http_status_reason(status), ct,
                               reuse ? PRPL_HTTP_REUSE : "close");
        return true;
    }
    return false;
}
#endif
