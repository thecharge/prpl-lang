static prpl_val_t pv_qty_parse(double v, const char *u) {
    int8_t m = 0, s = 0, kg = 0, a = 0;
    const char *p = u ? u : "";
    int sign = 1;
    while (*p) {
        if (*p == ' ' || *p == '*') { p++; continue; }
        if (*p == '/') { sign = -1; p++; continue; }
        int8_t *slot = NULL;
        if (p[0] == 'k' && p[1] == 'g') { slot = &kg; p += 2; }
        else if (p[0] == 'm') { slot = &m; p++; }
        else if (p[0] == 's') { slot = &s; p++; }
        else if (p[0] == 'A') { slot = &a; p++; }
        else { p++; continue; }
        int exp = 1;
        if (*p == '^') {
            p++;
            exp = (int)strtol(p, (char **)&p, 10);
        }
        if (slot) *slot = (int8_t)(*slot + sign * exp);
    }
    return pv_qty(v, m, s, kg, a);
}

static prpl_val_t pv_check_range(prpl_val_t v, bool has_lo, double lo, bool has_hi, double hi, int line) {
    double x = 0.0;
    if (v.tag == PV_INT) x = (double)v.as.i;
    else if (v.tag == PV_FLOAT) x = v.as.f;
    else if (v.tag == PV_TEXT) x = (double)prpl_utf8_len(v.as.s);
    else return v;
    if ((has_lo && x < lo) || (has_hi && x > hi)) {
        prpl_fault("F005", "value out of range", line);
    }
    return v;
}

static void pv_fmt_bound(char *buf, size_t cap, bool has, double val) {
    if (!has) { snprintf(buf, cap, "any"); return; }
    if (val == (double)(int64_t)val) snprintf(buf, cap, "%" PRId64, (int64_t)val);
    else snprintf(buf, cap, "%.15g", val);
}

static prpl_val_t pv_check_val_limits(prpl_val_t v, bool has_lo, double lo, bool has_hi, double hi, const char *custom_msg, const char *path) {
    if (v.tag == PV_ERR) return v;
    double x = 0.0;
    if (v.tag == PV_INT) x = (double)v.as.i;
    else if (v.tag == PV_FLOAT) x = v.as.f;
    else if (v.tag == PV_TEXT) x = (double)prpl_utf8_len(v.as.s);
    else return v;
    if ((has_lo && x < lo) || (has_hi && x > hi)) {
        if (custom_msg && custom_msg[0]) return pv_err_path("ValidationError", custom_msg, path);
        char b_lo[32], b_hi[32], msg[128];
        pv_fmt_bound(b_lo, sizeof(b_lo), has_lo, lo);
        pv_fmt_bound(b_hi, sizeof(b_hi), has_hi, hi);
        snprintf(msg, sizeof(msg), "must be from %s to %s", b_lo, b_hi);
        return pv_err_path("ValidationError", msg, path);
    }
    return v;
}

static bool pv_rec_has_all(prpl_val_t v, int nkeys, const char *const *keys) {
    if (v.tag != PV_REC || !v.as.rec) return false;
    for (int i = 0; i < nkeys; ++i) {
        bool ok = false;
        for (int64_t j = 0; j < v.as.rec->len; ++j) {
            if (strcmp(v.as.rec->entries[j].key, keys[i]) == 0) { ok = true; break; }
        }
        if (!ok) return false;
    }
    return true;
}

static void pv_json_skip_ws(const char **p) {
    while (**p == ' ' || **p == '\t' || **p == '\n' || **p == '\r') (*p)++;
}

static char *pv_json_parse_str(const char **p) {
    if (**p != '"') return NULL;
    (*p)++;
    const char *start = *p;
    const char *scan = start;
    bool has_esc = false;
    while (*scan && *scan != '"') {
        if (*scan == '\\') {
            has_esc = true;
            scan++;
            if (*scan) scan++;
        } else {
            scan++;
        }
    }
    size_t raw_len = (size_t)(scan - start);
    if (*scan == '"') *p = scan + 1;
    else *p = scan;
    char *out = (char *)prpl_rt_alloc(raw_len + 1u);
    if (!has_esc) {
        if (raw_len > 0u) memcpy(out, start, raw_len);
        out[raw_len] = '\0';
        return out;
    }
    size_t w = 0u;
    const char *q = start;
    while (q < scan) {
        if (*q == '\\' && (q + 1) < scan) {
            q++;
            char c = *q++;
            if (c == 'n') out[w++] = '\n';
            else if (c == 't') out[w++] = '\t';
            else if (c == 'r') out[w++] = '\r';
            else if (c == 'b') out[w++] = '\b';
            else if (c == 'f') out[w++] = '\f';
            else out[w++] = c;
        } else {
            out[w++] = *q++;
        }
    }
    out[w] = '\0';
    return out;
}

#define PRPL_JSON_MAX_DEPTH 128

static bool pv_json_skip_str(const char **p) {
    if (**p != '"') return false;
    (*p)++;
    while (**p && **p != '"') {
        if (**p == '\\' && (*p)[1]) (*p) += 2;
        else (*p)++;
    }
    if (**p != '"') return false;
    (*p)++;
    return true;
}

static bool pv_json_skip_val(const char **p, int depth) {
    if (depth > PRPL_JSON_MAX_DEPTH) return false;
    pv_json_skip_ws(p);
    char ch = **p;
    if (ch == '"') return pv_json_skip_str(p);
    if (ch == '{') {
        (*p)++;
        pv_json_skip_ws(p);
        if (**p == '}') { (*p)++; return true; }
        while (**p) {
            pv_json_skip_ws(p);
            if (!pv_json_skip_str(p)) return false;
            pv_json_skip_ws(p);
            if (**p != ':') return false;
            (*p)++;
            if (!pv_json_skip_val(p, depth + 1)) return false;
            pv_json_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == '}') { (*p)++; return true; }
            return false;
        }
        return false;
    }
    if (ch == '[') {
        (*p)++;
        pv_json_skip_ws(p);
        if (**p == ']') { (*p)++; return true; }
        while (**p) {
            if (!pv_json_skip_val(p, depth + 1)) return false;
            pv_json_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == ']') { (*p)++; return true; }
            return false;
        }
        return false;
    }
    if (strncmp(*p, "true", 4) == 0) { *p += 4; return true; }
    if (strncmp(*p, "false", 5) == 0) { *p += 5; return true; }
    if (strncmp(*p, "null", 4) == 0) { *p += 4; return true; }
    if (ch == '-' || (ch >= '0' && ch <= '9')) {
        if (**p == '-') (*p)++;
        if (**p < '0' || **p > '9') return false;
        while (**p >= '0' && **p <= '9') (*p)++;
        if (**p == '.') {
            (*p)++;
            while (**p >= '0' && **p <= '9') (*p)++;
        }
        if (**p == 'e' || **p == 'E') {
            (*p)++;
            if (**p == '+' || **p == '-') (*p)++;
            while (**p >= '0' && **p <= '9') (*p)++;
        }
        return true;
    }
    return false;
}

static prpl_val_t pv_json_parse_val_depth(const char **p, int depth);

/* Single-pass zero-DOM JSON schema projection parser (`Task 16.2`):
 * scans a JSON object once, compares raw key slices against `names[0..nfields]`,
 * parses ONLY requested schema fields, and skips unreferenced fields with zero allocations. */
static prpl_val_t pv_json_extract_fields(prpl_val_t v, int nfields, const char *const *names) {
    if (v.tag == PV_ERR) return v;
    if (v.tag == PV_REC) return v;
    if (v.tag != PV_TEXT || !v.as.s) return pv_err("ValidationError", "expected json text");
    const char *p = v.as.s;
    pv_json_skip_ws(&p);
    if (*p != '{') return pv_err("ValidationError", "expected json object");
    p++;
    prpl_val_t rec = pv_rec_new();
    pv_json_skip_ws(&p);
    if (*p == '}') return rec;
    while (*p) {
        pv_json_skip_ws(&p);
        if (*p != '"') return pv_err("ValidationError", "invalid json key");
        const char *kstart = p + 1;
        const char *kscan = kstart;
        bool k_esc = false;
        while (*kscan && *kscan != '"') {
            if (*kscan == '\\' && kscan[1]) { k_esc = true; kscan += 2; }
            else kscan++;
        }
        if (*kscan != '"') return pv_err("ValidationError", "unterminated json key");
        size_t klen = (size_t)(kscan - kstart);
        int match_idx = -1;
        if (!k_esc) {
            for (int i = 0; i < nfields; ++i) {
                if (strlen(names[i]) == klen && memcmp(names[i], kstart, klen) == 0) {
                    match_idx = i;
                    break;
                }
            }
            p = kscan + 1;
        } else {
            char *kdec = pv_json_parse_str(&p);
            if (!kdec) return pv_err("ValidationError", "invalid json key");
            for (int i = 0; i < nfields; ++i) {
                if (strcmp(names[i], kdec) == 0) {
                    match_idx = i;
                    break;
                }
            }
        }
        pv_json_skip_ws(&p);
        if (*p != ':') return pv_err("ValidationError", "expected ':'");
        p++;
        if (match_idx >= 0) {
            prpl_val_t fv = pv_json_parse_val_depth(&p, 1);
            if (fv.tag == PV_ERR) return fv;
            pv_rec_set_mut(rec.as.rec, names[match_idx], fv);
        } else {
            if (!pv_json_skip_val(&p, 1)) {
                return pv_err("ValidationError", "invalid json value");
            }
        }
        pv_json_skip_ws(&p);
        if (*p == ',') { p++; continue; }
        if (*p == '}') { p++; return rec; }
        return pv_err("ValidationError", "expected '}'");
    }
    return pv_err("ValidationError", "unterminated json object");
}

static prpl_val_t pv_json_parse_val_depth(const char **p, int depth) {
    if (depth > PRPL_JSON_MAX_DEPTH) {
        return pv_err("ValidationError", "json nesting depth exceeded");
    }
    pv_json_skip_ws(p);
    if (**p == '{') {
        (*p)++;
        prpl_val_t rec = pv_rec_new();
        pv_json_skip_ws(p);
        if (**p == '}') { (*p)++; return rec; }
        while (**p) {
            pv_json_skip_ws(p);
            char *k = pv_json_parse_str(p);
            if (!k) return pv_err("ValidationError", "invalid json key");
            pv_json_skip_ws(p);
            if (**p != ':') return pv_err("ValidationError", "expected ':'");
            (*p)++;
            prpl_val_t v = pv_json_parse_val_depth(p, depth + 1);
            if (v.tag == PV_ERR) return v;
            pv_rec_set_mut(rec.as.rec, k, v);
            pv_json_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == '}') { (*p)++; return rec; }
            return pv_err("ValidationError", "expected '}'");
        }
        return pv_err("ValidationError", "unterminated json object");
    }
    if (**p == '[') {
        (*p)++;
        prpl_val_t lst = pv_list_new();
        pv_json_skip_ws(p);
        if (**p == ']') { (*p)++; return lst; }
        while (**p) {
            prpl_val_t item = pv_json_parse_val_depth(p, depth + 1);
            if (item.tag == PV_ERR) return item;
            pv_list_push_mut(lst.as.list, item);
            pv_json_skip_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == ']') { (*p)++; return lst; }
            return pv_err("ValidationError", "expected ']'");
        }
        return pv_err("ValidationError", "unterminated json array");
    }
    if (**p == '"') {
        char *s = pv_json_parse_str(p);
        return s ? pv_text(s) : pv_err("ValidationError", "invalid json string");
    }
    if (strncmp(*p, "true", 4) == 0) { *p += 4; return pv_bool(true); }
    if (strncmp(*p, "false", 5) == 0) { *p += 5; return pv_bool(false); }
    if (strncmp(*p, "null", 4) == 0) { *p += 4; return pv_null(); }
    if (**p == '-' || (**p >= '0' && **p <= '9')) {
        const char *start = *p;
        bool is_f = false;
        if (**p == '-') (*p)++;
        while (**p >= '0' && **p <= '9') (*p)++;
        if (**p == '.' || **p == 'e' || **p == 'E') {
            is_f = true;
            char *end = NULL;
            double d = strtod(start, &end);
            *p = end;
            return pv_float(d);
        }
        (void)is_f;
        return pv_int(strtoll(start, NULL, 10));
    }
    return pv_err("ValidationError", "invalid json");
}

static prpl_val_t pv_parse_json(prpl_val_t v) {
    if (v.tag == PV_ERR) return v;
    if (v.tag == PV_REC || v.tag == PV_LIST) return v;
    if (v.tag != PV_TEXT) return pv_err("ValidationError", "expected json text");
    const char *p = v.as.s;
    return pv_json_parse_val_depth(&p, 0);
}

struct prpl_vring {
    prpl_val_t *slots;
    int64_t cap;
    int64_t head;
    int64_t len;
};

struct prpl_vboard {
    prpl_vrec_t *table;
};

static prpl_val_t pv_std_queue(const char *method, int argc, const prpl_val_t *argv, int line) {
    if (strcmp(method, "ring") == 0 && argc >= 1) {
        int64_t cap = argv[0].tag == PV_INT ? argv[0].as.i : 0;
        if (cap <= 0) prpl_fault("F005", "ring capacity must be positive", line);
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_val_t))) {
            prpl_fault("F008", "ring capacity overflow", line);
            return pv_null();
        }
        prpl_vring_t *r = (prpl_vring_t *)prpl_rt_alloc(sizeof(prpl_vring_t));
        r->slots = (prpl_val_t *)prpl_rt_alloc((size_t)cap * sizeof(prpl_val_t));
        r->cap = cap; r->head = 0; r->len = 0;
        prpl_val_t out; memset(&out, 0, sizeof(out)); out.tag = PV_RING; out.as.ring = r;
        return out;
    }
    if (argc < 1 || argv[0].tag != PV_RING || !argv[0].as.ring) return pv_null();
    prpl_vring_t *r = argv[0].as.ring;
    if (strcmp(method, "push") == 0 && argc >= 2) {
        if (r->len < r->cap) {
            r->slots[(r->head + r->len) % r->cap] = argv[1];
            r->len++;
            return pv_null();
        }
        prpl_val_t evicted = r->slots[r->head];
        r->slots[r->head] = argv[1];
        r->head = (r->head + 1) % r->cap;
        return evicted;
    }
    if (strcmp(method, "pop") == 0) {
        if (r->len == 0) return pv_null();
        prpl_val_t item = r->slots[r->head];
        r->head = (r->head + 1) % r->cap;
        r->len--;
        return item;
    }
    if (strcmp(method, "items") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < r->len; ++i) {
            pv_list_push_mut(out.as.list, r->slots[(r->head + i) % r->cap]);
        }
        return out;
    }
    if (strcmp(method, "len") == 0) return pv_int(r->len);
    return pv_null();
}

static prpl_val_t pv_std_board(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "open") == 0) {
        prpl_vboard_t *b = (prpl_vboard_t *)prpl_rt_alloc(sizeof(prpl_vboard_t));
        b->table = pv_rec_alloc(8);
        prpl_val_t out; memset(&out, 0, sizeof(out)); out.tag = PV_BOARD; out.as.board = b;
        return out;
    }
    if (argc < 1 || argv[0].tag != PV_BOARD || !argv[0].as.board) return pv_null();
    prpl_vboard_t *b = argv[0].as.board;
    if ((strcmp(method, "put") == 0 || strcmp(method, "set") == 0) && argc >= 3) {
        pv_rec_set_mut(b->table, pv_to_str(argv[1]), argv[2]);
        return pv_null();
    }
    if (strcmp(method, "get") == 0 && argc >= 2) {
        prpl_val_t rec; memset(&rec, 0, sizeof(rec)); rec.tag = PV_REC; rec.as.rec = b->table;
        return pv_rec_get_field(rec, pv_to_str(argv[1]));
    }
    if (strcmp(method, "get_or_make") == 0 && argc >= 3) {
        const char *k = pv_to_str(argv[1]);
        for (int64_t i = 0; i < b->table->len; ++i) {
            if (strcmp(b->table->entries[i].key, k) == 0) return b->table->entries[i].val;
        }
        prpl_val_t made = pv_call_val(argv[2], 0, NULL);
        pv_rec_set_mut(b->table, k, made);
        return made;
    }
    if (strcmp(method, "len") == 0) {
        return pv_int(b->table->len);
    }
    if (strcmp(method, "keys") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < b->table->len; ++i) {
            pv_list_push_mut(out.as.list, pv_text(b->table->entries[i].key));
        }
        return out;
    }
    if (strcmp(method, "delete") == 0 && argc >= 2) {
        const char *k = pv_to_str(argv[1]);
        for (int64_t i = 0; i < b->table->len; ++i) {
            if (strcmp(b->table->entries[i].key, k) == 0) {
                for (int64_t j = i; j + 1 < b->table->len; ++j) {
                    b->table->entries[j] = b->table->entries[j + 1];
                }
                b->table->len--;
                return pv_bool(true);
            }
        }
        return pv_bool(false);
    }
    return pv_null();
}

static prpl_val_t pv_std_bits(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "add_carry") == 0 && argc >= 3) {
        uint64_t a = (uint64_t)argv[0].as.i;
        uint64_t b = (uint64_t)argv[1].as.i;
        uint64_t c = (uint64_t)argv[2].as.i;
        uint64_t s1 = a + b;
        uint64_t c1 = (s1 < a) ? 1ULL : 0ULL;
        uint64_t s2 = s1 + c;
        uint64_t c2 = (s2 < s1) ? 1ULL : 0ULL;
        prpl_val_t out = pv_rec_new();
        pv_rec_set_mut(out.as.rec, "sum", pv_int((int64_t)s2));
        pv_rec_set_mut(out.as.rec, "carry", pv_int((int64_t)(c1 | c2)));
        return out;
    }
    if (argc >= 2) {
        uint64_t a = (uint64_t)argv[0].as.i, b = (uint64_t)argv[1].as.i;
        if (strcmp(method, "and") == 0) return pv_int((int64_t)(a & b));
        if (strcmp(method, "or") == 0) return pv_int((int64_t)(a | b));
        if (strcmp(method, "xor") == 0) return pv_int((int64_t)(a ^ b));
        if (strcmp(method, "shl") == 0) return pv_int((int64_t)(a << (b & 63U)));
        if (strcmp(method, "shr") == 0) return pv_int((int64_t)(a >> (b & 63U)));
        if (strcmp(method, "wrap_add") == 0) return pv_int((int64_t)(a + b));
        if (strcmp(method, "wrap_sub") == 0) return pv_int((int64_t)(a - b));
        if (strcmp(method, "wrap_mul") == 0) return pv_int((int64_t)(a * b));
    }
    if (strcmp(method, "not") == 0 && argc >= 1) return pv_int((int64_t)(~(uint64_t)argv[0].as.i));
    return pv_int(0);
}

static prpl_val_t pv_std_html(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "escape") == 0 && argc >= 1) {
        const char *s = pv_to_str(argv[0]);
        prpl_sbuf_t sb = { NULL, 0, 0 };
        for (const char *p = s; *p; ++p) {
            if (*p == '&') sb_append(&sb, "&amp;");
            else if (*p == '<') sb_append(&sb, "&lt;");
            else if (*p == '>') sb_append(&sb, "&gt;");
            else if (*p == '"') sb_append(&sb, "&quot;");
            else if (*p == '\'') sb_append(&sb, "&#x27;");
            else sb_append_n(&sb, p, 1);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    return pv_null();
}

static prpl_val_t pv_std_text(const char *method, int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_null();
    if (strcmp(method, "join") == 0) {
        prpl_val_t sep = argc >= 2 ? argv[1] : pv_text("");
        return pv_method(argv[0], "join", 1, &sep, 0);
    }
    prpl_val_t s = argv[0].tag == PV_TEXT ? argv[0] : pv_text(pv_to_str(argv[0]));
    if (strcmp(method, "byte_len") == 0) {
        return pv_int(s.as.s ? (int64_t)strlen(s.as.s) : 0);
    }
    if (strcmp(method, "byte_at") == 0 && argc >= 2) {
        if (!s.as.s || argv[1].tag != PV_INT) return pv_int(0);
        int64_t idx = argv[1].as.i;
        size_t slen = strlen(s.as.s);
        if (idx < 0 || (size_t)idx >= slen) return pv_int(0);
        return pv_int((int64_t)(unsigned char)s.as.s[idx]);
    }
    if (strcmp(method, "trim") == 0 || strcmp(method, "upper") == 0 || strcmp(method, "lower") == 0) {
        return pv_method_text(s, method, 0, NULL);
    }
    if (strcmp(method, "split") == 0 && argc >= 2) {
        return pv_method_text(s, "split", 1, &argv[1]);
    }
    if (strcmp(method, "replace") == 0 && argc >= 3) {
        return pv_method_text(s, "replace", 2, &argv[1]);
    }
    return pv_null();
}

static int pv_cmp_f64_total(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    bool na = (da != da);
    bool nb = (db != db);
    if (na && nb) return 0;
    if (na) return 1;
    if (nb) return -1;
    return (da < db) ? -1 : ((da > db) ? 1 : 0);
}

static prpl_val_t pv_std_stats(const char *method, int argc, const prpl_val_t *argv) {
    if (argc < 1 || argv[0].tag != PV_LIST || !argv[0].as.list || argv[0].as.list->len == 0) {
        return pv_null();
    }
    int64_t n = argv[0].as.list->len;
    double *fs = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = argv[0].as.list->items[i];
        fs[i] = (it.tag == PV_FLOAT) ? it.as.f : ((it.tag == PV_INT) ? (double)it.as.i : 0.0);
    }
    if (strcmp(method, "mean") == 0) {
        return pv_float(pv_tree_sum_f64(fs, n) / (double)n);
    }
    if (strcmp(method, "median") == 0) {
        qsort(fs, (size_t)n, sizeof(double), pv_cmp_f64_total);
        int64_t mid = n / 2;
        if ((n % 2) == 1) return pv_float(fs[mid]);
        return pv_float(0.5 * (fs[mid - 1] + fs[mid]));
    }
    if (strcmp(method, "variance") == 0 || strcmp(method, "stddev") == 0) {
        double m = pv_tree_sum_f64(fs, n) / (double)n;
        double *sq = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
        for (int64_t i = 0; i < n; ++i) {
            double d = fs[i] - m;
            sq[i] = d * d;
        }
        double var = pv_tree_sum_f64(sq, n) / (double)n;
        return pv_float(strcmp(method, "stddev") == 0 ? sqrt(var) : var);
    }
    return pv_null();
}

static void pv_json_fmt_into(prpl_sbuf_t *sb, prpl_val_t v) {
    switch (v.tag) {
        case PV_NULL: sb_append(sb, "null"); break;
        case PV_BOOL: sb_append(sb, v.as.b ? "true" : "false"); break;
        case PV_INT: {
            char buf[32];
            snprintf(buf, sizeof(buf), "%" PRId64, v.as.i);
            sb_append(sb, buf);
            break;
        }
        case PV_FLOAT: {
            char buf[64];
            if ((v.as.f != v.as.f) || ((v.as.f - v.as.f) != 0.0)) sb_append(sb, "null");
            else { snprintf(buf, sizeof(buf), "%.17g", v.as.f); sb_append(sb, buf); }
            break;
        }
        case PV_TEXT: {
            sb_append_n(sb, "\"", 1);
            for (const char *p = v.as.s ? v.as.s : ""; *p; ++p) {
                if (*p == '"') sb_append(sb, "\\\"");
                else if (*p == '\\') sb_append(sb, "\\\\");
                else if (*p == '\n') sb_append(sb, "\\n");
                else if (*p == '\r') sb_append(sb, "\\r");
                else if (*p == '\t') sb_append(sb, "\\t");
                else sb_append_n(sb, p, 1);
            }
            sb_append_n(sb, "\"", 1);
            break;
        }
        case PV_LIST: {
            sb_append_n(sb, "[", 1);
            if (v.as.list) {
                for (int64_t i = 0; i < v.as.list->len; ++i) {
                    if (i > 0) sb_append_n(sb, ",", 1);
                    pv_json_fmt_into(sb, v.as.list->items[i]);
                }
            }
            sb_append_n(sb, "]", 1);
            break;
        }
        case PV_REC: {
            sb_append_n(sb, "{", 1);
            if (v.as.rec) {
                for (int64_t i = 0; i < v.as.rec->len; ++i) {
                    if (i > 0) sb_append_n(sb, ",", 1);
                    pv_json_fmt_into(sb, pv_text(v.as.rec->entries[i].key));
                    sb_append_n(sb, ":", 1);
                    pv_json_fmt_into(sb, v.as.rec->entries[i].val);
                }
            }
            sb_append_n(sb, "}", 1);
            break;
        }
        default: sb_append(sb, "null"); break;
    }
}

static prpl_val_t pv_std_json(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "parse") == 0 && argc >= 1) {
        const char *raw = pv_to_str(argv[0]);
        const char *p = raw;
        prpl_val_t parsed = pv_json_parse_val_depth(&p, 0);
        if (parsed.tag == PV_ERR) return parsed;
        pv_json_skip_ws(&p);
        if (*p != '\0') return pv_err("ValidationError", "invalid JSON");
        return pv_text(prpl_rt_strdup(raw));
    }
    if (strcmp(method, "decode") == 0 && argc >= 1) {
        const char *raw = pv_to_str(argv[0]);
        const char *p = raw;
        prpl_val_t parsed = pv_json_parse_val_depth(&p, 0);
        if (parsed.tag == PV_ERR) return parsed;
        pv_json_skip_ws(&p);
        if (*p != '\0') return pv_err("ValidationError", "invalid JSON");
        return parsed;
    }
    if (strcmp(method, "format") == 0 && argc >= 1) {
        prpl_sbuf_t sb = { NULL, 0, 0 };
        pv_json_fmt_into(&sb, argv[0]);
        return pv_text(sb.data ? sb.data : "null");
    }
    return pv_null();
}

static prpl_val_t pv_std_csv(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "parse") == 0 && argc >= 1) {
        return pv_text(prpl_rt_strdup(pv_to_str(argv[0])));
    }
    return pv_null();
}

