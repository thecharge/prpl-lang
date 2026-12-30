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

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
static bool pv_http_file_read_fd(int fd, size_t max_bytes, prpl_sbuf_t *sb) {
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || st.st_size < 0 ||
        (uint64_t)st.st_size > max_bytes)
        return false;
    char buf[4096];
    ssize_t n;
    while ((n = read(fd, buf, sizeof(buf))) > 0) {
        if (sb->len + (size_t)n > max_bytes)
            return false;
        sb_append_n(sb, buf, (size_t)n);
    }
    return n == 0;
}

static bool pv_http_file_ct(int argc, const prpl_val_t *argv, const char *path,
                            const char **ct_out) {
    *ct_out = pv_http_guess_mime(path);
    if (argc < 2 || argv[1].tag != PV_TEXT || !argv[1].as.s || !argv[1].as.s[0])
        return true;
    if (prpl_http_val_has_ctl(argv[1]))
        return false;
    *ct_out = argv[1].as.s;
    return true;
}
#endif

static prpl_val_t pv_http_file_resp(int argc, const prpl_val_t *argv) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) ||              \
    defined(_WIN32)
    (void)argc;
    (void)argv;
    return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
#else
    if (argc < 1)
        return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
    const char *path = pv_to_str(argv[0]);
    if (argv[0].tag == PV_TEXT && argv[0].as.s &&
        memchr(argv[0].as.s, 0, pv_text_bytes(argv[0])) != NULL)
        return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
    const char *ct = NULL;
    if (!pv_http_file_ct(argc, argv, path, &ct))
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    int fd = open(path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    if (fd < 0)
        return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
    const size_t max_bytes =
        PRPL_HTTP_BODY < (64u * 1024u * 1024u) ? PRPL_HTTP_BODY : (64u * 1024u * 1024u);
    prpl_sbuf_t sb = {0};
    bool ok = pv_http_file_read_fd(fd, max_bytes, &sb);
    close(fd);
    if (!ok)
        return pv_err("HttpError", PRPL_MSG_CANNOT_READ_FILE);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
    pv_rec_set_mut(rec.as.rec, "content_type", pv_text(prpl_rt_strdup(ct)));
    pv_rec_set_mut(rec.as.rec, "body", pv_text_n(sb.data ? sb.data : "", sb.len));
    pv_rec_set_mut(rec.as.rec, "size", pv_int((int64_t)sb.len));
    return rec;
#endif
}

static bool pv_mp_is_param_boundary(char c) {
    return c == ';' || c == ' ' || c == '\t' || c == '\r' || c == '\n';
}

static char *pv_mp_extract_param(const char *hdr, const char *key) {
    char needle[64];
    snprintf(needle, sizeof(needle), "%s=\"", key);
    size_t nlen = strlen(needle);
    const char *scan = hdr;
    while ((scan = strstr(scan, needle)) != NULL) {
        if (scan == hdr || pv_mp_is_param_boundary(scan[-1])) {
            const char *p = scan + nlen;
            const char *q = strchr(p, '"');
            if (!q)
                return NULL;
            size_t n = (size_t)(q - p);
            char *out = (char *)prpl_rt_alloc(n + 1u);
            memcpy(out, p, n);
            out[n] = '\0';
            return out;
        }
        scan += 1;
    }
    return NULL;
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

typedef struct {
    prpl_client_slot slot;
    char *raw;
    size_t raw_pos, raw_len, raw_cap;
    char *dec;
    size_t dec_pos, dec_len, dec_cap;
    int64_t body_rem;
    int64_t chunk_rem;
    bool chunked;
    bool eof;
    bool closed;
} prpl_http_stream_frame_t;

static void prpl_http_stream_close(prpl_http_stream_frame_t *f) {
    if (!f || f->closed)
        return;
    f->closed = true;
    prpl_client_dispose(&f->slot);
    free(f->raw);
    free(f->dec);
    f->raw = NULL;
    f->dec = NULL;
}

static bool prpl_http_buf_reserve(char **buf, size_t *cap, size_t needed) {
    const size_t limit = PRPL_HTTP_BODY + 2u * PRPL_HTTP_HEAD + 2u;
    if (needed > limit)
        return false;
    if (needed <= *cap)
        return true;
    size_t next = *cap ? *cap : 4096u;
    while (next < needed) {
        if (next > limit / 2u) {
            next = limit;
            break;
        }
        next *= 2u;
    }
    char *grown = (char *)realloc(*buf, next);
    if (!grown)
        return false;
    *buf = grown;
    *cap = next;
    return true;
}

static void prpl_http_buf_compact(char *buf, size_t *pos, size_t *len) {
    if (*pos == 0u)
        return;
    size_t rem = *len - *pos;
    if (rem > 0u)
        memmove(buf, buf + *pos, rem);
    *pos = 0u;
    *len = rem;
}

static bool prpl_http_stream_fill_raw(prpl_http_stream_frame_t *f) {
    prpl_http_buf_compact(f->raw, &f->raw_pos, &f->raw_len);
    if (!prpl_http_buf_reserve(&f->raw, &f->raw_cap, f->raw_len + 4096u))
        return false;
    size_t avail = f->raw_cap - f->raw_len - 1u;
    if (!f->chunked && f->body_rem >= 0 && (uint64_t)f->body_rem < avail)
        avail = (size_t)f->body_rem;
    if (avail == 0u) {
        f->eof = true;
        return false;
    }
    for (;;) {
        ssize_t n = prpl_client_recv(&f->slot, f->raw + f->raw_len, avail);
        if (n > 0) {
            f->raw_len += (size_t)n;
            f->raw[f->raw_len] = '\0';
            if (!f->chunked && f->body_rem > 0)
                f->body_rem -= (int64_t)n;
            return true;
        }
        if (n < 0 && !f->slot.ssl && errno == EINTR)
            continue;
        f->eof = true;
        return false;
    }
}

static bool prpl_http_pop_line(char *buf, size_t *pos, size_t *len, bool eof, prpl_val_t *out) {
    size_t avail = *len - *pos;
    if (avail == 0u)
        return false;
    const char *start = buf + *pos;
    const char *nl = (const char *)memchr(start, '\n', avail);
    if (!nl && !eof)
        return false;
    size_t line_len = nl ? (size_t)(nl - start) : avail;
    *pos += nl ? (line_len + 1u) : avail;
    if (line_len > 0u && start[line_len - 1u] == '\r')
        line_len--;
    char *copy = (char *)prpl_rt_alloc(line_len + 1u);
    if (line_len > 0u)
        memcpy(copy, start, line_len);
    copy[line_len] = '\0';
    *out = pv_text_n(copy, line_len);
    return true;
}

static bool prpl_http_chunk_advance(prpl_http_stream_frame_t *f) {
    if (f->chunk_rem == -1) {
        if (f->raw_len - f->raw_pos < 2u)
            return false;
        if (f->raw[f->raw_pos] != '\r' || f->raw[f->raw_pos + 1u] != '\n') {
            f->eof = true;
            return false;
        }
        f->raw_pos += 2u;
        f->chunk_rem = 0;
    }
    if (f->chunk_rem == 0) {
        size_t avail = f->raw_len - f->raw_pos;
        const char *start = f->raw + f->raw_pos;
        const char *nl = (const char *)memchr(start, '\n', avail);
        if (!nl)
            return false;
        if (nl == start || nl[-1] != '\r') {
            f->eof = true;
            return false;
        }
        size_t sz = 0u;
        if (!prpl_http_parse_hex_size(start, nl - 1, PRPL_HTTP_BODY, &sz)) {
            f->eof = true;
            return false;
        }
        f->raw_pos = (size_t)(nl - f->raw) + 1u;
        if (sz == 0u) {
            f->eof = true;
            return true;
        }
        f->chunk_rem = (int64_t)sz;
    }
    size_t avail = f->raw_len - f->raw_pos;
    if (avail == 0u)
        return false;
    size_t take = (uint64_t)f->chunk_rem < avail ? (size_t)f->chunk_rem : avail;
    prpl_http_buf_compact(f->dec, &f->dec_pos, &f->dec_len);
    if (!prpl_http_buf_reserve(&f->dec, &f->dec_cap, f->dec_len + take + 1u)) {
        f->eof = true;
        return false;
    }
    memcpy(f->dec + f->dec_len, f->raw + f->raw_pos, take);
    f->dec_len += take;
    f->dec[f->dec_len] = '\0';
    f->raw_pos += take;
    f->chunk_rem -= (int64_t)take;
    if (f->chunk_rem == 0)
        f->chunk_rem = -1;
    return true;
}

static bool prpl_http_stream_step_chunked(prpl_http_stream_frame_t *f, prpl_val_t *out) {
    for (;;) {
        if (prpl_http_pop_line(f->dec, &f->dec_pos, &f->dec_len, f->eof, out))
            return true;
        if (f->eof) {
            prpl_http_stream_close(f);
            return false;
        }
        if (prpl_http_chunk_advance(f))
            continue;
        if (!prpl_http_stream_fill_raw(f))
            f->eof = true;
    }
}

static bool prpl_http_stream_step(void *raw_frame, prpl_val_t *out) {
    prpl_http_stream_frame_t *f = (prpl_http_stream_frame_t *)raw_frame;
    if (!f || f->closed || !out) {
        prpl_http_stream_close(f);
        return false;
    }
    if (f->chunked)
        return prpl_http_stream_step_chunked(f, out);
    for (;;) {
        if (f->body_rem == 0)
            f->eof = true;
        if (prpl_http_pop_line(f->raw, &f->raw_pos, &f->raw_len, f->eof, out))
            return true;
        if (f->eof) {
            prpl_http_stream_close(f);
            return false;
        }
        if (!prpl_http_stream_fill_raw(f))
            f->eof = true;
    }
}

static bool prpl_http_read_head_only(prpl_client_slot *slot, char **out_buf, size_t *out_len,
                                     size_t *out_head_end) {
    size_t cap = 4096u;
    size_t len = 0u;
    char *buf = (char *)malloc(cap);
    if (!buf)
        return false;
    for (;;) {
        if (!prpl_http_buf_reserve(&buf, &cap, len + 2048u) || len >= PRPL_HTTP_HEAD) {
            free(buf);
            return false;
        }
        ssize_t n = prpl_client_recv(slot, buf + len, cap - len - 1u);
        if (n < 0 && !slot->ssl && errno == EINTR)
            continue;
        if (n <= 0) {
            free(buf);
            return false;
        }
        len += (size_t)n;
        buf[len] = '\0';
        const char *sep = strstr(buf, "\r\n\r\n");
        if (sep) {
            *out_buf = buf;
            *out_len = len;
            *out_head_end = (size_t)(sep - buf) + 4u;
            return prpl_client_status(buf, *out_head_end);
        }
    }
}

static bool prpl_http_head_location(const char *buf, size_t head_end, char *loc, size_t cap) {
    const char *p = strstr(buf, "\r\n");
    const char *end = buf + head_end - 2u;
    while (p && p + 2 < end) {
        p += 2;
        const char *eol = strstr(p, "\r\n");
        if (!eol || eol > end)
            break;
        if ((size_t)(eol - p) > 9u && strncasecmp(p, "location:", 9) == 0) {
            const char *v = p + 9;
            while (v < eol && (*v == ' ' || *v == '\t'))
                v++;
            size_t n = (size_t)(eol - v);
            if (n > 0u && n < cap) {
                memcpy(loc, v, n);
                loc[n] = '\0';
                return true;
            }
        }
        p = eol;
    }
    return false;
}

static prpl_val_t prpl_http_make_live_stream(prpl_client_slot *slot, char *buf, size_t len,
                                             size_t head_end, bool head_only) {
    int64_t content_len = prpl_find_content_length(buf, head_end);
    bool chunked = prpl_has_header_token(buf, head_end, "transfer-encoding:", "chunked");
    if (content_len < -1 || (chunked && content_len != -1)) {
        prpl_client_dispose(slot);
        free(buf);
        return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    bool no_body = prpl_client_no_body(buf, head_only);
    prpl_http_stream_frame_t *fr = (prpl_http_stream_frame_t *)prpl_rt_alloc(sizeof(*fr));
    memset(fr, 0, sizeof(*fr));
    fr->slot = *slot;
    fr->raw = buf;
    fr->raw_pos = head_end;
    fr->raw_len = len;
    fr->raw_cap = len + 1u;
    fr->chunked = !no_body && chunked;
    fr->body_rem = no_body ? 0 : content_len;
    if (!fr->chunked && fr->body_rem > 0) {
        size_t initial = len - head_end;
        fr->body_rem =
            (uint64_t)initial >= (uint64_t)fr->body_rem ? 0 : fr->body_rem - (int64_t)initial;
    }
    return pv_stream_new(fr, sizeof(*fr), NULL, prpl_http_stream_step);
}

static bool prpl_http_stream_open_hop(const prpl_fetch_opts *o, const char *cur, int64_t ms,
                                      prpl_client_slot *slot, char **buf, size_t *len,
                                      size_t *head_end) {
    prpl_http_target target;
    if (!prpl_http_parse_url(cur, &target))
        return false;
    size_t blen = o->body ? strlen(o->body) : 0u;
    size_t wlen = 0u;
    char *wire = prpl_build_req_wire(o->verb, &target, o->headers, o->body, blen, false, &wlen);
    const char *bundle = target.is_tls ? getenv(PRPL_ENV_HTTP_CA_FILE) : NULL;
    if (!wire || !prpl_client_connect(&target, bundle, ms, slot))
        return false;
    slot->timeout_ms = ms;
    bool sent = slot->ssl ? prpl_tls_write_all(slot->ssl, wire, wlen)
                          : prpl_http_send_all(slot->fd, wire, wlen);
    if (!sent || !prpl_http_read_head_only(slot, buf, len, head_end)) {
        prpl_client_dispose(slot);
        return false;
    }
    return true;
}

static bool prpl_http_is_redirect_status(int64_t st) {
    return st == 301 || st == 302 || st == 303 || st == 307 || st == 308;
}

static prpl_val_t prpl_http_fetch_stream_live(const char *url, prpl_val_t init) {
    prpl_fetch_opts o = prpl_fetch_parse_opts(init);
    int64_t ms = o.timeout < 100 ? 100 : (o.timeout > INT_MAX ? INT_MAX : o.timeout);
    char cur[2048];
    snprintf(cur, sizeof(cur), "%s", url);
    for (int64_t hop = 0; hop <= o.max_redir; ++hop) {
        prpl_client_slot slot = {.fd = -1, .timeout_ms = ms};
        char *buf = NULL;
        size_t len = 0u, head_end = 0u;
        if (!prpl_http_stream_open_hop(&o, cur, ms, &slot, &buf, &len, &head_end))
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        int64_t st = (int64_t)((buf[9] - '0') * 100 + (buf[10] - '0') * 10 + (buf[11] - '0'));
        char loc[2048];
        bool redir = prpl_http_is_redirect_status(st) && strcmp(o.redir_mode, "manual") != 0 &&
                     prpl_http_head_location(buf, head_end, loc, sizeof(loc));
        if (!redir)
            return prpl_http_make_live_stream(&slot, buf, len, head_end,
                                              strcmp(o.verb, "HEAD") == 0);
        prpl_client_dispose(&slot);
        free(buf);
        if (strcmp(o.redir_mode, "error") == 0 || hop == o.max_redir)
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        char next_url[2048];
        if (!prpl_fetch_resolve_loc(cur, loc, next_url, sizeof(next_url)))
            return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        if (!prpl_http_same_origin(cur, next_url))
            o.headers = prpl_http_strip_sensitive_headers(o.headers);
        snprintf(cur, sizeof(cur), "%s", next_url);
        if (st == 301 || st == 302 || st == 303) {
            o.verb = "GET";
            o.body = NULL;
        }
    }
    return pv_err("HttpError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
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
