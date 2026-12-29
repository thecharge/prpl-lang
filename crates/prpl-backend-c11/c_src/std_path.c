/* Pure ISO C11 std/path runtime (TargetSupport::ALL: Native, LLVM, WASM, no_std). */

static size_t prpl_path_trim_end(const char *p, size_t len) {
    while (len > 1u && p[len - 1u] == '/')
        --len;
    return len;
}

static prpl_val_t prpl_path_join(const char *a, const char *b) {
    size_t alen = strlen(a), blen = strlen(b);
    if (!blen)
        return pv_text(prpl_rt_strdup(a));
    if (!alen || b[0] == '/')
        return pv_text(prpl_rt_strdup(b));
    prpl_sbuf_t sb = {0};
    sb_append_n(&sb, a, alen);
    if (a[alen - 1u] != '/')
        sb_append_n(&sb, "/", 1u);
    sb_append_n(&sb, b, blen);
    return pv_text(sb.data ? sb.data : "");
}

static prpl_val_t prpl_path_dirname(const char *p) {
    size_t len = strlen(p);
    if (!len)
        return pv_text(".");
    len = prpl_path_trim_end(p, len);
    if (len == 1u && p[0] == '/')
        return pv_text("/");
    size_t idx = len;
    while (idx > 0u && p[idx - 1u] != '/')
        --idx;
    if (idx == 0u)
        return pv_text(".");
    size_t head = idx - 1u;
    while (head > 0u && p[head - 1u] == '/')
        --head;
    if (head == 0u)
        return pv_text("/");
    prpl_sbuf_t sb = {0};
    sb_append_n(&sb, p, head);
    return pv_text(sb.data ? sb.data : ".");
}

static prpl_val_t prpl_path_basename(const char *p) {
    size_t len = strlen(p);
    if (!len)
        return pv_text("");
    len = prpl_path_trim_end(p, len);
    if (len == 1u && p[0] == '/')
        return pv_text("/");
    size_t idx = len;
    while (idx > 0u && p[idx - 1u] != '/')
        --idx;
    prpl_sbuf_t sb = {0};
    sb_append_n(&sb, p + idx, len - idx);
    return pv_text(sb.data ? sb.data : "");
}

static void prpl_path_base_span(const char *p, const char **start, size_t *out_len) {
    size_t len = strlen(p);
    if (!len) {
        *start = p;
        *out_len = 0u;
        return;
    }
    len = prpl_path_trim_end(p, len);
    if (len == 1u && p[0] == '/') {
        *start = p;
        *out_len = 1u;
        return;
    }
    size_t idx = len;
    while (idx > 0u && p[idx - 1u] != '/')
        --idx;
    *start = p + idx;
    *out_len = len - idx;
}

static size_t prpl_path_dot_pos(const char *base, size_t blen) {
    if (!blen || (blen == 1u && (base[0] == '/' || base[0] == '.')) ||
        (blen == 2u && base[0] == '.' && base[1] == '.'))
        return blen;
    for (size_t i = blen; i > 1u; --i) {
        if (base[i - 1u] == '.')
            return i - 1u;
    }
    return blen;
}

static prpl_val_t prpl_path_ext(const char *p) {
    const char *base = NULL;
    size_t blen = 0u;
    prpl_path_base_span(p, &base, &blen);
    size_t dot = prpl_path_dot_pos(base, blen);
    if (dot >= blen)
        return pv_text("");
    prpl_sbuf_t sb = {0};
    sb_append_n(&sb, base + dot + 1u, blen - dot - 1u);
    return pv_text(sb.data ? sb.data : "");
}

static prpl_val_t prpl_path_stem(const char *p) {
    const char *base = NULL;
    size_t blen = 0u;
    prpl_path_base_span(p, &base, &blen);
    size_t dot = prpl_path_dot_pos(base, blen);
    prpl_sbuf_t sb = {0};
    sb_append_n(&sb, base, dot);
    return pv_text(sb.data ? sb.data : "");
}

typedef struct {
    const char *ptr;
    size_t len;
} prpl_path_seg;

static bool prpl_path_is_dotdot(prpl_path_seg seg) {
    return seg.len == 2u && seg.ptr[0] == '.' && seg.ptr[1] == '.';
}

static size_t prpl_path_push_seg(prpl_path_seg *stk, size_t n, size_t cap, prpl_path_seg seg,
                                 bool abs) {
    if (seg.len == 1u && seg.ptr[0] == '.')
        return n;
    if (prpl_path_is_dotdot(seg)) {
        if (n > 0u && !prpl_path_is_dotdot(stk[n - 1u]))
            return n - 1u;
        if (!abs && n < cap)
            stk[n++] = seg;
        return n;
    }
    if (n < cap)
        stk[n++] = seg;
    return n;
}

static size_t prpl_path_norm_segs(const char *p, bool abs, prpl_path_seg *stk, size_t cap) {
    size_t n = 0u;
    const char *cur = p;
    while (*cur) {
        while (*cur == '/')
            ++cur;
        if (!*cur)
            break;
        const char *end = cur;
        while (*end && *end != '/')
            ++end;
        n = prpl_path_push_seg(stk, n, cap, (prpl_path_seg){cur, (size_t)(end - cur)}, abs);
        cur = end;
    }
    return n;
}

static prpl_val_t prpl_path_normalize(const char *p) {
    if (!p[0])
        return pv_text(".");
    bool abs = (p[0] == '/');
    prpl_path_seg stk[256];
    size_t n = prpl_path_norm_segs(p, abs, stk, 256u);
    if (!n)
        return pv_text(abs ? "/" : ".");
    prpl_sbuf_t sb = {0};
    if (abs)
        sb_append_n(&sb, "/", 1u);
    for (size_t i = 0u; i < n; ++i) {
        if (i > 0u)
            sb_append_n(&sb, "/", 1u);
        sb_append_n(&sb, stk[i].ptr, stk[i].len);
    }
    return pv_text(sb.data ? sb.data : ".");
}

static size_t prpl_path_collect_norm(const char *p, prpl_path_seg *out, size_t cap) {
    prpl_val_t norm = prpl_path_normalize(p);
    const char *s = norm.as.s ? norm.as.s : "";
    size_t n = 0u;
    const char *cur = s;
    while (*cur) {
        while (*cur == '/')
            ++cur;
        if (!*cur)
            break;
        const char *end = cur;
        while (*end && *end != '/')
            ++end;
        size_t slen = (size_t)(end - cur);
        if (!(slen == 1u && cur[0] == '.') && n < cap)
            out[n++] = (prpl_path_seg){cur, slen};
        cur = end;
    }
    return n;
}

static prpl_val_t prpl_path_relative(const char *base, const char *target) {
    prpl_path_seg bp[256], tp[256];
    size_t bn = prpl_path_collect_norm(base, bp, 256u);
    size_t tn = prpl_path_collect_norm(target, tp, 256u);
    size_t common = 0u;
    while (common < bn && common < tn && bp[common].len == tp[common].len &&
           memcmp(bp[common].ptr, tp[common].ptr, bp[common].len) == 0) {
        ++common;
    }
    prpl_sbuf_t sb = {0};
    for (size_t i = common; i < bn; ++i) {
        if (sb.len)
            sb_append_n(&sb, "/", 1u);
        sb_append_n(&sb, "..", 2u);
    }
    for (size_t i = common; i < tn; ++i) {
        if (sb.len)
            sb_append_n(&sb, "/", 1u);
        sb_append_n(&sb, tp[i].ptr, tp[i].len);
    }
    return pv_text(sb.len ? sb.data : ".");
}

static prpl_val_t prpl_path_split(const char *p) {
    prpl_val_t list = pv_list_new();
    if (p[0] == '/')
        pv_list_push_mut(list.as.list, pv_text("/"));
    const char *cur = p;
    while (*cur) {
        while (*cur == '/')
            ++cur;
        if (!*cur)
            break;
        const char *end = cur;
        while (*end && *end != '/')
            ++end;
        prpl_sbuf_t sb = {0};
        sb_append_n(&sb, cur, (size_t)(end - cur));
        pv_list_push_mut(list.as.list, pv_text(sb.data ? sb.data : ""));
        cur = end;
    }
    return list;
}

static prpl_val_t prpl_path_with_ext(const char *p, const char *new_ext) {
    if (new_ext[0] == '.')
        ++new_ext;
    prpl_val_t st = prpl_path_stem(p);
    prpl_sbuf_t fname = {0};
    sb_append(&fname, st.as.s ? st.as.s : "");
    if (new_ext[0]) {
        sb_append_n(&fname, ".", 1u);
        sb_append(&fname, new_ext);
    }
    if (!strchr(p, '/'))
        return pv_text(fname.data ? fname.data : "");
    prpl_val_t dir = prpl_path_dirname(p);
    return prpl_path_join(dir.as.s ? dir.as.s : ".", fname.data ? fname.data : "");
}

static prpl_val_t pv_std_path(const char *method, int argc, const prpl_val_t *argv) {
    const char *a = (argc >= 1) ? pv_to_str(argv[0]) : "";
    const char *b = (argc >= 2) ? pv_to_str(argv[1]) : "";
    if (!strcmp(method, "sep"))
        return pv_text("/");
    if (!strcmp(method, "is_abs"))
        return pv_bool(a[0] == '/');
    if (!strcmp(method, "join"))
        return prpl_path_join(a, b);
    if (!strcmp(method, "dirname"))
        return prpl_path_dirname(a);
    if (!strcmp(method, "basename"))
        return prpl_path_basename(a);
    if (!strcmp(method, "ext"))
        return prpl_path_ext(a);
    if (!strcmp(method, "stem"))
        return prpl_path_stem(a);
    if (!strcmp(method, "normalize"))
        return prpl_path_normalize(a);
    if (!strcmp(method, "relative"))
        return prpl_path_relative(a, b);
    if (!strcmp(method, "split"))
        return prpl_path_split(a);
    if (!strcmp(method, "with_ext"))
        return prpl_path_with_ext(a, b);
    return pv_null();
}
