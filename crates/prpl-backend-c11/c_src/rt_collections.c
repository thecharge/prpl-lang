typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_sbuf_t;

static void sb_append_n(prpl_sbuf_t *sb, const char *s, size_t n) {
    if (n > SIZE_MAX - sb->len - 1u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, 0);
        return;
    }
    size_t req = sb->len + n + 1u;
    if (req > sb->cap) {
        size_t ncap = sb->cap == 0 ? 64u : sb->cap;
        while (ncap < req) {
            if (ncap > SIZE_MAX / 2u) {
                ncap = req;
                break;
            }
            ncap *= 2u;
        }
        char *nd = (char *)prpl_rt_alloc(ncap);
        if (sb->len > 0)
            memcpy(nd, sb->data, sb->len);
        sb->data = nd;
        sb->cap = ncap;
    }
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
    sb->data[sb->len] = '\0';
}

static void sb_append(prpl_sbuf_t *sb, const char *s) { sb_append_n(sb, s, strlen(s)); }

static void pv_float_digits(char *buf, size_t cap, double f) {
    for (int precision = 15; precision <= 17; precision++) {
        snprintf(buf, cap, "%.*g", precision, f);
        if (strtod(buf, NULL) == f)
            break;
    }
}

static void pv_fmt_float(prpl_sbuf_t *sb, double f) {
    char tmp[64];
    if (isnan(f)) {
        sb_append(sb, "NaN");
        return;
    }
    if (isinf(f)) {
        sb_append(sb, f < 0 ? "-inf" : "inf");
        return;
    }
    if (f == 0.0)
        f = 0.0;
    pv_float_digits(tmp, sizeof(tmp), f);
    if (!strchr(tmp, '.') && !strchr(tmp, 'e') && !strchr(tmp, 'E')) {
        size_t l = strlen(tmp);
        if (l + 2 < sizeof(tmp)) {
            tmp[l] = '.';
            tmp[l + 1] = '0';
            tmp[l + 2] = '\0';
        }
    }
    sb_append(sb, tmp);
}

static void pv_fmt_into(prpl_sbuf_t *sb, prpl_val_t v, bool quoted);

static void pv_fmt_unit(prpl_sbuf_t *sb, const char *name, int power) {
    sb_append(sb, name);
    if (power > 1) {
        char exponent[16];
        snprintf(exponent, sizeof(exponent), "^%d", power);
        sb_append(sb, exponent);
    }
}

static void pv_fmt_quantity(prpl_sbuf_t *sb, prpl_qty_t q) {
    const char *names[] = {"m", "s", "kg", "A", "rad"};
    const int powers[] = {q.m, q.s, q.kg, q.a, q.rad};
    bool first = true;
    pv_fmt_float(sb, q.val);
    sb_append(sb, " ");
    for (size_t i = 0; i < sizeof(powers) / sizeof(powers[0]); ++i) {
        if (powers[i] > 0) {
            if (!first)
                sb_append(sb, "*");
            pv_fmt_unit(sb, names[i], powers[i]);
            first = false;
        }
    }
    if (first)
        sb_append(sb, "1");
    for (size_t i = 0; i < sizeof(powers) / sizeof(powers[0]); ++i) {
        if (powers[i] < 0) {
            sb_append(sb, "/");
            pv_fmt_unit(sb, names[i], -powers[i]);
        }
    }
}

static void pv_fmt_items(prpl_sbuf_t *sb, const prpl_vlist_t *list) {
    if (!list)
        return;
    for (int64_t i = 0; i < list->len; ++i) {
        if (i)
            sb_append(sb, ", ");
        pv_fmt_into(sb, pv_at(list, i), true);
    }
}

static void pv_fmt_record(prpl_sbuf_t *sb, const prpl_vrec_t *record) {
    sb_append(sb, "{ ");
    if (record) {
        for (int64_t i = 0; i < record->len; ++i) {
            if (i)
                sb_append(sb, ", ");
            sb_append(sb, record->entries[i].key);
            sb_append(sb, ": ");
            pv_fmt_into(sb, record->entries[i].val, true);
        }
    }
    sb_append(sb, " }");
}

static void pv_fmt_enum(prpl_sbuf_t *sb, const prpl_venum_t *variant) {
    sb_append(sb, variant->enum_name);
    sb_append(sb, ".");
    sb_append(sb, variant->variant);
    if (variant->fields && variant->fields->len) {
        sb_append(sb, "(");
        pv_fmt_items(sb, variant->fields);
        sb_append(sb, ")");
    }
}

static void pv_fmt_text(prpl_sbuf_t *sb, const char *value, bool quoted) {
    if (quoted)
        sb_append(sb, "\"");
    sb_append(sb, value);
    if (quoted)
        sb_append(sb, "\"");
}

static const char *pv_bool_text(bool value) { return value ? "true" : "false"; }

static const char *pv_resource_name(prpl_tag_t tag) {
    switch (tag) {
    case PV_FN:
        return "<fn>";
    case PV_STREAM:
        return "<stream>";
    case PV_RING:
        return "<ring>";
    case PV_FILE:
        return "<file>";
    case PV_BOARD:
        return "<board>";
    default:
        return "";
    }
}

// Include the sign and terminator. Unsigned subtraction also handles INT64_MIN.
static char *pv_unsigned_decimal(char *end, uint64_t magnitude) {
    *--end = 0;
    do {
        *--end = (char)('0' + magnitude % 10);
        magnitude /= 10;
    } while (magnitude);
    return end;
}

static const char *pv_decimal(char *end, int64_t value) {
    uint64_t magnitude = value < 0 ? 0u - (uint64_t)value : (uint64_t)value;
    end = pv_unsigned_decimal(end, magnitude);
    if (value < 0)
        *--end = '-';
    return end;
}

static prpl_val_t pv_dec(const char *s) {
    prpl_val_t v = {.tag = PV_DECIMAL};
    v.as.s = prpl_rt_strdup(s ? s : "0");
    return v;
}

static prpl_val_t pv_dec_val_op(const char *op, prpl_val_t a, prpl_val_t b, int line);
static int pv_dec_val_cmp(prpl_val_t a, prpl_val_t b);
static prpl_val_t pv_dec_val_neg(prpl_val_t a, int line);
static prpl_val_t pv_dec_val_cast(prpl_val_t v, int line, bool fault_on_err);

static void pv_fmt_into(prpl_sbuf_t *sb, prpl_val_t v, bool quoted) {
    char tmp[21];
    switch (v.tag) {
    case PV_NULL:
        sb_append(sb, "null");
        break;
    case PV_UINT:
        sb_append(sb, pv_unsigned_decimal(tmp + sizeof(tmp), v.as.u));
        break;
    case PV_INT:
        sb_append(sb, pv_decimal(tmp + sizeof(tmp), v.as.i));
        break;
    case PV_FLOAT:
        pv_fmt_float(sb, v.as.f);
        break;
    case PV_DECIMAL:
        sb_append(sb, v.as.s);
        break;
    case PV_QTY:
        pv_fmt_quantity(sb, v.as.qty);
        break;
    case PV_BOOL:
        sb_append(sb, pv_bool_text(v.as.b));
        break;
    case PV_CSV:
    case PV_TEXT:
        pv_fmt_text(sb, v.as.s, quoted);
        break;
    case PV_LIST:
        sb_append(sb, "[");
        pv_fmt_items(sb, v.as.list);
        sb_append(sb, "]");
        break;
    case PV_REC:
        pv_fmt_record(sb, v.as.rec);
        break;
    case PV_ENUM:
        pv_fmt_enum(sb, v.as.en);
        break;
    case PV_ERR:
        sb_append(sb, v.as.err->msg);
        break;
    default:
        sb_append(sb, pv_resource_name(v.tag));
        break;
    }
}

static const char *pv_to_str(prpl_val_t v) {
    if (v.tag == PV_TEXT || v.tag == PV_DECIMAL)
        return v.as.s;
    if (v.tag == PV_INT) {
        char tmp[21];
        return prpl_rt_strdup(pv_decimal(tmp + sizeof(tmp), v.as.i));
    }
    prpl_sbuf_t sb = {NULL, 0, 0};
    pv_fmt_into(&sb, v, false);
    return sb.data ? sb.data : "";
}

static prpl_val_t pv_concat_parts(int n, const prpl_val_t *parts) {
    prpl_sbuf_t sb = {NULL, 0, 0};
    for (int i = 0; i < n; ++i)
        pv_fmt_into(&sb, parts[i], false);
    return pv_text(sb.data ? sb.data : "");
}

static void pv_print_parts(int n, const prpl_val_t *parts) {
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_in_fault)
        return;
#endif
    prpl_sbuf_t sb = {NULL, 0, 0};
    for (int i = 0; i < n; ++i)
        pv_fmt_into(&sb, parts[i], false);
    printf("%s\n", sb.data ? sb.data : "");
}

#ifdef PRPL_NATIVE_ROOT
void prpl_print_i64(int64_t value) {
#else
static void prpl_print_i64(int64_t value) {
#endif
    prpl_val_t item = pv_int(value);
    pv_print_parts(1, &item);
}

static inline const prpl_val_t *pv_record_lookup(const prpl_vrec_t *record, const char *key) {
    if (!record)
        return NULL;
    for (int64_t i = 0; i < record->len; ++i)
        if (record->entries[i].key == key ||
            (*record->entries[i].key == *key && !strcmp(record->entries[i].key, key)))
            return &record->entries[i].val;
    return NULL;
}

static bool pv_eq_raw(prpl_val_t a, prpl_val_t b);

static bool pv_lists_equal(const prpl_vlist_t *a, const prpl_vlist_t *b) {
    if (!a || !b || a->len != b->len)
        return false;
    for (int64_t i = 0; i < a->len; ++i)
        if (!pv_eq_raw(pv_at(a, i), pv_at(b, i)))
            return false;
    return true;
}

static bool pv_records_equal(const prpl_vrec_t *a, const prpl_vrec_t *b) {
    if (!a || !b || a->len != b->len)
        return false;
    for (int64_t i = 0; i < a->len; ++i) {
        const prpl_val_t *field = pv_record_lookup(b, a->entries[i].key);
        if (!field || !pv_eq_raw(a->entries[i].val, *field))
            return false;
    }
    return true;
}

static bool pv_variants_equal(const prpl_venum_t *a, const prpl_venum_t *b) {
    return !strcmp(a->enum_name, b->enum_name) && !strcmp(a->variant, b->variant) &&
           pv_lists_equal(a->fields, b->fields);
}

static bool pv_quantities_equal(prpl_qty_t a, prpl_qty_t b) {
    return a.val == b.val && a.m == b.m && a.s == b.s && a.kg == b.kg && a.a == b.a &&
           a.rad == b.rad;
}

static bool pv_eq_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL) {
        if ((a.tag == PV_DECIMAL || a.tag == PV_INT || a.tag == PV_FLOAT) &&
            (b.tag == PV_DECIMAL || b.tag == PV_INT || b.tag == PV_FLOAT))
            return pv_dec_val_cmp(a, b) == 0;
        return false;
    }
    if (a.tag != b.tag)
        return false;
    switch (a.tag) {
    case PV_NULL:
        return true;
    case PV_UINT:
        return a.as.u == b.as.u;
    case PV_INT:
        return a.as.i == b.as.i;
    case PV_FLOAT:
        return a.as.f == b.as.f;
    case PV_BOOL:
        return a.as.b == b.as.b;
    case PV_CSV:
    case PV_TEXT:
        return strcmp(a.as.s, b.as.s) == 0;
    case PV_LIST:
        return pv_lists_equal(a.as.list, b.as.list);
    case PV_REC:
        return pv_records_equal(a.as.rec, b.as.rec);
    case PV_ENUM:
        return pv_variants_equal(a.as.en, b.as.en);
    case PV_QTY:
        return pv_quantities_equal(a.as.qty, b.as.qty);
    default:
        return false;
    }
}

static int pv_cmp_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_cmp(a, b);
    if (a.tag == PV_INT && b.tag == PV_INT)
        return (a.as.i > b.as.i) - (a.as.i < b.as.i);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return (a.as.f > b.as.f) - (a.as.f < b.as.f);
    if (a.tag == PV_QTY && b.tag == PV_QTY)
        return (a.as.qty.val > b.as.qty.val) - (a.as.qty.val < b.as.qty.val);
    if (a.tag == PV_TEXT && b.tag == PV_TEXT)
        return strcmp(a.as.s, b.as.s);
    if (a.tag == PV_BOOL && b.tag == PV_BOOL)
        return (int)a.as.b - (int)b.as.b;
    return strcmp(pv_to_str(a), pv_to_str(b));
}

static prpl_val_t pv_neg(prpl_val_t a, int line) {
    if (a.tag == PV_INT) {
        if (a.as.i == INT64_MIN)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return pv_int(-a.as.i);
    }
    if (a.tag == PV_FLOAT)
        return pv_float(-a.as.f);
    if (a.tag == PV_DECIMAL)
        return pv_dec_val_neg(a, line);
    return a;
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line);

static prpl_val_t pv_add_other(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("add", a, b, line);
    if (a.tag == PV_QTY && b.tag == PV_QTY) {
        a.as.qty.val += b.as.qty.val;
        return a;
    }
    if (a.tag == PV_TEXT && b.tag == PV_TEXT) {
        prpl_val_t parts[2] = {a, b};
        return pv_concat_parts(2, parts);
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, 0, line);
    return pv_int(0);
}

PRPL_INLINE prpl_val_t pv_add(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_add_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(a.as.f + b.as.f);
    return pv_add_other(a, b, line);
}

static prpl_val_t pv_sub_other(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("sub", a, b, line);
    if (a.tag == PV_QTY && b.tag == PV_QTY) {
        a.as.qty.val -= b.as.qty.val;
        return a;
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, 1, line);
    return pv_int(0);
}

PRPL_INLINE prpl_val_t pv_sub(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_sub_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(a.as.f - b.as.f);
    return pv_sub_other(a, b, line);
}

static double pv_numeric_value(prpl_val_t value) {
    return value.tag == PV_FLOAT ? value.as.f : (double)value.as.i;
}

static prpl_qty_t pv_as_quantity(prpl_val_t value) {
    if (value.tag == PV_QTY)
        return value.as.qty;
    return (prpl_qty_t){.val = pv_numeric_value(value)};
}

static prpl_val_t pv_mul_other(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("mul", a, b, line);
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        prpl_qty_t left = pv_as_quantity(a), right = pv_as_quantity(b);
        return pv_qty(left.val * right.val, (int8_t)(left.m + right.m), (int8_t)(left.s + right.s),
                      (int8_t)(left.kg + right.kg), (int8_t)(left.a + right.a),
                      (int8_t)(left.rad + right.rad));
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, 2, line);
    return pv_int(0);
}

PRPL_INLINE prpl_val_t pv_mul(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_mul_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(a.as.f * b.as.f);
    return pv_mul_other(a, b, line);
}

static prpl_val_t pv_div(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("div", a, b, line);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) {
        if (b.as.f == 0.0)
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return pv_float(a.as.f / b.as.f);
    }
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        prpl_qty_t left = pv_as_quantity(a), right = pv_as_quantity(b);
        if (right.val == 0.0)
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return pv_qty(left.val / right.val, (int8_t)(left.m - right.m), (int8_t)(left.s - right.s),
                      (int8_t)(left.kg - right.kg), (int8_t)(left.a - right.a),
                      (int8_t)(left.rad - right.rad));
    }
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_div_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, 3, line);
    return pv_float(0.0);
}

static int pv_list_depth(prpl_val_t v) {
    int d = 0;
    while (v.tag == PV_LIST && v.as.list) {
        d++;
        if (v.as.list->len == 0)
            break;
        v = pv_at(v.as.list, 0);
    }
    return d;
}

static prpl_val_t pv_apply_arith(prpl_val_t a, prpl_val_t b, int op, int line) {
    if (op == 0)
        return pv_add(a, b, line);
    if (op == 1)
        return pv_sub(a, b, line);
    if (op == 2)
        return pv_mul(a, b, line);
    return pv_div(a, b, line);
}

static prpl_val_t pv_broadcast_peers(prpl_vlist_t *a, prpl_vlist_t *b, int op, int line) {
    if (a->len != b->len && a->len != 1 && b->len != 1) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_SHAPE_MISMATCH, line);
        return pv_null();
    }
    int64_t length = a->len == 1 ? b->len : a->len;
    prpl_val_t result = pv_list_new();
    for (int64_t i = 0; i < length; ++i) {
        prpl_val_t left = pv_at(a, a->len == 1 ? 0 : i);
        prpl_val_t right = pv_at(b, b->len == 1 ? 0 : i);
        pv_list_push_mut(result.as.list, pv_apply_arith(left, right, op, line));
    }
    return result;
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line) {
    int da = pv_list_depth(a), db = pv_list_depth(b);
    if (da == db) {
        if (da == 0)
            return pv_int(0);
        return pv_broadcast_peers(a.as.list, b.as.list, op, line);
    }
    bool left_deeper = da > db;
    prpl_vlist_t *longer = left_deeper ? a.as.list : b.as.list;
    prpl_val_t result = pv_list_new();
    for (int64_t i = 0; i < longer->len; ++i) {
        prpl_val_t item = pv_at(longer, i);
        pv_list_push_mut(result.as.list,
                         pv_apply_arith(left_deeper ? item : a, left_deeper ? b : item, op, line));
    }
    return result;
}

static prpl_val_t pv_rem(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_rem_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(fmod(a.as.f, b.as.f));
    return pv_int(0);
}

static prpl_val_t pv_pow(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("pow", a, b, line);
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_pow_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_QTY) {
        int64_t e = b.tag == PV_INT ? b.as.i : (int64_t)b.as.f;
        return pv_qty(pow(a.as.qty.val, (double)e), (int8_t)(a.as.qty.m * e),
                      (int8_t)(a.as.qty.s * e), (int8_t)(a.as.qty.kg * e), (int8_t)(a.as.qty.a * e),
                      (int8_t)(a.as.qty.rad * e));
    }
    double base = a.tag == PV_FLOAT ? a.as.f : (double)a.as.i;
    double exp = b.tag == PV_FLOAT ? b.as.f : (double)b.as.i;
    return pv_float(pow(base, exp));
}

static inline prpl_uvec_i64_t prpl_uvec_i64_from_pv(prpl_val_t v) {
    prpl_uvec_i64_t out = {NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        if (v.as.list->integers)
            return (prpl_uvec_i64_t){v.as.list->integers->values, v.as.list->len};
        int64_t n = v.as.list->len;
        out.data = (int64_t *)prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            out.data[i] = pv_at(v.as.list, i).tag == PV_INT ? pv_at(v.as.list, i).as.i : 0;
        }
    }
    return out;
}

static inline prpl_uvec_f64_t prpl_uvec_f64_from_pv(prpl_val_t v) {
    prpl_uvec_f64_t out = {NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        if (v.as.list->numbers)
            return (prpl_uvec_f64_t){v.as.list->numbers, v.as.list->len};
        int64_t n = v.as.list->len;
        out.data = (double *)prpl_rt_alloc_raw((size_t)n * sizeof(double));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t elem = pv_at(v.as.list, i);
            out.data[i] = elem.tag == PV_FLOAT ? elem.as.f : (double)elem.as.i;
        }
    }
    return out;
}

static inline prpl_uvec_text_t prpl_uvec_text_from_pv(prpl_val_t v) {
    prpl_uvec_text_t out = {NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        int64_t n = v.as.list->len;
        out.data = (prpl_utext_t *)prpl_rt_alloc_raw((size_t)n * sizeof(prpl_utext_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            const char *s = (pv_at(v.as.list, i).tag == PV_TEXT && pv_at(v.as.list, i).as.s)
                                ? pv_at(v.as.list, i).as.s
                                : "";
            out.data[i].ptr = s;
            out.data[i].len = (int64_t)strlen(s);
        }
    }
    return out;
}

// A mutable numeric view owns its storage. Detach aliases once, before the first write.
static prpl_uvec_i64_t prpl_mut_i64(prpl_val_t *v) {
    prpl_vlist_t *src = v->as.list;
    if (!src->shared && src->integers)
        return (prpl_uvec_i64_t){src->integers->values, src->len};
    prpl_val_t dst = pv_int_range(0, src->len);
    if (!src->len)
        return (prpl_uvec_i64_t){NULL, 0};
    dst.as.list->shared = false;
    int64_t *data = dst.as.list->integers->values;
    for (int64_t i = 0; i < src->len; ++i)
        data[i] = pv_at(src, i).as.i;
    *v = dst;
    return (prpl_uvec_i64_t){data, src->len};
}

static prpl_uvec_f64_t prpl_mut_f64(prpl_val_t *v) {
    prpl_vlist_t *src = v->as.list;
    if (!src->shared && src->numbers)
        return (prpl_uvec_f64_t){src->numbers, src->len};
    if (!pv_charge_list_allocation(src->len, sizeof(double)))
        return (prpl_uvec_f64_t){NULL, 0};
    prpl_vlist_t *dst = pv_list_alloc(0);
    dst->len = src->len;
    dst->numbers = prpl_rt_alloc_raw((size_t)src->len * sizeof(double));
    for (int64_t i = 0; i < src->len; ++i) {
        prpl_val_t value = pv_at(src, i);
        dst->numbers[i] = value.tag == PV_INT ? (double)value.as.i : value.as.f;
    }
    v->as.list = dst;
    return (prpl_uvec_f64_t){dst->numbers, dst->len};
}
