/* Extended std/http C11 runtime: http.file, http.parse_multipart, live WebSocket
 * (ws_upgrade, ws_send, ws_recv, ws_close) backed by std_net.c + async_reactor.c. */

#ifdef PRPL_ENABLE_HTTP
static const char *pv_http_guess_mime(const char *path) {
    static const struct {
        const char *ext;
        const char *mime;
    } kMime[] = {
        {"html", "text/html; charset=utf-8"},
        {"htm", "text/html; charset=utf-8"},
        {"css", "text/css; charset=utf-8"},
        {"js", "application/javascript; charset=utf-8"},
        {"mjs", "application/javascript; charset=utf-8"},
        {"json", "application/json"},
        {"txt", "text/plain; charset=utf-8"},
        {"md", "text/plain; charset=utf-8"},
        {"prpl", "text/plain; charset=utf-8"},
        {"svg", "image/svg+xml"},
        {"png", "image/png"},
        {"pdf", "application/pdf"},
    };
    const char *dot = NULL;
    if (path) {
        for (const char *p = path; *p; p++) {
            if (*p == '.')
                dot = p;
        }
    }
    if (!dot || !dot[1])
        return "application/octet-stream";
    const char *ext = dot + 1;
    for (size_t i = 0; i < sizeof(kMime) / sizeof(kMime[0]); i++) {
        if (strcmp(ext, kMime[i].ext) == 0)
            return kMime[i].mime;
    }
    return "application/octet-stream";
}

static prpl_val_t pv_http_file_resp(int argc, const prpl_val_t *argv) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)argc;
    (void)argv;
    return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
#else
    const char *path = argc >= 1 ? pv_to_str(argv[0]) : "";
    const char *ct = (argc >= 2 && argv[1].tag == PV_TEXT && argv[1].as.s && argv[1].as.s[0])
                         ? argv[1].as.s
                         : pv_http_guess_mime(path);
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
    prpl_sbuf_t sb = {0};
    char buf[4096];
    size_t n;
    while ((n = fread(buf, 1u, sizeof(buf), fp)) > 0u)
        sb_append_n(&sb, buf, n);
    fclose(fp);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text(prpl_rt_strdup(ct)));
    pv_rec_set_mut(rec.as.rec, "body", pv_text_n(sb.data ? sb.data : "", sb.len));
    pv_rec_set_mut(rec.as.rec, "size", pv_int((int64_t)sb.len));
    return rec;
#endif
}

static char *pv_mp_extract_param(const char *hdr, const char *key) {
    char needle[64];
    snprintf(needle, sizeof(needle), "%s=\"", key);
    const char *p = strstr(hdr, needle);
    if (!p)
        return NULL;
    p += strlen(needle);
    const char *q = strchr(p, '"');
    if (!q)
        return NULL;
    size_t n = (size_t)(q - p);
    char *out = (char *)prpl_rt_alloc(n + 1u);
    memcpy(out, p, n);
    out[n] = '\0';
    return out;
}

static const char *pv_mp_extract_content_type(const char *hdr) {
    const char *ctp = strstr(hdr, "Content-Type:");
    if (!ctp)
        ctp = strstr(hdr, "content-type:");
    if (!ctp)
        return "text/plain";
    ctp += 13;
    while (*ctp == ' ' || *ctp == '\t')
        ctp++;
    const char *nl = ctp;
    while (*nl && *nl != '\r' && *nl != '\n')
        nl++;
    size_t cl = (size_t)(nl - ctp);
    char *ct_copy = (char *)prpl_rt_alloc(cl + 1u);
    memcpy(ct_copy, ctp, cl);
    ct_copy[cl] = '\0';
    return ct_copy;
}

static void pv_mp_append_part(prpl_val_t list, const char *cur, const char *end) {
    const char *sep = strstr(cur, "\r\n\r\n");
    size_t sep_len = 4u;
    if (!sep || sep >= end) {
        sep = strstr(cur, "\n\n");
        sep_len = 2u;
    }
    if (!sep || sep >= end)
        return;
    size_t hlen = (size_t)(sep - cur);
    char *hdr = (char *)malloc(hlen + 1u);
    if (!hdr)
        return;
    memcpy(hdr, cur, hlen);
    hdr[hlen] = '\0';
    const char *bstart = sep + sep_len;
    const char *bend = end;
    if (bend >= bstart + 2 && bend[-2] == '\r' && bend[-1] == '\n')
        bend -= 2;
    else if (bend >= bstart + 1 && bend[-1] == '\n')
        bend -= 1;
    char *name = pv_mp_extract_param(hdr, "name");
    char *fname = pv_mp_extract_param(hdr, "filename");
    const char *ct = pv_mp_extract_content_type(hdr);
    size_t body_len = (size_t)(bend - bstart);
    char *bcopy = (char *)prpl_rt_alloc(body_len + 1u);
    memcpy(bcopy, bstart, body_len);
    bcopy[body_len] = '\0';
    prpl_val_t part = pv_rec_new();
    pv_rec_set_mut(part.as.rec, "name", pv_text(name ? name : ""));
    pv_rec_set_mut(part.as.rec, "filename", fname ? pv_text(fname) : pv_null());
    pv_rec_set_mut(part.as.rec, "content_type", pv_text(ct));
    pv_rec_set_mut(part.as.rec, "body", pv_text_n(bcopy, body_len));
    pv_list_push_mut(list.as.list, part);
    free(hdr);
}

static prpl_val_t pv_http_parse_multipart(const char *body, const char *boundary) {
    if (!boundary || !boundary[0])
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    size_t blen = strlen(boundary);
    char *delim = (char *)malloc(blen + 3u);
    if (!delim)
        return pv_err("HttpError", PRPL_MSG_OUT_OF_MEMORY);
    delim[0] = '-';
    delim[1] = '-';
    memcpy(delim + 2u, boundary, blen + 1u);
    size_t dlen = blen + 2u;
    prpl_val_t list = pv_list_new();
    const char *cur = strstr(body, delim);
    while (cur) {
        cur += dlen;
        if (cur[0] == '-' && cur[1] == '-')
            break;
        cur += (cur[0] == '\r' && cur[1] == '\n') ? 2 : (cur[0] == '\n' ? 1 : 0);
        const char *next = strstr(cur, delim);
        pv_mp_append_part(list, cur, next ? next : (cur + strlen(cur)));
        cur = next;
    }
    free(delim);
    return list;
}

#if defined(PRPL_ENABLE_HTTP) && !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) &&                \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
static prpl_val_t pv_http_ws_upgrade(int64_t conn, const prpl_val_t key) {
    prpl_val_t acc = prpl_http_ws_accept_key(pv_to_str(key));
    prpl_sbuf_t sb = {0};
    sb_append(&sb, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
                   "Connection: Upgrade\r\nSec-WebSocket-Accept: ");
    sb_append(&sb, pv_to_str(acc));
    sb_append(&sb, "\r\n\r\n");
    return prpl_net_stream_write_all(conn, (const uint8_t *)sb.data, sb.len)
               ? pv_int(conn)
               : pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t pv_http_ws_send(int64_t conn, int argc, const prpl_val_t *argv) {
    const char *data = pv_to_str(argv[1]);
    size_t plen = argv[1].tag == PV_TEXT ? pv_text_bytes(argv[1]) : strlen(data);
    int64_t op = (argc >= 3 && argv[2].tag == PV_INT) ? argv[2].as.i : 1;
    uint8_t hdr[10];
    size_t hlen = 2u;
    hdr[0] = (uint8_t)(0x80u | ((uint8_t)op & 0x0fu));
    if (plen < 126u) {
        hdr[1] = (uint8_t)plen;
    } else if (plen <= 65535u) {
        hdr[1] = 126u;
        hdr[2] = (uint8_t)(plen >> 8u);
        hdr[3] = (uint8_t)(plen & 0xffu);
        hlen = 4u;
    } else {
        hdr[1] = 127u;
        for (int i = 0; i < 8; i++)
            hdr[2 + i] = (uint8_t)((uint64_t)plen >> (56 - 8 * i));
        hlen = 10u;
    }
    bool ok = prpl_net_stream_write_all(conn, hdr, hlen) &&
              (plen == 0u || prpl_net_stream_write_all(conn, (const uint8_t *)data, plen));
    return ok ? pv_int((int64_t)(hlen + plen))
              : pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static bool pv_ws_read_len(int64_t conn, uint64_t *plen) {
    if (*plen == 126u) {
        uint8_t ext[2];
        if (!prpl_net_stream_read_exact(conn, ext, 2u))
            return false;
        *plen = ((uint64_t)ext[0] << 8u) | ext[1];
    } else if (*plen == 127u) {
        uint8_t ext[8];
        if (!prpl_net_stream_read_exact(conn, ext, 8u))
            return false;
        *plen = 0u;
        for (int i = 0; i < 8; i++)
            *plen = (*plen << 8u) | ext[i];
    }
    return true;
}

static prpl_val_t pv_http_ws_recv(int64_t conn) {
    uint8_t h2[2];
    if (!prpl_net_stream_read_exact(conn, h2, 2u))
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    bool fin = (h2[0] & 0x80u) != 0u;
    int64_t op = (int64_t)(h2[0] & 0x0fu);
    bool masked = (h2[1] & 0x80u) != 0u;
    uint64_t plen = (uint64_t)(h2[1] & 0x7fu);
    if (!pv_ws_read_len(conn, &plen))
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    if (plen > 4u * 1024u * 1024u)
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    uint8_t mask[4] = {0};
    if (masked && !prpl_net_stream_read_exact(conn, mask, 4u))
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    char *buf = (char *)prpl_rt_alloc((size_t)plen + 1u);
    if (plen > 0u && !prpl_net_stream_read_exact(conn, (uint8_t *)buf, (size_t)plen))
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    for (size_t i = 0u; masked && i < (size_t)plen; i++)
        buf[i] = (char)((uint8_t)buf[i] ^ mask[i & 3u]);
    buf[plen] = '\0';
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "fin", pv_bool(fin));
    pv_rec_set_mut(rec.as.rec, "opcode", pv_int(op));
    pv_rec_set_mut(rec.as.rec, "masked", pv_bool(masked));
    pv_rec_set_mut(rec.as.rec, "payload", pv_text_n(buf, (size_t)plen));
    return rec;
}

static prpl_val_t pv_http_ws_close(int64_t conn, int argc, const prpl_val_t *argv) {
    int64_t code = (argc >= 2 && argv[1].tag == PV_INT) ? argv[1].as.i : 1000;
    const char *reason = argc >= 3 ? pv_to_str(argv[2]) : "";
    size_t rlen = strlen(reason);
    if (rlen > 120u)
        rlen = 120u;
    uint8_t frame[128];
    frame[0] = 0x88u;
    frame[1] = (uint8_t)(2u + rlen);
    frame[2] = (uint8_t)((uint16_t)code >> 8u);
    frame[3] = (uint8_t)((uint16_t)code & 0xffu);
    if (rlen > 0u)
        memcpy(frame + 4u, reason, rlen);
    (void)prpl_net_stream_write_all(conn, frame, 4u + rlen);
    prpl_net_close_slot(conn);
    return pv_null();
}

static prpl_val_t pv_http_ws_live(const char *method, int argc, const prpl_val_t *argv,
                                  bool *handled) {
    *handled = true;
    int64_t conn = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    if (strcmp(method, "ws_upgrade") == 0 && argc >= 2)
        return pv_http_ws_upgrade(conn, argv[1]);
    if (strcmp(method, "ws_send") == 0 && argc >= 2)
        return pv_http_ws_send(conn, argc, argv);
    if (strcmp(method, "ws_recv") == 0 && argc >= 1)
        return pv_http_ws_recv(conn);
    if (strcmp(method, "ws_close") == 0 && argc >= 1)
        return pv_http_ws_close(conn, argc, argv);
    *handled = false;
    return pv_null();
}
#endif

static prpl_val_t pv_std_http_ext(const char *method, int argc, const prpl_val_t *argv,
                                  bool *handled) {
    *handled = true;
    if (strcmp(method, "file") == 0 && argc >= 1)
        return pv_http_file_resp(argc, argv);
    if (strcmp(method, "parse_multipart") == 0 && argc >= 2)
        return pv_http_parse_multipart(pv_to_str(argv[0]), pv_to_str(argv[1]));
#if defined(PRPL_ENABLE_HTTP) && !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) &&                \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    prpl_val_t ws = pv_http_ws_live(method, argc, argv, handled);
    if (*handled)
        return ws;
#endif
    *handled = false;
    return pv_null();
}
#endif
