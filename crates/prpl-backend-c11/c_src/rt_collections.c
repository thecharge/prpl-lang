typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_sbuf_t;

static void sb_append_n(prpl_sbuf_t *sb, const char *s, size_t n) {
    if (n > SIZE_MAX - sb->len - 1u) {
        prpl_fault("F008", "string buffer overflow", 0);
        return;
    }
    size_t req = sb->len + n + 1u;
    if (req > sb->cap) {
        size_t ncap = sb->cap == 0 ? 64u : sb->cap;
        while (ncap < req) {
            if (ncap > SIZE_MAX / 2u) { ncap = req; break; }
            ncap *= 2u;
        }
        char *nd = (char *)prpl_rt_alloc(ncap);
        if (sb->len > 0) memcpy(nd, sb->data, sb->len);
        sb->data = nd;
        sb->cap = ncap;
    }
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
    sb->data[sb->len] = '\0';
}

static void sb_append(prpl_sbuf_t *sb, const char *s) { sb_append_n(sb, s, strlen(s)); }

static void pv_fmt_float(prpl_sbuf_t *sb, double f) {
    char tmp[64];
    if (isnan(f)) { sb_append(sb, "NaN"); return; }
    if (isinf(f)) { sb_append(sb, f < 0 ? "-inf" : "inf"); return; }
    if (f == 0.0) f = 0.0;
    snprintf(tmp, sizeof(tmp), "%.15g", f);
    if (strtod(tmp, NULL) != f) {
        snprintf(tmp, sizeof(tmp), "%.16g", f);
        if (strtod(tmp, NULL) != f) {
            snprintf(tmp, sizeof(tmp), "%.17g", f);
        }
    }
    if (!strchr(tmp, '.') && !strchr(tmp, 'e') && !strchr(tmp, 'E')) {
        size_t l = strlen(tmp);
        if (l + 2 < sizeof(tmp)) { tmp[l] = '.'; tmp[l + 1] = '0'; tmp[l + 2] = '\0'; }
    }
    sb_append(sb, tmp);
}

static void pv_fmt_into(prpl_sbuf_t *sb, prpl_val_t v, bool quoted) {
    char tmp[64];
    switch (v.tag) {
        case PV_NULL: sb_append(sb, "null"); break;
        case PV_INT: snprintf(tmp, sizeof(tmp), "%" PRId64, v.as.i); sb_append(sb, tmp); break;
        case PV_FLOAT: pv_fmt_float(sb, v.as.f); break;
        case PV_QTY: {
            pv_fmt_float(sb, v.as.qty.val);
            sb_append(sb, " ");
            const char *names[4] = { "m", "s", "kg", "A" };
            int8_t exps[4] = { v.as.qty.m, v.as.qty.s, v.as.qty.kg, v.as.qty.a };
            bool first_p = true;
            for (int k = 0; k < 4; ++k) {
                if (exps[k] > 0) {
                    if (!first_p) sb_append(sb, "*");
                    first_p = false;
                    sb_append(sb, names[k]);
                    if (exps[k] > 1) { snprintf(tmp, sizeof(tmp), "^%d", (int)exps[k]); sb_append(sb, tmp); }
                }
            }
            if (first_p) sb_append(sb, "1");
            for (int k = 0; k < 4; ++k) {
                if (exps[k] < 0) {
                    sb_append(sb, "/");
                    sb_append(sb, names[k]);
                    if (exps[k] < -1) { snprintf(tmp, sizeof(tmp), "^%d", (int)(-exps[k])); sb_append(sb, tmp); }
                }
            }
            break;
        }
        case PV_BOOL: sb_append(sb, v.as.b ? "true" : "false"); break;
        case PV_TEXT:
            if (quoted) { sb_append(sb, "\""); sb_append(sb, v.as.s); sb_append(sb, "\""); }
            else { sb_append(sb, v.as.s); }
            break;
        case PV_LIST:
            sb_append(sb, "[");
            if (v.as.list) {
                for (int64_t i = 0; i < v.as.list->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    pv_fmt_into(sb, v.as.list->items[i], true);
                }
            }
            sb_append(sb, "]");
            break;
        case PV_REC:
            sb_append(sb, "{ ");
            if (v.as.rec) {
                for (int64_t i = 0; i < v.as.rec->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    sb_append(sb, v.as.rec->entries[i].key);
                    sb_append(sb, ": ");
                    pv_fmt_into(sb, v.as.rec->entries[i].val, true);
                }
            }
            sb_append(sb, " }");
            break;
        case PV_ENUM:
            sb_append(sb, v.as.en->enum_name);
            sb_append(sb, ".");
            sb_append(sb, v.as.en->variant);
            if (v.as.en->fields && v.as.en->fields->len > 0) {
                sb_append(sb, "(");
                for (int64_t i = 0; i < v.as.en->fields->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    pv_fmt_into(sb, v.as.en->fields->items[i], true);
                }
                sb_append(sb, ")");
            }
            break;
        case PV_ERR:
            sb_append(sb, v.as.err->msg);
            break;
        case PV_FN:
            sb_append(sb, "<fn>");
            break;
        case PV_STREAM:
            sb_append(sb, "<stream>");
            break;
        case PV_RING:
            sb_append(sb, "<ring>");
            break;
        case PV_BOARD:
            sb_append(sb, "<board>");
            break;
    }
}

static const char *pv_to_str(prpl_val_t v) {
    if (v.tag == PV_TEXT) return v.as.s;
    prpl_sbuf_t sb = { NULL, 0, 0 };
    pv_fmt_into(&sb, v, false);
    return sb.data ? sb.data : "";
}

static prpl_val_t pv_concat_parts(int n, const prpl_val_t *parts) {
    prpl_sbuf_t sb = { NULL, 0, 0 };
    for (int i = 0; i < n; ++i) pv_fmt_into(&sb, parts[i], false);
    return pv_text(sb.data ? sb.data : "");
}

static void pv_print_parts(int n, const prpl_val_t *parts) {
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_in_fault) return;
#endif
    prpl_sbuf_t sb = { NULL, 0, 0 };
    for (int i = 0; i < n; ++i) pv_fmt_into(&sb, parts[i], false);
    printf("%s\n", sb.data ? sb.data : "");
}

static bool pv_eq_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag != b.tag) return false;
    switch (a.tag) {
        case PV_NULL: return true;
        case PV_INT: return a.as.i == b.as.i;
        case PV_FLOAT: return a.as.f == b.as.f;
        case PV_BOOL: return a.as.b == b.as.b;
        case PV_TEXT: return strcmp(a.as.s, b.as.s) == 0;
        case PV_LIST:
            if (!a.as.list || !b.as.list || a.as.list->len != b.as.list->len) return false;
            for (int64_t i = 0; i < a.as.list->len; ++i) {
                if (!pv_eq_raw(a.as.list->items[i], b.as.list->items[i])) return false;
            }
            return true;
        case PV_REC:
            if (!a.as.rec || !b.as.rec || a.as.rec->len != b.as.rec->len) return false;
            for (int64_t i = 0; i < a.as.rec->len; ++i) {
                const char *k = a.as.rec->entries[i].key;
                bool found = false;
                for (int64_t j = 0; j < b.as.rec->len; ++j) {
                    if (strcmp(b.as.rec->entries[j].key, k) == 0) {
                        if (!pv_eq_raw(a.as.rec->entries[i].val, b.as.rec->entries[j].val)) return false;
                        found = true; break;
                    }
                }
                if (!found) return false;
            }
            return true;
        case PV_ENUM:
            if (strcmp(a.as.en->enum_name, b.as.en->enum_name) != 0 ||
                strcmp(a.as.en->variant, b.as.en->variant) != 0) return false;
            if (a.as.en->fields->len != b.as.en->fields->len) return false;
            for (int64_t i = 0; i < a.as.en->fields->len; ++i) {
                if (!pv_eq_raw(a.as.en->fields->items[i], b.as.en->fields->items[i])) return false;
            }
            return true;
        case PV_QTY:
            return a.as.qty.val == b.as.qty.val && a.as.qty.m == b.as.qty.m &&
                   a.as.qty.s == b.as.qty.s && a.as.qty.kg == b.as.qty.kg && a.as.qty.a == b.as.qty.a;
        default: return false;
    }
}

static int pv_cmp_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_INT && b.tag == PV_INT) return (a.as.i > b.as.i) - (a.as.i < b.as.i);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return (a.as.f > b.as.f) - (a.as.f < b.as.f);
    if (a.tag == PV_QTY && b.tag == PV_QTY) return (a.as.qty.val > b.as.qty.val) - (a.as.qty.val < b.as.qty.val);
    if (a.tag == PV_TEXT && b.tag == PV_TEXT) return strcmp(a.as.s, b.as.s);
    if (a.tag == PV_BOOL && b.tag == PV_BOOL) return (int)a.as.b - (int)b.as.b;
    return strcmp(pv_to_str(a), pv_to_str(b));
}

static prpl_val_t pv_neg(prpl_val_t a, int line) {
    if (a.tag == PV_INT) {
        if (a.as.i == INT64_MIN) prpl_fault("F002", "whole-number overflow", line);
        return pv_int(-a.as.i);
    }
    if (a.tag == PV_FLOAT) return pv_float(-a.as.f);
    return a;
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line);

static prpl_val_t pv_add(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_add_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f + b.as.f);
    if (a.tag == PV_QTY && b.tag == PV_QTY) {
        a.as.qty.val += b.as.qty.val;
        return a;
    }
    if (a.tag == PV_TEXT && b.tag == PV_TEXT) {
        prpl_val_t parts[2] = { a, b };
        return pv_concat_parts(2, parts);
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 0, line);
    return pv_int(0);
}

static prpl_val_t pv_sub(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_sub_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f - b.as.f);
    if (a.tag == PV_QTY && b.tag == PV_QTY) {
        a.as.qty.val -= b.as.qty.val;
        return a;
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 1, line);
    return pv_int(0);
}

static prpl_val_t pv_mul(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_mul_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f * b.as.f);
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        double av = a.tag == PV_QTY ? a.as.qty.val : (a.tag == PV_FLOAT ? a.as.f : (double)a.as.i);
        double bv = b.tag == PV_QTY ? b.as.qty.val : (b.tag == PV_FLOAT ? b.as.f : (double)b.as.i);
        int8_t am = a.tag == PV_QTY ? a.as.qty.m : 0, bm = b.tag == PV_QTY ? b.as.qty.m : 0;
        int8_t as = a.tag == PV_QTY ? a.as.qty.s : 0, bs = b.tag == PV_QTY ? b.as.qty.s : 0;
        int8_t ak = a.tag == PV_QTY ? a.as.qty.kg : 0, bk = b.tag == PV_QTY ? b.as.qty.kg : 0;
        int8_t aa = a.tag == PV_QTY ? a.as.qty.a : 0, ba = b.tag == PV_QTY ? b.as.qty.a : 0;
        return pv_qty(av * bv, (int8_t)(am + bm), (int8_t)(as + bs), (int8_t)(ak + bk), (int8_t)(aa + ba));
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 2, line);
    return pv_int(0);
}

static prpl_val_t pv_div(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) {
        if (b.as.f == 0.0) prpl_fault("F004", "division by zero", line);
        return pv_float(a.as.f / b.as.f);
    }
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        double av = a.tag == PV_QTY ? a.as.qty.val : (a.tag == PV_FLOAT ? a.as.f : (double)a.as.i);
        double bv = b.tag == PV_QTY ? b.as.qty.val : (b.tag == PV_FLOAT ? b.as.f : (double)b.as.i);
        if (bv == 0.0) prpl_fault("F004", "division by zero", line);
        int8_t am = a.tag == PV_QTY ? a.as.qty.m : 0, bm = b.tag == PV_QTY ? b.as.qty.m : 0;
        int8_t as = a.tag == PV_QTY ? a.as.qty.s : 0, bs = b.tag == PV_QTY ? b.as.qty.s : 0;
        int8_t ak = a.tag == PV_QTY ? a.as.qty.kg : 0, bk = b.tag == PV_QTY ? b.as.qty.kg : 0;
        int8_t aa = a.tag == PV_QTY ? a.as.qty.a : 0, ba = b.tag == PV_QTY ? b.as.qty.a : 0;
        return pv_qty(av / bv, (int8_t)(am - bm), (int8_t)(as - bs), (int8_t)(ak - bk), (int8_t)(aa - ba));
    }
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_div_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 3, line);
    return pv_float(0.0);
}

static int pv_list_depth(prpl_val_t v) {
    int d = 0;
    while (v.tag == PV_LIST && v.as.list) {
        d++;
        if (v.as.list->len == 0) break;
        v = v.as.list->items[0];
    }
    return d;
}

static prpl_val_t pv_apply_arith(prpl_val_t a, prpl_val_t b, int op, int line) {
    if (op == 0) return pv_add(a, b, line);
    if (op == 1) return pv_sub(a, b, line);
    if (op == 2) return pv_mul(a, b, line);
    return pv_div(a, b, line);
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line) {
    int da = pv_list_depth(a), db = pv_list_depth(b);
    if (da > db && a.tag == PV_LIST && a.as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < a.as.list->len; ++i) {
            pv_list_push_mut(out.as.list, pv_apply_arith(a.as.list->items[i], b, op, line));
        }
        return out;
    }
    if (db > da && b.tag == PV_LIST && b.as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < b.as.list->len; ++i) {
            pv_list_push_mut(out.as.list, pv_apply_arith(a, b.as.list->items[i], op, line));
        }
        return out;
    }
    if (a.tag == PV_LIST && b.tag == PV_LIST && a.as.list && b.as.list) {
        int64_t la = a.as.list->len, lb = b.as.list->len;
        if (la != lb && la != 1 && lb != 1) prpl_fault("F009", "shape mismatch", line);
        int64_t n = la > lb ? la : lb;
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t ia = a.as.list->items[la == 1 ? 0 : (i < la ? i : 0)];
            prpl_val_t ib = b.as.list->items[lb == 1 ? 0 : (i < lb ? i : 0)];
            pv_list_push_mut(out.as.list, pv_apply_arith(ia, ib, op, line));
        }
        return out;
    }
    return pv_int(0);
}

static prpl_val_t pv_rem(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_rem_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(fmod(a.as.f, b.as.f));
    return pv_int(0);
}

static prpl_val_t pv_pow(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_pow_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_QTY) {
        int64_t e = b.tag == PV_INT ? b.as.i : (int64_t)b.as.f;
        return pv_qty(pow(a.as.qty.val, (double)e), (int8_t)(a.as.qty.m * e), (int8_t)(a.as.qty.s * e), (int8_t)(a.as.qty.kg * e), (int8_t)(a.as.qty.a * e));
    }
    double base = a.tag == PV_FLOAT ? a.as.f : (double)a.as.i;
    double exp = b.tag == PV_FLOAT ? b.as.f : (double)b.as.i;
    return pv_float(pow(base, exp));
}

static inline prpl_uvec_i64_t prpl_uvec_i64_from_pv(prpl_val_t v) {
    prpl_uvec_i64_t out = { NULL, 0 };
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        int64_t n = v.as.list->len;
        out.data = (int64_t *)prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            out.data[i] = v.as.list->items[i].tag == PV_INT ? v.as.list->items[i].as.i : 0;
        }
    }
    return out;
}

static inline prpl_uvec_text_t prpl_uvec_text_from_pv(prpl_val_t v) {
    prpl_uvec_text_t out = { NULL, 0 };
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        int64_t n = v.as.list->len;
        out.data = (prpl_utext_t *)prpl_rt_alloc_raw((size_t)n * sizeof(prpl_utext_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            const char *s = (v.as.list->items[i].tag == PV_TEXT && v.as.list->items[i].as.s)
                ? v.as.list->items[i].as.s : "";
            out.data[i].ptr = s;
            out.data[i].len = (int64_t)strlen(s);
        }
    }
    return out;
}
