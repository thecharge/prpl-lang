static int64_t pv_resolve_idx(int64_t idx, int64_t len, int line) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0 || r >= len) {
        char buf[96];
        snprintf(buf, sizeof(buf), "index %lld out of bounds for length %lld", (long long)idx, (long long)len);
        prpl_fault("F003", buf, line);
    }
    return r;
}

static int64_t pv_resolve_bound(int64_t idx, int64_t len) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0) return 0;
    if (r > len) return len;
    return r;
}

static prpl_val_t pv_index(prpl_val_t base, prpl_val_t idx, int line) {
    if (idx.tag != PV_INT) prpl_fault("F003", "index must be int", line);
    if (base.tag == PV_LIST && base.as.list) {
        int64_t u = pv_resolve_idx(idx.as.i, base.as.list->len, line);
        return base.as.list->items[u];
    }
    if (base.tag == PV_TEXT) {
        int64_t len = (int64_t)prpl_utf8_len(base.as.s);
        int64_t u = pv_resolve_idx(idx.as.i, len, line);
        const unsigned char *p = (const unsigned char *)base.as.s;
        int64_t cur = 0;
        while (*p) {
            const unsigned char *start = p;
            p++;
            while ((*p & 0xC0u) == 0x80u) p++;
            if (cur == u) {
                size_t clen = (size_t)(p - start);
                char *out = (char *)prpl_rt_alloc(clen + 1);
                memcpy(out, start, clen);
                out[clen] = '\0';
                return pv_text(out);
            }
            cur++;
        }
    }
    return pv_null();
}

static int64_t pv_resolve_end_bound(int64_t idx, int64_t len, bool inclusive) {
    int64_t raw = idx >= 0 ? idx : len + idx;
    int64_t excl = inclusive ? (raw < INT64_MAX ? raw + 1 : INT64_MAX) : raw;
    if (excl < 0) return 0;
    if (excl > len) return len;
    return excl;
}

static prpl_val_t pv_slice_step(
    prpl_val_t base,
    bool has_lo,
    prpl_val_t lo_v,
    bool has_hi,
    prpl_val_t hi_v,
    bool has_step,
    prpl_val_t step_v,
    bool inclusive
) {
    bool is_list = (base.tag == PV_LIST && base.as.list);
    bool is_text = (base.tag == PV_TEXT && base.as.s);
    if (!is_list && !is_text) return pv_null();
    int64_t len = is_list ? base.as.list->len : (int64_t)prpl_utf8_len(base.as.s);
    bool has_s = has_lo && lo_v.tag == PV_INT;
    bool has_e = has_hi && hi_v.tag == PV_INT;
    int64_t s_norm = has_s ? (lo_v.as.i < 0 ? len + lo_v.as.i : lo_v.as.i) : 0;
    int64_t e_norm = has_e ? (hi_v.as.i < 0 ? len + hi_v.as.i : hi_v.as.i) : len;
    int64_t step = 1;
    if (has_step && step_v.tag == PV_INT) {
        if (step_v.as.i == 0) {
            prpl_fault("F003", "slice step cannot be zero", 0);
            return pv_null();
        }
        step = step_v.as.i;
    } else if (has_s && has_e && s_norm > e_norm) {
        step = -1;
    }
    if (is_list) {
        prpl_val_t out = pv_list_new();
        if (len == 0) return out;
        if (step > 0) {
            int64_t lo = has_s ? s_norm : 0;
            if (lo < 0) lo = 0;
            if (lo > len) lo = len;
            int64_t hi = has_e ? (inclusive ? e_norm + 1 : e_norm) : len;
            if (hi < 0) hi = 0;
            if (hi > len) hi = len;
            for (int64_t i = lo; i < hi; i += step) {
                pv_list_push_mut(out.as.list, base.as.list->items[i]);
            }
        } else {
            int64_t lo = has_s ? s_norm : (len - 1);
            if (lo >= len) lo = len - 1;
            if (lo < -1) lo = -1;
            int64_t stop_excl = has_e ? (inclusive ? e_norm - 1 : e_norm) : -1;
            for (int64_t i = lo; i > stop_excl && i >= 0; i += step) {
                if (i < len) pv_list_push_mut(out.as.list, base.as.list->items[i]);
            }
        }
        return out;
    }
    /* UTF-8 scalar text slicing */
    prpl_sbuf_t sb = { NULL, 0, 0 };
    if (len == 0) return pv_text("");
    const unsigned char **starts = (const unsigned char **)prpl_rt_alloc((size_t)(len + 1) * sizeof(const unsigned char *));
    const unsigned char *p = (const unsigned char *)base.as.s;
    for (int64_t k = 0; k < len; ++k) {
        starts[k] = p;
        p++;
        while ((*p & 0xC0u) == 0x80u) p++;
    }
    starts[len] = p;
    if (step > 0) {
        int64_t lo = has_s ? s_norm : 0;
        if (lo < 0) lo = 0;
        if (lo > len) lo = len;
        int64_t hi = has_e ? (inclusive ? e_norm + 1 : e_norm) : len;
        if (hi < 0) hi = 0;
        if (hi > len) hi = len;
        for (int64_t i = lo; i < hi; i += step) {
            sb_append_n(&sb, (const char *)starts[i], (size_t)(starts[i + 1] - starts[i]));
        }
    } else {
        int64_t lo = has_s ? s_norm : (len - 1);
        if (lo >= len) lo = len - 1;
        if (lo < -1) lo = -1;
        int64_t stop_excl = has_e ? (inclusive ? e_norm - 1 : e_norm) : -1;
        for (int64_t i = lo; i > stop_excl && i >= 0; i += step) {
            if (i < len) {
                sb_append_n(&sb, (const char *)starts[i], (size_t)(starts[i + 1] - starts[i]));
            }
        }
    }
    return pv_text(sb.data ? sb.data : "");
}

static prpl_val_t pv_slice_ex(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi, prpl_val_t hi_v, bool inclusive) {
    return pv_slice_step(base, has_lo, lo_v, has_hi, hi_v, false, pv_int(1), inclusive);
}

static prpl_val_t pv_slice(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi, prpl_val_t hi_v) {
    return pv_slice_ex(base, has_lo, lo_v, has_hi, hi_v, false);
}

static int64_t pv_parse_mem_bytes(prpl_val_t v) {
    if (v.tag == PV_INT) return v.as.i > 0 ? v.as.i : 65536;
    if (v.tag == PV_TEXT && v.as.s) {
        const char *p = v.as.s;
        while (*p == ' ' || *p == '\t') p++;
        int64_t n = 0;
        bool has_digit = false;
        while ((*p >= '0' && *p <= '9') || *p == '_') {
            if (*p != '_') {
                has_digit = true;
                n = n * 10 + (*p - '0');
            }
            p++;
        }
        if (!has_digit || n <= 0) return 65536;
        while (*p == ' ' || *p == '\t') p++;
        int64_t mult = 1;
        if (strcmp(p, "KB") == 0 || strcmp(p, "KiB") == 0) mult = INT64_C(1024);
        else if (strcmp(p, "MB") == 0 || strcmp(p, "MiB") == 0) mult = INT64_C(1024) * 1024;
        else if (strcmp(p, "GB") == 0 || strcmp(p, "GiB") == 0) mult = INT64_C(1024) * 1024 * 1024;
        else if (strcmp(p, "TB") == 0 || strcmp(p, "TiB") == 0) mult = INT64_C(1024) * 1024 * 1024 * 1024;
        return n * mult;
    }
    return 65536;
}

static prpl_val_t pv_set_index(prpl_val_t base, prpl_val_t idx, prpl_val_t val, int line) {
    prpl_val_t cloned = pv_clone(base);
    if (cloned.tag == PV_LIST && cloned.as.list && idx.tag == PV_INT) {
        int64_t u = pv_resolve_idx(idx.as.i, cloned.as.list->len, line);
        cloned.as.list->items[u] = val;
    }
    return cloned;
}

static prpl_val_t pv_rec_get_field(prpl_val_t v, const char *key) {
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            if (strcmp(v.as.rec->entries[i].key, key) == 0) return v.as.rec->entries[i].val;
        }
    }
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(key, "message") == 0) return pv_text(v.as.err->msg);
    }
    return pv_null();
}

static prpl_val_t pv_rec_rest(prpl_val_t v, int nskip, const char *const *skip) {
    prpl_val_t out = pv_rec_new();
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            bool omit = false;
            for (int j = 0; j < nskip; ++j) {
                if (strcmp(v.as.rec->entries[i].key, skip[j]) == 0) { omit = true; break; }
            }
            if (!omit) pv_rec_set_mut(out.as.rec, v.as.rec->entries[i].key, v.as.rec->entries[i].val);
        }
    }
    return out;
}

static prpl_val_t pv_list_get_opt(prpl_val_t v, int64_t idx) {
    if (v.tag == PV_LIST && v.as.list && idx >= 0 && idx < v.as.list->len) {
        return v.as.list->items[idx];
    }
    return pv_null();
}

static prpl_val_t pv_list_rest_mid(prpl_val_t v, int64_t start, int64_t suffix_len) {
    prpl_val_t out = pv_list_new();
    if (v.tag == PV_LIST && v.as.list) {
        int64_t end = v.as.list->len - suffix_len;
        if (end < start) end = start;
        if (end > v.as.list->len) end = v.as.list->len;
        for (int64_t i = start; i < end; ++i) pv_list_push_mut(out.as.list, v.as.list->items[i]);
    }
    return out;
}

static prpl_val_t pv_attr(prpl_val_t v, const char *field) {
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            if (strcmp(v.as.rec->entries[i].key, field) == 0) return v.as.rec->entries[i].val;
        }
        if (strcmp(field, "len") == 0) return pv_int(v.as.rec->len);
        if (strcmp(field, "keys") == 0) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < v.as.rec->len; ++i) pv_list_push_mut(out.as.list, pv_text(v.as.rec->entries[i].key));
            return out;
        }
        if (strcmp(field, "values") == 0) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < v.as.rec->len; ++i) pv_list_push_mut(out.as.list, v.as.rec->entries[i].val);
            return out;
        }
        return pv_null();
    }
    if (v.tag == PV_LIST && v.as.list) {
        if (strcmp(field, "len") == 0) return pv_int(v.as.list->len);
        if (strcmp(field, "is_empty") == 0) return pv_bool(v.as.list->len == 0);
        if (strcmp(field, "first") == 0) return v.as.list->len > 0 ? v.as.list->items[0] : pv_null();
        if (strcmp(field, "last") == 0) return v.as.list->len > 0 ? v.as.list->items[v.as.list->len - 1] : pv_null();
    }
    if (v.tag == PV_TEXT) {
        if (strcmp(field, "len") == 0) return pv_int((int64_t)prpl_utf8_len(v.as.s));
        if (strcmp(field, "byte_len") == 0) return pv_int((int64_t)strlen(v.as.s));
        if (strcmp(field, "is_empty") == 0) return pv_bool(v.as.s[0] == '\0');
        if (strcmp(field, "chars") == 0) {
            prpl_val_t out = pv_list_new();
            const unsigned char *p = (const unsigned char *)v.as.s;
            while (*p) {
                size_t clen = 1;
                if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
                else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
                else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
                char *ch = (char *)prpl_rt_alloc(clen + 1);
                memcpy(ch, p, clen); ch[clen] = '\0';
                pv_list_push_mut(out.as.list, pv_text(ch));
                p += clen;
            }
            return out;
        }
        if (strcmp(field, "lines") == 0) {
            prpl_val_t out = pv_list_new();
            const char *p = v.as.s;
            while (*p) {
                const char *nl = strchr(p, '\n');
                size_t n = nl ? (size_t)(nl - p) : strlen(p);
                size_t trim_n = (n > 0 && p[n - 1] == '\r') ? (n - 1) : n;
                char *seg = (char *)prpl_rt_alloc(trim_n + 1);
                memcpy(seg, p, trim_n); seg[trim_n] = '\0';
                pv_list_push_mut(out.as.list, pv_text(seg));
                if (!nl) break;
                p = nl + 1;
            }
            return out;
        }
    }
    if (v.tag == PV_INT) {
        if (strcmp(field, "abs") == 0) {
            if (v.as.i == INT64_MIN) { prpl_fault("F002", "whole-number overflow", 0); return pv_int(0); }
            return pv_int(v.as.i < 0 ? -v.as.i : v.as.i);
        }
        if (strcmp(field, "is_even") == 0) return pv_bool((v.as.i % 2) == 0);
        if (strcmp(field, "is_odd") == 0) return pv_bool((v.as.i % 2) != 0);
        if (strcmp(field, "sign") == 0) return pv_int(v.as.i > 0 ? 1 : (v.as.i < 0 ? -1 : 0));
    }
    if (v.tag == PV_FLOAT) {
        if (strcmp(field, "abs") == 0) return pv_float(fabs(v.as.f));
        if (strcmp(field, "floor") == 0) return pv_int((int64_t)floor(v.as.f));
        if (strcmp(field, "ceil") == 0) return pv_int((int64_t)ceil(v.as.f));
        if (strcmp(field, "round") == 0) return pv_int((int64_t)llround(v.as.f));
        if (strcmp(field, "is_finite") == 0) return pv_bool(!(v.as.f != v.as.f) && ((v.as.f - v.as.f) == 0.0));
        if (strcmp(field, "is_nan") == 0) return pv_bool(v.as.f != v.as.f);
    }
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(field, "message") == 0) return pv_text(v.as.err->msg);
        if (strcmp(field, "path") == 0) return pv_text(v.as.err->path ? v.as.err->path : "");
    }
    if (v.tag == PV_ENUM && v.as.en && strcmp(field, "message") == 0 && strcmp(v.as.en->enum_name, "MemoryError") == 0 && v.as.en->fields && v.as.en->fields->len >= 2) {
        char buf[160];
        snprintf(buf, sizeof(buf), "memory is full: %" PRId64 " more bytes were needed, and the limit is %" PRId64,
            v.as.en->fields->items[0].as.i, v.as.en->fields->items[1].as.i);
        return pv_text(prpl_rt_strdup(buf));
    }
    return pv_null();
}

static prpl_val_t pv_call_val(prpl_val_t callee, int argc, const prpl_val_t *argv) {
    if (callee.tag == PV_FN && callee.as.cl.fn) {
        return callee.as.cl.fn(callee.as.cl.env, argc, argv);
    }
    return pv_null();
}

static prpl_val_t pv_sort_list(prpl_val_t v) {
    prpl_val_t out = pv_clone(v);
    if (out.tag != PV_LIST || !out.as.list) return out;
    int64_t n = out.as.list->len;
    for (int64_t i = 1; i < n; ++i) {
        prpl_val_t key = out.as.list->items[i];
        int64_t j = i - 1;
        while (j >= 0 && pv_cmp_raw(out.as.list->items[j], key) > 0) {
            out.as.list->items[j + 1] = out.as.list->items[j];
            j--;
        }
        out.as.list->items[j + 1] = key;
    }
    return out;
}

static bool pv_blank_text(prpl_val_t value) {
    if (value.tag != PV_TEXT)
        return false;
    const char *p = value.as.s;
    while (*p == ' ' || (*p >= '\t' && *p <= '\r'))
        ++p;
    return *p == '\0';
}

static prpl_val_t pv_parse_decimal_int(const char *text) {
    while (*text == ' ' || (*text >= '\t' && *text <= '\r'))
        ++text;
    bool negative = *text == '-';
    if (negative || *text == '+')
        ++text;
    if (*text < '0' || *text > '9')
        return pv_err("ValidationError", "expected int");
    const uint64_t limit = (uint64_t)INT64_MAX + (negative ? 1u : 0u);
    uint64_t magnitude = 0;
    while (*text >= '0' && *text <= '9') {
        unsigned digit = (unsigned)(*text++ - '0');
        if (magnitude > (limit - digit) / 10u)
            return pv_err("ValidationError", "int out of range");
        magnitude = magnitude * 10u + digit;
    }
    while (*text == ' ' || (*text >= '\t' && *text <= '\r'))
        ++text;
    if (*text)
        return pv_err("ValidationError", "expected int");
    if (negative && magnitude == limit)
        return pv_int(INT64_MIN);
    return pv_int(negative ? -(int64_t)magnitude : (int64_t)magnitude);
}

static prpl_val_t pv_as_cast(prpl_val_t v, const char *target) {
    if (v.tag == PV_ERR) return v;
    if (strcmp(target, "null") == 0)
        return v.tag == PV_NULL ? v : pv_err("ValidationError", "expected null");
    if (strcmp(target, "int") == 0) {
        if (v.tag == PV_INT) return v;
        if (v.tag == PV_TEXT)
            return pv_parse_decimal_int(v.as.s);
        return pv_err("ValidationError", "expected int");
    }
    if (strcmp(target, "float") == 0) {
        if (v.tag == PV_FLOAT) return v;
        if (v.tag == PV_INT) return pv_float((double)v.as.i);
        if (v.tag == PV_TEXT) {
            char *end = NULL;
            double parsed = strtod(v.as.s, &end);
            if (end && end != v.as.s && *end == '\0') return pv_float(parsed);
            return pv_err("ValidationError", "not a valid float");
        }
        return pv_err("ValidationError", "expected float");
    }
    if (strcmp(target, "text") == 0) return pv_text(pv_to_str(v));
    if (strcmp(target, "bool") == 0) {
        if (v.tag == PV_BOOL) return v;
        if (v.tag == PV_TEXT) {
            if (strcmp(v.as.s, "true") == 0) return pv_bool(true);
            if (strcmp(v.as.s, "false") == 0) return pv_bool(false);
        }
        return pv_err("ValidationError", "expected bool");
    }
    return v;
}

static prpl_val_t pv_builtin_matmul(int argc, const prpl_val_t *argv) {
    if (argc < 2 || argv[0].tag != PV_LIST || argv[1].tag != PV_LIST) return pv_null();
    prpl_vlist_t *a = argv[0].as.list, *b = argv[1].as.list;
    if (!a || !b || a->len == 0 || b->len == 0) return pv_list_new();
    int64_t rows = a->len;
    if (a->items[0].tag != PV_LIST || !a->items[0].as.list ||
        b->items[0].tag != PV_LIST || !b->items[0].as.list) {
        prpl_fault("F003", "matmul expects 2D matrices", 0);
        return pv_list_new();
    }
    int64_t inner = a->items[0].as.list->len;
    int64_t cols = b->items[0].as.list->len;
    if (b->len < inner) {
        prpl_fault("F003", "matmul inner dimension mismatch", 0);
        return pv_list_new();
    }
    for (int64_t i = 0; i < rows; ++i) {
        if (a->items[i].tag != PV_LIST || !a->items[i].as.list || a->items[i].as.list->len < inner) {
            prpl_fault("F003", "matmul jagged left matrix", 0);
            return pv_list_new();
        }
    }
    for (int64_t k = 0; k < inner; ++k) {
        if (b->items[k].tag != PV_LIST || !b->items[k].as.list || b->items[k].as.list->len < cols) {
            prpl_fault("F003", "matmul jagged right matrix", 0);
            return pv_list_new();
        }
    }
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < rows; ++i) {
        prpl_val_t row = pv_list_new();
        for (int64_t j = 0; j < cols; ++j) {
            double acc = 0.0;
            for (int64_t k = 0; k < inner; ++k) {
                prpl_val_t av = a->items[i].as.list->items[k];
                prpl_val_t bv = b->items[k].as.list->items[j];
                double af = av.tag == PV_FLOAT ? av.as.f : (double)av.as.i;
                double bf = bv.tag == PV_FLOAT ? bv.as.f : (double)bv.as.i;
                acc += af * bf;
            }
            pv_list_push_mut(row.as.list, pv_float(acc));
        }
        pv_list_push_mut(out.as.list, row);
    }
    return out;
}

static prpl_val_t pv_builtin_read(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
#ifdef PRPL_WASM_NO_FS
    (void)argv;
    return pv_err("IoError", "filesystem capability disabled in WASI");
#else
    const char *path = pv_to_str(argv[0]);
    FILE *fp = fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    fseek(fp, 0, SEEK_END);
    long sz = ftell(fp);
    if (sz < 0) { fclose(fp); return pv_err("IoError", "cannot read file"); }
    fseek(fp, 0, SEEK_SET);
    char *buf = (char *)prpl_rt_alloc((size_t)sz + 1);
    size_t got = fread(buf, 1, (size_t)sz, fp);
    buf[got] = '\0';
    fclose(fp);
    return pv_text(buf);
#endif
}

typedef enum {
    SOP_FILTER = 1,
    SOP_MAP = 2,
    SOP_TAKE = 3
} prpl_sop_kind_t;

typedef struct prpl_stream_op {
    prpl_sop_kind_t kind;
    prpl_val_t fn;
    int64_t remaining;
    struct prpl_stream_op *next;
} prpl_stream_op_t;

struct prpl_vstream {
    void *frame;
    prpl_step_val_fn_t step;
    prpl_stream_op_t *ops_head;
    prpl_stream_op_t *ops_tail;
};

static prpl_val_t pv_stream_new(void *frame, prpl_step_val_fn_t step) {
    prpl_vstream_t *st = (prpl_vstream_t *)prpl_rt_alloc(sizeof(prpl_vstream_t));
    st->frame = frame;
    st->step = step;
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_STREAM; v.as.stream = st; return v;
}

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
typedef struct {
    prpl_fs_node_t *node;
    size_t lcap;
} prpl_file_lines_frame_t;

static bool pv_file_lines_step(void *raw_frame, prpl_val_t *out) {
    prpl_file_lines_frame_t *f = (prpl_file_lines_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp) return false;
    size_t len = 0;
    for (;;) {
        if (len + 2 >= f->lcap) {
            size_t ncap = f->lcap * 2u;
            char *nb = (char *)realloc(f->node->buf1, ncap);
            if (!nb) { prpl_fs_node_close(f->node); return false; }
            f->node->buf1 = nb;
            f->lcap = ncap;
        }
        char *res = fgets(f->node->buf1 + len, (int)(f->lcap - len), f->node->fp);
        if (!res) {
            if (len == 0) {
                prpl_fs_node_close(f->node);
                return false;
            }
            break;
        }
        size_t chunk = strlen(res);
        len += chunk;
        if (len > 0 && f->node->buf1[len - 1] == '\n') {
            break;
        }
    }
    while (len > 0 && (f->node->buf1[len - 1] == '\n' || f->node->buf1[len - 1] == '\r')) {
        f->node->buf1[--len] = '\0';
    }
    char *cp = (char *)prpl_rt_alloc(len + 1u);
    memcpy(cp, f->node->buf1, len);
    cp[len] = '\0';
    *out = pv_text(cp);
    return true;
}

static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
    const char *path = pv_to_str(argv[0]);
    bool is_stdin = (strcmp(path, "-") == 0);
    FILE *fp = is_stdin ? stdin : fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) { if (!is_stdin) fclose(fp); return pv_err("IoError", "out of memory"); }
    size_t lcap = 65536u;
    node->buf1 = (char *)malloc(lcap);
    node->buf2 = is_stdin ? NULL : (char *)malloc(65536u);
    if (!node->buf1 || (!is_stdin && !node->buf2)) {
        free(node->buf1); free(node->buf2); free(node);
        if (!is_stdin) fclose(fp);
        return pv_err("IoError", "out of memory");
    }
    if (!is_stdin && node->buf2) {
        setvbuf(fp, node->buf2, _IOFBF, 65536u);
    }
    node->fp = fp;
    node->is_stdin = is_stdin;
    node->next = g_prpl_fs_nodes;
    g_prpl_fs_nodes = node;
    prpl_file_lines_frame_t *fr = (prpl_file_lines_frame_t *)prpl_rt_alloc(sizeof(prpl_file_lines_frame_t));
    fr->node = node;
    fr->lcap = lcap;
    return pv_stream_new(fr, pv_file_lines_step);
}

typedef struct {
    prpl_fs_node_t *node;
    size_t chunk_bytes;
    size_t carry_len;
    bool eof_hit;
} prpl_file_chunks_frame_t;

static bool pv_file_chunks_step(void *raw_frame, prpl_val_t *out) {
    prpl_file_chunks_frame_t *f = (prpl_file_chunks_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp) return false;
    char *cbuf = f->node->buf1;
    char *carry = f->node->buf2;
    size_t total = 0;
    if (f->carry_len > 0) {
        memcpy(cbuf, carry, f->carry_len);
        total = f->carry_len;
        f->carry_len = 0;
    }
    if (!f->eof_hit && total < f->chunk_bytes) {
        size_t need = f->chunk_bytes - total;
        size_t got = fread(cbuf + total, 1, need, f->node->fp);
        total += got;
        if (got < need && feof(f->node->fp)) {
            f->eof_hit = true;
        }
    }
    if (total == 0) {
        prpl_fs_node_close(f->node);
        return false;
    }
    size_t emit_len = total;
    if (!f->eof_hit) {
        size_t cut = total;
        while (cut > 0 && cbuf[cut - 1] != '\n') cut--;
        if (cut > 0 && cut < total) {
            f->carry_len = total - cut;
            memcpy(carry, cbuf + cut, f->carry_len);
            emit_len = cut;
        }
    }
    cbuf[emit_len] = '\0';
    char *cp = (char *)prpl_rt_alloc(emit_len + 1u);
    memcpy(cp, cbuf, emit_len);
    cp[emit_len] = '\0';
    *out = pv_text(cp);
    return true;
}

static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
    const char *path = pv_to_str(argv[0]);
    int64_t req = (argc >= 2 && argv[1].tag == PV_INT && argv[1].as.i > 0) ? argv[1].as.i : 262144;
    if (req < 1024) req = 1024;
    if (req > 4 * 1024 * 1024) req = 4 * 1024 * 1024;
    size_t chunk_bytes = (size_t)req;
    FILE *fp = fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) { fclose(fp); return pv_err("IoError", "out of memory"); }
    node->buf1 = (char *)malloc(chunk_bytes + 1u);
    node->buf2 = (char *)malloc(chunk_bytes + 1u);
    if (!node->buf1 || !node->buf2) {
        free(node->buf1); free(node->buf2); free(node); fclose(fp);
        return pv_err("IoError", "out of memory");
    }
    node->fp = fp;
    node->next = g_prpl_fs_nodes;
    g_prpl_fs_nodes = node;
    prpl_file_chunks_frame_t *fr = (prpl_file_chunks_frame_t *)prpl_rt_alloc(sizeof(prpl_file_chunks_frame_t));
    fr->node = node;
    fr->chunk_bytes = chunk_bytes;
    fr->carry_len = 0;
    fr->eof_hit = false;
    return pv_stream_new(fr, pv_file_chunks_step);
}
#else
static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    (void)argc; (void)argv;
    return pv_err("IoError", "streaming file IO unavailable on this target");
}
static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    (void)argc; (void)argv;
    return pv_err("IoError", "streaming file IO unavailable on this target");
}
#endif

static int64_t pv_monotonic_now_ns(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0) {
        return (int64_t)ts.tv_sec * INT64_C(1000000000) + (int64_t)ts.tv_nsec;
    }
#endif
    return 0;
}

static prpl_val_t pv_stream_add_op(prpl_val_t s, prpl_sop_kind_t kind, prpl_val_t fn, int64_t n) {
    if (s.tag != PV_STREAM || !s.as.stream) return s;
    prpl_stream_op_t *op = (prpl_stream_op_t *)prpl_rt_alloc(sizeof(prpl_stream_op_t));
    op->kind = kind;
    op->fn = fn;
    op->remaining = n;
    if (!s.as.stream->ops_head) {
        s.as.stream->ops_head = op;
        s.as.stream->ops_tail = op;
    } else {
        s.as.stream->ops_tail->next = op;
        s.as.stream->ops_tail = op;
    }
    return s;
}

static bool pv_stream_next(prpl_vstream_t *st, prpl_val_t *out) {
    if (!st || !st->step) return false;
    for (;;) {
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_TAKE && op->remaining <= 0) return false;
        }
        prpl_val_t cur;
        if (!st->step(st->frame, &cur)) return false;
        bool keep = true;
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_FILTER) {
                if (!pv_truthy(pv_call_val(op->fn, 1, &cur))) { keep = false; break; }
            } else if (op->kind == SOP_MAP) {
                cur = pv_call_val(op->fn, 1, &cur);
            } else if (op->kind == SOP_TAKE) {
                if (op->remaining <= 0) return false;
                op->remaining--;
            }
        }
        if (keep) { *out = cur; return true; }
    }
}

static int64_t pv_mem_size_val(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list) return 16 + v.as.list->len * 8;
    if (v.tag == PV_REC && v.as.rec) return 16 + v.as.rec->len * 16;
    if (v.tag == PV_TEXT && v.as.s) return 16 + (int64_t)strlen(v.as.s);
    return 0;
}

static prpl_val_t pv_stream_collect(prpl_val_t s) {
    if (s.tag == PV_LIST) return s;
    prpl_val_t out = pv_list_new();
    if (s.tag == PV_STREAM && s.as.stream) {
        prpl_val_t item;
        while (pv_stream_next(s.as.stream, &item)) {
            pv_list_push_mut(out.as.list, item);
        }
    }
    pv_mem_account(pv_mem_size_val(out));
    return out;
}

static double pv_tree_sum_f64(const double *vals, int64_t n) {
    if (n <= 0) return 0.0;
    int64_t nb = (n + 4095) / 4096;
    double *blocks = (double *)prpl_rt_alloc((size_t)nb * sizeof(double));
    for (int64_t b = 0; b < nb; ++b) {
        int64_t start = b * 4096;
        int64_t end = start + 4096;
        if (end > n) end = n;
        double acc = 0.0;
        for (int64_t i = start; i < end; ++i) acc += vals[i];
        blocks[b] = acc;
    }
    while (nb > 1) {
        int64_t nnb = (nb + 1) / 2;
        for (int64_t i = 0; i < nnb; ++i) {
            if (i * 2 + 1 < nb) blocks[i] = blocks[i * 2] + blocks[i * 2 + 1];
            else blocks[i] = blocks[i * 2];
        }
        nb = nnb;
    }
    return blocks[0];
}

static prpl_val_t pv_make_mem_full(int64_t needed, int64_t limit) {
    prpl_val_t args[2] = { pv_int(needed), pv_int(limit) };
    return pv_enum_new("MemoryError", "Full", 2, args);
}

