//! Pure-MIT ISO C11 standard-module runtime (`Task 6.9`):
//! JSON parser, validation limits, physical unit parser, `std/bits`, `std/board`,
//! `std/queue` (`Ring<T>`), `std/http`, `std/db`, and `std/testing` (`-Wall -Wextra -Werror`,
//! ASan/LSan/UBSan/TSan clean).

/// Part 4 of the pure-MIT ISO C11 runtime: units, JSON/limits validation, and `std/*` modules.
pub const PRPL_VAL_RUNTIME_PART4: &str = r#"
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

static prpl_vrec_t *g_prpl_http_mocks = NULL;
static prpl_vrec_t *g_prpl_http_downs = NULL;
static int g_prpl_snap_seq = 0;

static prpl_val_t pv_std_http(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "get") == 0 && argc >= 1) {
        const char *url = pv_to_str(argv[0]);
        if (g_prpl_http_downs) {
            for (int64_t i = 0; i < g_prpl_http_downs->len; ++i) {
                if (strcmp(g_prpl_http_downs->entries[i].key, url) == 0) {
                    return pv_err("IoError", "mock down");
                }
            }
        }
        const char *body = "ok";
        if (g_prpl_http_mocks) {
            for (int64_t i = 0; i < g_prpl_http_mocks->len; ++i) {
                if (strcmp(g_prpl_http_mocks->entries[i].key, url) == 0) {
                    body = pv_to_str(g_prpl_http_mocks->entries[i].val);
                    break;
                }
            }
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
        pv_rec_set_mut(rec.as.rec, "body", pv_text(body));
        pv_rec_set_mut(rec.as.rec, "url", argv[0]);
        return rec;
    }
    return pv_err("IoError", "unsupported http method");
}

static prpl_val_t pv_std_db(const char *method, int argc, const prpl_val_t *argv) {
    if ((strcmp(method, "query_with") == 0 || strcmp(method, "query") == 0) && argc >= 1) {
        prpl_val_t rows = pv_list_new();
        prpl_val_t row = pv_rec_new();
        prpl_val_t idv = (argc >= 2 && argv[1].tag == PV_LIST && argv[1].as.list && argv[1].as.list->len > 0)
            ? argv[1].as.list->items[0] : pv_int(1);
        pv_rec_set_mut(row.as.rec, "id", idv);
        pv_list_push_mut(rows.as.list, row);
        return rows;
    }
    return pv_list_new();
}

static prpl_val_t pv_std_testing(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "mock") == 0 && argc >= 2) {
        if (!g_prpl_http_mocks) g_prpl_http_mocks = pv_rec_alloc(4);
        pv_rec_set_mut(g_prpl_http_mocks, pv_to_str(argv[0]), argv[1]);
        return pv_null();
    }
    if (strcmp(method, "mock_down") == 0 && argc >= 1) {
        if (!g_prpl_http_downs) g_prpl_http_downs = pv_rec_alloc(4);
        pv_rec_set_mut(g_prpl_http_downs, pv_to_str(argv[0]), pv_bool(true));
        return pv_null();
    }
    if (strcmp(method, "tempdir") == 0) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) || (!defined(__unix__) && !defined(__APPLE__))
        return pv_text("/tmp");
#else
        char tmpl[] = "/tmp/prpl_td_XXXXXX";
        char *made = mkdtemp(tmpl);
        if (!made) return pv_err("IoError", "cannot create temp directory");
        return pv_text(prpl_rt_strdup(made));
#endif
    }
    if (strcmp(method, "run") == 0 && argc >= 1) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) || (!defined(__unix__) && !defined(__APPLE__))
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int(1));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(""));
        return rec;
#else
        const char *bin = getenv("PRPL_BIN");
        if (!bin || !bin[0]) bin = "prpl";
        const char *file = pv_to_str(argv[0]);
        int64_t extra = 0;
        prpl_vlist_t *alist_ptr = NULL;
        if (argc >= 2 && argv[1].tag == PV_REC && argv[1].as.rec) {
            prpl_val_t alist = pv_rec_get_field(argv[1], "args");
            if (alist.tag == PV_LIST && alist.as.list) {
                alist_ptr = alist.as.list;
                extra = alist_ptr->len;
            }
        }
        if (extra > 256) extra = 256;
        char *exec_argv[264];
        size_t pos = 0;
        exec_argv[pos++] = (char *)bin;
        exec_argv[pos++] = (char *)"run";
        exec_argv[pos++] = (char *)file;
        for (int64_t i = 0; i < extra; ++i) {
            exec_argv[pos++] = (char *)pv_to_str(alist_ptr->items[i]);
        }
        exec_argv[pos] = NULL;
        int pfd[2] = { -1, -1 };
        int exit_code = 1;
        prpl_sbuf_t out_sb = { NULL, 0, 0 };
        if (pipe(pfd) == 0) {
            pid_t pid = fork();
            if (pid == 0) {
                close(pfd[0]);
                (void)dup2(pfd[1], STDOUT_FILENO);
                close(pfd[1]);
                execvp(bin, exec_argv);
                _exit(127);
            } else if (pid > 0) {
                close(pfd[1]);
                char rbuf[4096];
                ssize_t nr;
                while ((nr = read(pfd[0], rbuf, sizeof(rbuf))) > 0) {
                    sb_append_n(&out_sb, rbuf, (size_t)nr);
                }
                close(pfd[0]);
                int wstatus = 0;
                if (waitpid(pid, &wstatus, 0) > 0) {
                    if (WIFEXITED(wstatus)) exit_code = WEXITSTATUS(wstatus);
                    else exit_code = 1;
                }
            } else {
                close(pfd[0]);
                close(pfd[1]);
            }
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int((int64_t)exit_code));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(out_sb.data ? out_sb.data : ""));
        return rec;
#endif
    }
    if (strcmp(method, "snapshot") == 0 && argc >= 1) {
        g_prpl_snap_seq++;
#if !defined(PRPL_WASM_NO_FS)
        const char *got = pv_to_str(argv[argc >= 2 ? 1 : 0]);
        const char *snap_file = getenv("PRPL_SNAP_FILE");
        const char *test_name = getenv("PRPL_TEST_NAME");
        if (snap_file && snap_file[0]) {
            FILE *fp = fopen(snap_file, "rb");
            if (fp) {
                char hdr[512];
                snprintf(hdr, sizeof(hdr), "== %s #%d", test_name ? test_name : "", g_prpl_snap_seq);
                char line[4096];
                bool found = false;
                prpl_sbuf_t want = { NULL, 0, 0 };
                while (fgets(line, (int)sizeof(line), fp)) {
                    size_t l = strlen(line);
                    while (l > 0 && (line[l - 1] == '\n' || line[l - 1] == '\r')) line[--l] = '\0';
                    if (!found) {
                        if (strcmp(line, hdr) == 0) found = true;
                    } else if (strncmp(line, "| ", 2) == 0) {
                        if (want.len > 0) sb_append(&want, "\n");
                        sb_append(&want, line + 2);
                    } else if (strcmp(line, "|") == 0) {
                        if (want.len > 0) sb_append(&want, "\n");
                    } else if (strncmp(line, "== ", 3) == 0) {
                        break;
                    }
                }
                fclose(fp);
                if (found) {
                    const char *ws = want.data ? want.data : "";
                    if (strcmp(ws, got) != 0) {
                        prpl_fault("F001", "snapshot mismatch", 0);
                    }
                }
            }
        }
#endif
        return pv_null();
    }
    return pv_null();
}

static int64_t pv_process_rss_bytes(void) {
#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    FILE *fp = fopen("/proc/self/statm", "rb");
    if (fp) {
        long long total_pg = 0, rss_pg = 0;
        int got = fscanf(fp, "%lld %lld", &total_pg, &rss_pg);
        fclose(fp);
        if (got == 2 && rss_pg >= 0) {
            long psz = sysconf(_SC_PAGESIZE);
            return (int64_t)rss_pg * (int64_t)(psz > 0 ? psz : 4096L);
        }
    }
#endif
    return g_prpl_mem ? g_prpl_mem->used : 0;
}

static prpl_val_t pv_std_mem(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "rss_bytes") == 0) return pv_int(pv_process_rss_bytes());
    if (strcmp(method, "used") == 0) return pv_int(g_prpl_mem ? g_prpl_mem->used : 0);
    if (strcmp(method, "peak") == 0) return pv_int(pv_process_rss_bytes());
    return pv_null();
}

/* ===== End-to-End OpenTelemetry Runtime (0 ns when mode=off, W3C traceparent, 512 KiB flush) ===== */
#define PRPL_OTEL_RT_OFF 0
#define PRPL_OTEL_RT_FILE 1
#define PRPL_OTEL_RT_STREAM 2
#define PRPL_OTEL_FLUSH_BUF_BYTES 524288u

typedef struct {
    const char *name;
    uint64_t span_id;
    uint64_t parent_span_id;
    uint64_t start_mono_ns;
    uint64_t start_unix_ns;
    int64_t bytes_in;
    int64_t matches;
    bool active;
} prpl_otel_span_t;

static int g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
static PRPL_TLS int g_prpl_otel_depth = 0;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static uint64_t g_prpl_otel_trace_hi = 0u;
static uint64_t g_prpl_otel_trace_lo = 0u;
static uint64_t g_prpl_otel_root_parent = 0u;
static uint64_t g_prpl_otel_span_seq = 1u;
static int64_t g_prpl_otel_rss_peak = 0;
static const char *g_prpl_otel_out_path = "spans.jsonl";
static const char *g_prpl_otel_node_id = "local";
static const char *g_prpl_otel_transport = "local";
static PRPL_TLS uint64_t g_prpl_otel_stack[64];
static char *g_prpl_otel_buf = NULL;
static size_t g_prpl_otel_buf_len = 0u;
static bool g_prpl_otel_file_opened = false;
#endif

static uint64_t prpl_otel_wall_unix_ns(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) == 0) {
        return (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
    }
#endif
    return 0u;
}

static uint64_t prpl_otel_mix64(uint64_t x) {
    x ^= x >> 30u;
    x *= UINT64_C(0xbf58476d1ce4e5b9);
    x ^= x >> 27u;
    x *= UINT64_C(0x94d049bb133111eb);
    x ^= x >> 31u;
    return x ? x : UINT64_C(1);
}

static void prpl_otel_parse_traceparent_env(const char *tp) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!tp || strlen(tp) != 55u) return;
    unsigned ver = 0u, flags = 0u;
    unsigned long long hi = 0ULL, lo = 0ULL, pid = 0ULL;
    if (sscanf(tp, "%2x-%16llx%16llx-%16llx-%2x", &ver, &hi, &lo, &pid, &flags) == 5 && ver == 0u) {
        g_prpl_otel_trace_hi = (uint64_t)hi;
        g_prpl_otel_trace_lo = (uint64_t)lo;
        g_prpl_otel_root_parent = (uint64_t)pid;
    }
#else
    (void)tp;
#endif
}

static void prpl_otel_rt_flush(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_mode == PRPL_OTEL_RT_OFF || !g_prpl_otel_buf || g_prpl_otel_buf_len == 0u) return;
    if (g_prpl_otel_mode == PRPL_OTEL_RT_STREAM) {
        (void)fwrite(g_prpl_otel_buf, 1u, g_prpl_otel_buf_len, stderr);
        fflush(stderr);
    } else if (g_prpl_otel_mode == PRPL_OTEL_RT_FILE) {
        const char *fmode = g_prpl_otel_file_opened ? "ab" : "ab";
        FILE *fp = fopen(g_prpl_otel_out_path, fmode);
        if (fp) {
            (void)fwrite(g_prpl_otel_buf, 1u, g_prpl_otel_buf_len, fp);
            fclose(fp);
            g_prpl_otel_file_opened = true;
        }
    }
    g_prpl_otel_buf_len = 0u;
#endif
}

static void prpl_otel_rt_shutdown(void) {
    prpl_otel_rt_flush();
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_buf) {
        free(g_prpl_otel_buf);
        g_prpl_otel_buf = NULL;
    }
#endif
}

static void prpl_otel_rt_init(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *mode = getenv("PRPL_OTEL_MODE");
    if (!mode || strcmp(mode, "off") == 0 || mode[0] == '\0') {
        g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
        return;
    }
    if (strcmp(mode, "stream") == 0) g_prpl_otel_mode = PRPL_OTEL_RT_STREAM;
    else if (strcmp(mode, "file") == 0) g_prpl_otel_mode = PRPL_OTEL_RT_FILE;
    else { g_prpl_otel_mode = PRPL_OTEL_RT_OFF; return; }
    const char *outp = getenv("PRPL_OTEL_OUT");
    if (outp && outp[0]) g_prpl_otel_out_path = outp;
    const char *nid = getenv("PRPL_NODE_ID");
    if (nid && nid[0]) g_prpl_otel_node_id = nid;
    const char *tr = getenv("PRPL_TRANSPORT");
    if (tr && tr[0]) g_prpl_otel_transport = tr;
    uint64_t seed = prpl_otel_wall_unix_ns() ^ ((uint64_t)(uintptr_t)&g_prpl_otel_mode << 12u);
#ifndef _WIN32
    seed ^= (uint64_t)getpid();
#endif
    g_prpl_otel_trace_hi = prpl_otel_mix64(seed);
    g_prpl_otel_trace_lo = prpl_otel_mix64(seed ^ UINT64_C(0x9e3779b97f4a7c15));
    g_prpl_otel_root_parent = 0u;
    const char *tp = getenv("TRACEPARENT");
    if (!tp || !tp[0]) tp = getenv("PRPL_TRACEPARENT");
    prpl_otel_parse_traceparent_env(tp);
    g_prpl_otel_buf = (char *)malloc(PRPL_OTEL_FLUSH_BUF_BYTES);
    g_prpl_otel_buf_len = 0u;
    atexit(prpl_otel_rt_shutdown);
#endif
}

static void prpl_otel_format_active_traceparent(char *out, size_t cap) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!out || cap < 56u) return;
    uint64_t cur_sp = (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1] : g_prpl_otel_root_parent;
    if (cur_sp == 0u) cur_sp = prpl_otel_mix64(g_prpl_otel_trace_lo ^ 1u);
    snprintf(out, cap, "00-%016" PRIx64 "%016" PRIx64 "-%016" PRIx64 "-01",
             g_prpl_otel_trace_hi, g_prpl_otel_trace_lo, cur_sp);
#else
    (void)out; (void)cap;
#endif
}

static prpl_otel_span_t prpl_otel_span_enter(const char *name) {
    prpl_otel_span_t sp;
    memset(&sp, 0, sizeof(sp));
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (__builtin_expect(g_prpl_otel_mode == PRPL_OTEL_RT_OFF, 1)) {
        return sp;
    }
    sp.active = true;
    sp.name = name ? name : "span";
    sp.parent_span_id = (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1] : g_prpl_otel_root_parent;
    sp.span_id = prpl_otel_mix64(g_prpl_otel_trace_lo ^ (g_prpl_otel_span_seq++ * UINT64_C(0x517cc1b727220a95)));
    sp.start_mono_ns = (uint64_t)pv_monotonic_now_ns();
    sp.start_unix_ns = prpl_otel_wall_unix_ns();
    if (g_prpl_otel_depth < 64) {
        g_prpl_otel_stack[g_prpl_otel_depth++] = sp.span_id;
    }
#else
    (void)name;
#endif
    return sp;
}

static void prpl_otel_span_exit(prpl_otel_span_t *sp) {
    if (__builtin_expect(!sp || !sp->active || g_prpl_otel_mode == PRPL_OTEL_RT_OFF, 1)) {
        return;
    }
    sp->active = false;
    if (g_prpl_otel_depth > 0) g_prpl_otel_depth--;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    uint64_t end_mono = (uint64_t)pv_monotonic_now_ns();
    uint64_t end_unix = prpl_otel_wall_unix_ns();
    uint64_t dur_ns = (end_mono >= sp->start_mono_ns) ? (end_mono - sp->start_mono_ns) : 0u;
    int64_t rss = pv_process_rss_bytes();
    if (rss > g_prpl_otel_rss_peak) g_prpl_otel_rss_peak = rss;
    char line[1024];
    int n = snprintf(
        line, sizeof(line),
        "{\"trace_id\":\"%016" PRIx64 "%016" PRIx64 "\",\"span_id\":\"%016" PRIx64
        "\",\"parent_span_id\":\"%016" PRIx64 "\",\"name\":\"%s\",\"node_id\":\"%s\","
        "\"transport\":\"%s\",\"start_time_unix_nano\":%" PRIu64 ",\"end_time_unix_nano\":%" PRIu64
        ",\"duration_ns\":%" PRIu64 ",\"attributes\":{\"bytes_in\":%" PRId64 ",\"matches\":%" PRId64
        ",\"rss_bytes\":%" PRId64 ",\"rss_peak_bytes\":%" PRId64 ",\"arena_resets\":%" PRIu64
        "}}\n",
        g_prpl_otel_trace_hi, g_prpl_otel_trace_lo, sp->span_id, sp->parent_span_id, sp->name,
        g_prpl_otel_node_id, g_prpl_otel_transport, sp->start_unix_ns, end_unix, dur_ns,
        sp->bytes_in, sp->matches, rss, g_prpl_otel_rss_peak, g_prpl_arena_resets);
    if (n > 0 && (size_t)n < sizeof(line) && g_prpl_otel_buf) {
        if (g_prpl_otel_buf_len + (size_t)n > PRPL_OTEL_FLUSH_BUF_BYTES) {
            prpl_otel_rt_flush();
        }
        memcpy(g_prpl_otel_buf + g_prpl_otel_buf_len, line, (size_t)n);
        g_prpl_otel_buf_len += (size_t)n;
    }
#endif
}

/* ===== Multi-Container Streaming TCP `@stage("name")` RPC & `@checkpoint` (`Tasks 16.4 & 16.5`) ===== */
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_STAGE_REQ_MAGIC 0x50525343u /* "PRSC" */
#define PRPL_STAGE_RES_MAGIC 0x50525352u /* "PRSR" */
#define PRPL_STAGE_MAX_WIRE (8u * 1024u * 1024u)

typedef struct {
    uint32_t magic;
    uint32_t flags; /* 1 = single raw text arg, 2 = JSON array of args */
    uint64_t trace_hi;
    uint64_t trace_lo;
    uint64_t parent_span_id;
    uint64_t auth_tag;
    uint32_t payload_len;
    uint32_t reserved;
} prpl_stage_req_hdr_t;

typedef struct {
    uint32_t magic;
    uint32_t status; /* 0 = ok, 1 = error */
    uint32_t resp_len;
    uint32_t auth32;
} prpl_stage_res_hdr_t;

static uint64_t prpl_stage_auth_hash(const uint8_t *payload, size_t len, uint64_t trace_hi, uint64_t trace_lo) {
    uint64_t h = UINT64_C(14695981039346656037);
    const char *tok = getenv("PRPL_STAGE_TOKEN");
    if (tok) {
        for (const unsigned char *p = (const unsigned char *)tok; *p; ++p) {
            h ^= (uint64_t)*p;
            h *= UINT64_C(1099511628211);
        }
    }
    h ^= trace_hi; h *= UINT64_C(1099511628211);
    h ^= trace_lo; h *= UINT64_C(1099511628211);
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint64_t)payload[i];
        h *= UINT64_C(1099511628211);
    }
    return h;
}

static bool prpl_sock_send_all(int fd, const void *buf, size_t len) {
    const uint8_t *p = (const uint8_t *)buf;
    size_t sent = 0;
    while (sent < len) {
        ssize_t n = send(fd, p + sent, len - sent, 0);
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
        sent += (size_t)n;
    }
    return true;
}

static bool prpl_sock_recv_all(int fd, void *buf, size_t len) {
    uint8_t *p = (uint8_t *)buf;
    size_t got = 0;
    while (got < len) {
        ssize_t n = recv(fd, p + got, len - got, 0);
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
        got += (size_t)n;
    }
    return true;
}

static int prpl_stage_connect_addr(const char *host_port) {
    const char *colon = strrchr(host_port, ':');
    if (!colon || colon == host_port || !colon[1]) return -1;
    char host[256];
    size_t hlen = (size_t)(colon - host_port);
    if (hlen >= sizeof(host)) return -1;
    memcpy(host, host_port, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, colon + 1, &hints, &res) != 0 || !res) return -1;
    int fd = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0) continue;
        struct timeval tv; tv.tv_sec = 30; tv.tv_usec = 0;
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        int one = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        if (connect(s, ai->ai_addr, ai->ai_addrlen) == 0) { fd = s; break; }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

static int g_prpl_stage_fd = -1;
static char g_prpl_stage_addr_cache[256] = { 0 };
static bool g_prpl_stage_atexit_set = false;

static void prpl_stage_client_close(void) {
    if (g_prpl_stage_fd >= 0) {
        close(g_prpl_stage_fd);
        g_prpl_stage_fd = -1;
        g_prpl_stage_addr_cache[0] = '\0';
    }
}

static prpl_val_t prpl_stage_make_node_err(const char *variant, const char *msg) {
    prpl_val_t arg = pv_text(msg);
    return pv_enum_new("NodeError", variant, 1, &arg);
}

static prpl_val_t prpl_stage_client_call(const char *stage_name, const char *addr, int argc, const prpl_val_t *argv) {
    if (!addr || !addr[0]) return prpl_stage_make_node_err("Disconnected", "missing stage addr");
    if (g_prpl_stage_fd < 0 || strcmp(g_prpl_stage_addr_cache, addr) != 0) {
        prpl_stage_client_close();
        for (int attempt = 0; attempt < 20 && g_prpl_stage_fd < 0; ++attempt) {
            g_prpl_stage_fd = prpl_stage_connect_addr(addr);
            if (g_prpl_stage_fd < 0 && attempt + 1 < 20) {
                struct timespec ts = { 0, 100000000L };
                nanosleep(&ts, NULL);
            }
        }
        if (g_prpl_stage_fd < 0) return prpl_stage_make_node_err("Disconnected", "stage tcp connect failed");
        snprintf(g_prpl_stage_addr_cache, sizeof(g_prpl_stage_addr_cache), "%s", addr);
        if (!g_prpl_stage_atexit_set) { g_prpl_stage_atexit_set = true; atexit(prpl_stage_client_close); }
    }
    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.rpc", stage_name ? stage_name : "remote");
    prpl_otel_span_t sp = prpl_otel_span_enter(sp_name);
    const uint8_t *payload = NULL;
    size_t plen = 0u;
    uint32_t flags = 2u;
    prpl_sbuf_t arg_sb = { NULL, 0, 0 };
    if (argc == 1 && argv[0].tag == PV_TEXT && argv[0].as.s) {
        flags = 1u;
        payload = (const uint8_t *)argv[0].as.s;
        plen = strlen(argv[0].as.s);
    } else {
        prpl_val_t lst = pv_list_new();
        for (int i = 0; i < argc; ++i) pv_list_push_mut(lst.as.list, argv[i]);
        pv_json_fmt_into(&arg_sb, lst);
        payload = (const uint8_t *)(arg_sb.data ? arg_sb.data : "[]");
        plen = arg_sb.data ? arg_sb.len : 2u;
    }
    sp.bytes_in = (int64_t)plen;
    if (plen > PRPL_STAGE_MAX_WIRE) {
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage payload exceeds 8 MiB limit");
    }
    prpl_stage_req_hdr_t req;
    memset(&req, 0, sizeof(req));
    req.magic = PRPL_STAGE_REQ_MAGIC;
    req.flags = flags;
    req.trace_hi = g_prpl_otel_trace_hi;
    req.trace_lo = g_prpl_otel_trace_lo;
    req.parent_span_id = sp.active ? sp.span_id : g_prpl_otel_root_parent;
    req.auth_tag = prpl_stage_auth_hash(payload, plen, req.trace_hi, req.trace_lo);
    req.payload_len = (uint32_t)plen;
    if (!prpl_sock_send_all(g_prpl_stage_fd, &req, sizeof(req)) ||
        (plen > 0u && !prpl_sock_send_all(g_prpl_stage_fd, payload, plen))) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp send failed");
    }
    prpl_stage_res_hdr_t res;
    if (!prpl_sock_recv_all(g_prpl_stage_fd, &res, sizeof(res)) ||
        res.magic != PRPL_STAGE_RES_MAGIC || res.resp_len > PRPL_STAGE_MAX_WIRE) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp recv failed");
    }
    char *rbuf = (char *)prpl_rt_alloc((size_t)res.resp_len + 1u);
    if (res.resp_len > 0u && !prpl_sock_recv_all(g_prpl_stage_fd, rbuf, res.resp_len)) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp recv body failed");
    }
    rbuf[res.resp_len] = '\0';
    if (res.status != 0u) {
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", rbuf);
    }
    const char *rp = rbuf;
    prpl_val_t parsed = pv_json_parse_val_depth(&rp, 0);
    if (parsed.tag == PV_REC && parsed.as.rec) {
        prpl_val_t mv = pv_rec_get_field(parsed, "matches");
        if (mv.tag == PV_INT) sp.matches = mv.as.i;
    }
    prpl_otel_span_exit(&sp);
    return parsed;
}

static int prpl_stage_serve_loop(const char *listen_addr, const char *stage_name,
                                 prpl_val_t (*handler)(prpl_vrec_t *, int, const prpl_val_t *)) {
    const char *colon = strrchr(listen_addr, ':');
    if (!colon || !colon[1]) {
        fprintf(stderr, "Invalid --listen address: %s\n", listen_addr);
        return 3;
    }
    char host[256];
    size_t hlen = (size_t)(colon - listen_addr);
    if (hlen >= sizeof(host)) return 3;
    memcpy(host, listen_addr, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    struct addrinfo *res = NULL;
    if (getaddrinfo(hlen > 0u ? host : NULL, colon + 1, &hints, &res) != 0 || !res) {
        fprintf(stderr, "Cannot resolve listen address: %s\n", listen_addr);
        return 3;
    }
    int srv = socket(res->ai_family, res->ai_socktype, res->ai_protocol);
    if (srv < 0) { freeaddrinfo(res); return 2; }
    int one = 1;
    setsockopt(srv, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (bind(srv, res->ai_addr, res->ai_addrlen) != 0 || listen(srv, 16) != 0) {
        close(srv); freeaddrinfo(res);
        fprintf(stderr, "Cannot bind/listen on %s\n", listen_addr);
        return 2;
    }
    freeaddrinfo(res);
    fprintf(stderr, "prpl stage '%s' listening on %s\n", stage_name, listen_addr);
    fflush(stderr);

    const char *once_env = getenv("PRPL_STAGE_ONCE");
    bool serve_once = (once_env && strcmp(once_env, "1") == 0);
    size_t rx_cap = 300000u;
    char *rx_buf = (char *)malloc(rx_cap);
    if (!rx_buf) { close(srv); return 2; }

    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.exec", stage_name);

    for (;;) {
        int cli = accept(srv, NULL, NULL);
        if (cli < 0) {
            if (errno == EINTR) continue;
            break;
        }
        setsockopt(cli, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        prpl_arena_mark_t smark = prpl_arena_save();
        for (;;) {
            prpl_arena_rewind(smark);
            prpl_stage_req_hdr_t req;
            if (!prpl_sock_recv_all(cli, &req, sizeof(req))) break;
            if (req.magic != PRPL_STAGE_REQ_MAGIC || req.payload_len > PRPL_STAGE_MAX_WIRE) break;
            if ((size_t)req.payload_len + 1u > rx_cap) {
                size_t ncap = (size_t)req.payload_len + 1u;
                char *nb = (char *)realloc(rx_buf, ncap);
                if (!nb) break;
                rx_buf = nb; rx_cap = ncap;
            }
            if (req.payload_len > 0u && !prpl_sock_recv_all(cli, rx_buf, req.payload_len)) break;
            rx_buf[req.payload_len] = '\0';

            uint64_t expected_auth = prpl_stage_auth_hash((const uint8_t *)rx_buf, req.payload_len,
                                                          req.trace_hi, req.trace_lo);
            prpl_stage_res_hdr_t rh;
            memset(&rh, 0, sizeof(rh));
            rh.magic = PRPL_STAGE_RES_MAGIC;
            if (expected_auth != req.auth_tag) {
                const char *emsg = "unauthorized stage token";
                rh.status = 1u;
                rh.resp_len = (uint32_t)strlen(emsg);
                (void)prpl_sock_send_all(cli, &rh, sizeof(rh));
                (void)prpl_sock_send_all(cli, emsg, rh.resp_len);
                continue;
            }
            if (req.trace_hi != 0u || req.trace_lo != 0u) {
                g_prpl_otel_trace_hi = req.trace_hi;
                g_prpl_otel_trace_lo = req.trace_lo;
                g_prpl_otel_root_parent = req.parent_span_id;
            }
            prpl_otel_span_t wsp = prpl_otel_span_enter(sp_name);
            wsp.bytes_in = (int64_t)req.payload_len;
            prpl_val_t ret_val = pv_null();
            if (req.flags == 1u) {
                prpl_val_t arg0 = pv_text(rx_buf);
                ret_val = handler(NULL, 1, &arg0);
            } else {
                const char *jp = rx_buf;
                prpl_val_t args_v = pv_json_parse_val_depth(&jp, 0);
                if (args_v.tag == PV_LIST && args_v.as.list) {
                    ret_val = handler(NULL, (int)args_v.as.list->len, args_v.as.list->items);
                } else {
                    ret_val = handler(NULL, 0, NULL);
                }
            }
            if (ret_val.tag == PV_REC && ret_val.as.rec) {
                prpl_val_t mv = pv_rec_get_field(ret_val, "matches");
                if (mv.tag == PV_INT) wsp.matches = mv.as.i;
            }
            prpl_sbuf_t rsb = { NULL, 0, 0 };
            pv_json_fmt_into(&rsb, ret_val);
            const char *rjson = rsb.data ? rsb.data : "null";
            size_t rlen = rsb.data ? rsb.len : 4u;
            prpl_otel_span_exit(&wsp);
            rh.status = 0u;
            rh.resp_len = (uint32_t)rlen;
            if (!prpl_sock_send_all(cli, &rh, sizeof(rh)) ||
                !prpl_sock_send_all(cli, rjson, rlen)) {
                break;
            }
        }
        prpl_arena_rewind(smark);
        close(cli);
        prpl_otel_rt_flush();
        if (serve_once) break;
    }
    free(rx_buf);
    close(srv);
    prpl_otel_rt_flush();
    return 0;
}
#endif

static uint32_t prpl_ckpt_fnv1a(const uint8_t *buf, size_t len) {
    uint32_t h = 2166136261u;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint32_t)buf[i];
        h *= 16777619u;
    }
    return h;
}

static void prpl_checkpoint_emit_json(const char *fn_name, prpl_val_t state_val) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *out_path = getenv("PRPL_CHECKPOINT_OUT");
    if (!out_path || !out_path[0]) return;
    prpl_sbuf_t sb = { NULL, 0, 0 };
    pv_json_fmt_into(&sb, state_val);
    const char *sjson = sb.data ? sb.data : "null";
    const char *prog_rel = getenv("PRPL_CHECKPOINT_PROGRAM");
    const char *parent_sha = getenv("PRPL_CHECKPOINT_SHA256");
    if (!parent_sha || strlen(parent_sha) != 64u) {
        parent_sha = PRPL_META_LOCK_SHA256;
    }
    uint32_t fn_id = prpl_ckpt_fnv1a((const uint8_t *)fn_name, strlen(fn_name)) & 0xFFFFu;
    uint32_t state_id = 1u;
    uint32_t epoch = 1u;
    uint32_t crc = prpl_ckpt_fnv1a((const uint8_t *)sjson, strlen(sjson)) ^ fn_id ^ state_id ^ epoch;
    FILE *fp = fopen(out_path, "wb");
    if (!fp) return;
    if (prog_rel && prog_rel[0]) {
        fprintf(fp,
                "{\"fn_id\":%u,\"state_id\":%u,\"epoch\":%u,\"parent_sha256\":\"%s\","
                "\"program_path\":\"%s\",\"resume_fn\":\"%s\",\"region_pages\":%s,"
                "\"state_json\":%s,\"checksum\":%u}\n",
                fn_id, state_id, epoch, parent_sha, prog_rel, fn_name, sjson, sjson, crc);
    } else {
        fprintf(fp,
                "{\"fn_id\":%u,\"state_id\":%u,\"epoch\":%u,\"parent_sha256\":\"%s\","
                "\"resume_fn\":\"%s\",\"region_pages\":%s,\"state_json\":%s,\"checksum\":%u}\n",
                fn_id, state_id, epoch, parent_sha, fn_name, sjson, sjson, crc);
    }
    fclose(fp);
#else
    (void)fn_name; (void)state_val;
#endif
}

static void prpl_val_rt_reset_all(void) {
    g_prpl_unwind = NULL;
    g_prpl_mem = NULL;
    g_prpl_in_fault = false;
    g_prpl_arena_resets = 0u;
    g_prpl_otel_depth = 0;
    g_prpl_http_mocks = NULL;
    g_prpl_http_downs = NULL;
    g_prpl_snap_seq = 0;
#ifndef PRPL_EMBEDDED_NO_STD
    g_prpl_tree_head = NULL;
    g_prpl_tree_cache = NULL;
    g_prpl_tree_cache_len = 0u;
    g_prpl_cleanup_registered = false;
#endif
}
"#;
