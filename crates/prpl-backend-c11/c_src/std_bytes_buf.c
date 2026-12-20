/* Pure-MIT ISO C11 std/buf, std/once, std/pool, and std/bytes runtime:
 * freestanding-safe, zero-GC, arena-backed builders and byte operations. */

static prpl_val_t pv_list_clone(const prpl_vlist_t *src) {
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; src && i < src->len; i++)
        pv_list_push_mut(out.as.list, pv_coll_item(src, i));
    return out;
}

static prpl_val_t pv_buf_text_finish(const prpl_vlist_t *parts) {
    size_t total = 0;
    for (int64_t i = 0; parts && i < parts->len; i++)
        total += strlen(pv_to_str(pv_coll_item(parts, i)));
    char *out = (char *)prpl_rt_alloc(total + 1);
    size_t pos = 0;
    for (int64_t i = 0; parts && i < parts->len; i++) {
        const char *s = pv_to_str(pv_coll_item(parts, i));
        size_t n = strlen(s);
        if (n > 0) {
            memcpy(out + pos, s, n);
            pos += n;
        }
    }
    out[pos] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_buf_mut_op(const char *method, const prpl_vlist_t *b, int argc,
                                const prpl_val_t *argv) {
    if (strcmp(method, "push") == 0) {
        prpl_val_t out = pv_list_clone(b);
        pv_list_push_mut(out.as.list, argc > 1 ? argv[1] : pv_null());
        return out;
    }
    if (strcmp(method, "extend") == 0) {
        prpl_val_t out = pv_list_clone(b);
        const prpl_vlist_t *ext = (argc > 1 && argv[1].tag == PV_LIST) ? argv[1].as.list : NULL;
        for (int64_t i = 0; ext && i < ext->len; i++)
            pv_list_push_mut(out.as.list, pv_coll_item(ext, i));
        return out;
    }
    if (strcmp(method, "text_push") == 0) {
        prpl_val_t out = pv_list_clone(b);
        const char *part = argc > 1 ? pv_to_str(argv[1]) : "";
        pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(part)));
        return out;
    }
    if (strcmp(method, "text_finish") == 0)
        return pv_buf_text_finish(b);
    return pv_null();
}

static prpl_val_t pv_std_buf(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0 || strcmp(method, "text_new") == 0)
        return pv_list_new();
    const prpl_vlist_t *b = (argc > 0 && argv[0].tag == PV_LIST) ? argv[0].as.list : NULL;
    if (strcmp(method, "len") == 0)
        return pv_int(b ? b->len : 0);
    if (strcmp(method, "is_empty") == 0)
        return pv_bool(!b || b->len == 0);
    if (strcmp(method, "freeze") == 0)
        return pv_list_clone(b);
    return pv_buf_mut_op(method, b, argc, argv);
}

static prpl_val_t pv_make_once(int is_init, prpl_val_t val) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("init"), pv_bool(is_init));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("value"), val);
    return rec;
}

static int pv_once_is_init(const prpl_vrec_t *r) {
    int idx = pv_rec_find_idx(r, "init");
    return idx >= 0 && r->entries[idx].val.tag == PV_BOOL && r->entries[idx].val.as.b;
}

static prpl_val_t pv_std_once(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0)
        return pv_make_once(0, pv_null());
    const prpl_vrec_t *r = (argc > 0 && argv[0].tag == PV_REC) ? argv[0].as.rec : NULL;
    int is_set = pv_once_is_init(r);
    int val_idx = pv_rec_find_idx(r, "value");
    prpl_val_t cur = (is_set && val_idx >= 0) ? r->entries[val_idx].val : pv_null();
    if (strcmp(method, "is_set") == 0)
        return pv_bool(is_set);
    if (strcmp(method, "get") == 0)
        return cur;
    if (strcmp(method, "get_or") == 0)
        return is_set ? cur : (argc > 1 ? argv[1] : pv_null());
    if (strcmp(method, "set") == 0)
        return is_set ? pv_make_once(1, cur) : pv_make_once(1, argc > 1 ? argv[1] : pv_null());
    return pv_null();
}

static prpl_val_t pv_make_pool(int64_t cap, prpl_val_t items) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("cap"), pv_int(cap < 0 ? 0 : cap));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("items"), items);
    return rec;
}

static int64_t pv_pool_cap(const prpl_vrec_t *r) {
    int idx = pv_rec_find_idx(r, "cap");
    if (idx >= 0 && r->entries[idx].val.tag == PV_INT && r->entries[idx].val.as.i > 0)
        return r->entries[idx].val.as.i;
    return 0;
}

static const prpl_vlist_t *pv_pool_items(const prpl_vrec_t *r) {
    int idx = pv_rec_find_idx(r, "items");
    if (idx >= 0 && r->entries[idx].val.tag == PV_LIST)
        return r->entries[idx].val.as.list;
    return NULL;
}

static prpl_val_t pv_pool_acquire(int64_t cap, const prpl_vlist_t *items) {
    prpl_val_t out = pv_list_new();
    int64_t n = items ? items->len : 0;
    for (int64_t i = 0; i + 1 < n; i++)
        pv_list_push_mut(out.as.list, pv_coll_item(items, i));
    int hit = n > 0;
    prpl_val_t val = hit ? pv_coll_item(items, n - 1) : pv_null();
    prpl_val_t res = pv_rec_new();
    pv_rec_set_mut(res.as.rec, prpl_rt_strdup("hit"), pv_bool(hit));
    pv_rec_set_mut(res.as.rec, prpl_rt_strdup("value"), val);
    pv_rec_set_mut(res.as.rec, prpl_rt_strdup("pool"), pv_make_pool(cap, out));
    return res;
}

static prpl_val_t pv_std_pool(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0) {
        int64_t cap = (argc > 0 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        return pv_make_pool(cap, pv_list_new());
    }
    const prpl_vrec_t *r = (argc > 0 && argv[0].tag == PV_REC) ? argv[0].as.rec : NULL;
    int64_t cap = pv_pool_cap(r);
    const prpl_vlist_t *items = pv_pool_items(r);
    if (strcmp(method, "len") == 0)
        return pv_int(items ? items->len : 0);
    if (strcmp(method, "capacity") == 0)
        return pv_int(cap);
    if (strcmp(method, "release") == 0) {
        prpl_val_t out = pv_list_clone(items);
        if (out.as.list->len < cap)
            pv_list_push_mut(out.as.list, argc > 1 ? argv[1] : pv_null());
        return pv_make_pool(cap, out);
    }
    if (strcmp(method, "acquire") == 0)
        return pv_pool_acquire(cap, items);
    return pv_null();
}

static uint8_t pv_byte_at(const prpl_vlist_t *list, int64_t i) {
    prpl_val_t v = pv_coll_item(list, i);
    int64_t x = v.tag == PV_INT ? v.as.i : (v.tag == PV_FLOAT ? (int64_t)v.as.f : 0);
    return (uint8_t)(x & 0xFF);
}

static int pv_hex_nibble(char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

static int pv_utf8_cont(uint8_t b) { return (b & 0xC0) == 0x80; }

static size_t pv_utf8_step_wide(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if ((c & 0xF0) == 0xE0 && i + 2 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2])) {
        uint32_t cp = ((uint32_t)(c & 0x0F) << 12) | ((uint32_t)(buf[i + 1] & 0x3F) << 6) |
                      (uint32_t)(buf[i + 2] & 0x3F);
        return (cp >= 0x800 && (cp < 0xD800 || cp > 0xDFFF)) ? 3 : 0;
    }
    if ((c & 0xF8) == 0xF0 && i + 3 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2]) &&
        pv_utf8_cont(buf[i + 3])) {
        uint32_t cp = ((uint32_t)(c & 0x07) << 18) | ((uint32_t)(buf[i + 1] & 0x3F) << 12) |
                      ((uint32_t)(buf[i + 2] & 0x3F) << 6) | (uint32_t)(buf[i + 3] & 0x3F);
        return (cp >= 0x10000 && cp <= 0x10FFFF) ? 4 : 0;
    }
    return 0;
}

static size_t pv_utf8_step(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if (c < 0x80)
        return 1;
    if ((c & 0xE0) == 0xC0 && i + 1 < n && pv_utf8_cont(buf[i + 1]) && c >= 0xC2)
        return 2;
    return pv_utf8_step_wide(buf, n, i);
}

static int pv_utf8_valid_bytes(const uint8_t *buf, size_t n) {
    for (size_t i = 0; i < n;) {
        size_t step = pv_utf8_step(buf, n, i);
        if (step == 0)
            return 0;
        i += step;
    }
    return 1;
}

static prpl_val_t pv_bytes_to_text(const prpl_vlist_t *list) {
    size_t n = list ? (size_t)list->len : 0;
    uint8_t *buf = (uint8_t *)prpl_rt_alloc(n + 1);
    for (size_t i = 0; i < n; i++)
        buf[i] = pv_byte_at(list, (int64_t)i);
    if (!pv_utf8_valid_bytes(buf, n)) {
        for (size_t i = 0; i < n; i++) {
            if (buf[i] >= 0x80)
                buf[i] = '?';
        }
    }
    buf[n] = '\0';
    return pv_text((char *)buf);
}

static prpl_val_t pv_bytes_from_hex(const char *raw) {
    while (*raw == ' ' || *raw == '\t' || *raw == '\r' || *raw == '\n')
        raw++;
    size_t n = strlen(raw);
    while (n > 0 &&
           (raw[n - 1] == ' ' || raw[n - 1] == '\t' || raw[n - 1] == '\r' || raw[n - 1] == '\n'))
        n--;
    if ((n & 1u) != 0)
        return pv_err("ValidationError", PRPL_MSG_INVALID_HEX_STRING);
    prpl_val_t out = pv_list_new();
    for (size_t i = 0; i < n; i += 2) {
        int hi = pv_hex_nibble(raw[i]);
        int lo = pv_hex_nibble(raw[i + 1]);
        if (hi < 0 || lo < 0)
            return pv_err("ValidationError", PRPL_MSG_INVALID_HEX_STRING);
        pv_list_push_mut(out.as.list, pv_int((hi << 4) | lo));
    }
    return out;
}

static prpl_val_t pv_bytes_char_code(const char *s) {
    const uint8_t *u = (const uint8_t *)s;
    if (!u || u[0] == '\0')
        return pv_int(-1);
    if (u[0] < 0x80)
        return pv_int((int64_t)u[0]);
    if ((u[0] & 0xE0) == 0xC0 && u[1])
        return pv_int(((int64_t)(u[0] & 0x1F) << 6) | (u[1] & 0x3F));
    if ((u[0] & 0xF0) == 0xE0 && u[1] && u[2])
        return pv_int(((int64_t)(u[0] & 0x0F) << 12) | ((int64_t)(u[1] & 0x3F) << 6) |
                      (u[2] & 0x3F));
    if ((u[0] & 0xF8) == 0xF0 && u[1] && u[2] && u[3])
        return pv_int(((int64_t)(u[0] & 0x07) << 18) | ((int64_t)(u[1] & 0x3F) << 12) |
                      ((int64_t)(u[2] & 0x3F) << 6) | (u[3] & 0x3F));
    return pv_int(-1);
}

static prpl_val_t pv_bytes_from_char_code(int64_t cp) {
    char buf[5];
    if (cp < 0 || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) {
        buf[0] = '\0';
    } else if (cp < 0x80) {
        buf[0] = (char)cp;
        buf[1] = '\0';
    } else if (cp < 0x800) {
        buf[0] = (char)(0xC0 | (cp >> 6));
        buf[1] = (char)(0x80 | (cp & 0x3F));
        buf[2] = '\0';
    } else if (cp < 0x10000) {
        buf[0] = (char)(0xE0 | (cp >> 12));
        buf[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[2] = (char)(0x80 | (cp & 0x3F));
        buf[3] = '\0';
    } else {
        buf[0] = (char)(0xF0 | (cp >> 18));
        buf[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        buf[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[3] = (char)(0x80 | (cp & 0x3F));
        buf[4] = '\0';
    }
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_bytes_slice(const prpl_vlist_t *a, int argc, const prpl_val_t *argv) {
    int64_t len = a ? a->len : 0;
    int64_t start = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 0;
    int64_t end = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
    if (start < 0)
        start = 0;
    if (end < 0)
        end = 0;
    if (start > len)
        start = len;
    if (end > len)
        end = len;
    prpl_val_t out = pv_list_new();
    for (int64_t i = start; i < end; i++)
        pv_list_push_mut(out.as.list, pv_int(pv_byte_at(a, i)));
    return out;
}

static prpl_val_t pv_bytes_concat_eq(const char *method, const prpl_vlist_t *a,
                                     const prpl_vlist_t *b) {
    if (strcmp(method, "concat") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; a && i < a->len; i++)
            pv_list_push_mut(out.as.list, pv_int(pv_byte_at(a, i)));
        for (int64_t i = 0; b && i < b->len; i++)
            pv_list_push_mut(out.as.list, pv_int(pv_byte_at(b, i)));
        return out;
    }
    int64_t la = a ? a->len : 0;
    int64_t lb = b ? b->len : 0;
    if (la != lb)
        return pv_bool(0);
    for (int64_t i = 0; i < la; i++) {
        if (pv_byte_at(a, i) != pv_byte_at(b, i))
            return pv_bool(0);
    }
    return pv_bool(1);
}

static prpl_val_t pv_bytes_to_hex(const prpl_vlist_t *a) {
    static const char HEX[] = "0123456789abcdef";
    size_t n = a ? (size_t)a->len : 0;
    char *out = (char *)prpl_rt_alloc(n * 2 + 1);
    for (size_t i = 0; i < n; i++) {
        uint8_t b = pv_byte_at(a, (int64_t)i);
        out[i * 2] = HEX[b >> 4];
        out[i * 2 + 1] = HEX[b & 0x0F];
    }
    out[n * 2] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_bytes_crc32(const prpl_vlist_t *a) {
    uint32_t crc = 0xFFFFFFFFu;
    for (int64_t i = 0; a && i < a->len; i++) {
        crc ^= (uint32_t)pv_byte_at(a, i);
        for (int bit = 0; bit < 8; bit++)
            crc = (crc & 1u) ? ((crc >> 1) ^ 0xEDB88320u) : (crc >> 1);
    }
    return pv_int((int64_t)(uint32_t)(~crc));
}

static prpl_val_t pv_bytes_list_op(const char *method, const prpl_vlist_t *a, int argc,
                                   const prpl_val_t *argv) {
    if (strcmp(method, "to_text") == 0)
        return pv_bytes_to_text(a);
    if (strcmp(method, "to_hex") == 0)
        return pv_bytes_to_hex(a);
    if (strcmp(method, "len") == 0)
        return pv_int(a ? a->len : 0);
    if (strcmp(method, "crc32") == 0)
        return pv_bytes_crc32(a);
    if (strcmp(method, "slice") == 0)
        return pv_bytes_slice(a, argc, argv);
    if (strcmp(method, "concat") == 0 || strcmp(method, "eq") == 0) {
        const prpl_vlist_t *b = (argc > 1 && argv[1].tag == PV_LIST) ? argv[1].as.list : NULL;
        return pv_bytes_concat_eq(method, a, b);
    }
    return pv_null();
}

static prpl_val_t pv_std_bytes(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "from_text") == 0) {
        const char *s = argc > 0 ? pv_to_str(argv[0]) : "";
        prpl_val_t out = pv_list_new();
        for (size_t i = 0; s[i] != '\0'; i++)
            pv_list_push_mut(out.as.list, pv_int((uint8_t)s[i]));
        return out;
    }
    if (strcmp(method, "from_hex") == 0)
        return pv_bytes_from_hex(argc > 0 ? pv_to_str(argv[0]) : "");
    if (strcmp(method, "char_code") == 0)
        return pv_bytes_char_code(argc > 0 ? pv_to_str(argv[0]) : "");
    if (strcmp(method, "from_char_code") == 0)
        return pv_bytes_from_char_code((argc > 0 && argv[0].tag == PV_INT) ? argv[0].as.i : -1);
    const prpl_vlist_t *a = (argc > 0 && argv[0].tag == PV_LIST) ? argv[0].as.list : NULL;
    return pv_bytes_list_op(method, a, argc, argv);
}
