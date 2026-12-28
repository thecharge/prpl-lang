typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_sbuf_t;

static void sb_append_n(prpl_sbuf_t *sb, const char *s, size_t n) {
    if (n > SIZE_MAX - sb->len - 1u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, g_prpl_allocation_line);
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

static const char *pv_plain_digits(double value, char *buf, size_t cap) {
    char tmp[330];
    pv_render_digits(value, false, tmp);
    size_t size = strlen(tmp) + 1;
    if (size > cap)
        return prpl_rt_strdup(tmp);
    memcpy(buf, tmp, size);
    return buf;
}

static void pv_fmt_float(prpl_sbuf_t *sb, double f) {
    if (isnan(f)) {
        sb_append(sb, "NaN");
        return;
    }
    if (isinf(f)) {
        sb_append(sb, f < 0 ? "-inf" : "inf");
        return;
    }
    char digits[330];
    pv_render_digits(f, false, digits);
    sb_append(sb, digits);
    if (!strchr(digits, '.') && !strchr(digits, 'e') && !strchr(digits, 'E'))
        sb_append(sb, ".0");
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
            sb_append_n(sb, record->entries[i].key, pv_map_key_size(record, (size_t)i));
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

static void pv_fmt_text(prpl_sbuf_t *sb, prpl_val_t value, bool quoted) {
    if (quoted)
        sb_append(sb, "\"");
    sb_append_n(sb, value.as.s, pv_text_bytes(value));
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

/* Preserve only formatted arithmetic results. An unchanged initializer can
 * be arbitrarily long and still belongs to the region before the mark. */
typedef struct {
    const char *initial;
    char text[96];
} prpl_decimal_carry;

static void pv_keep_decimal(prpl_decimal_carry *slot, prpl_val_t value, int line) {
    slot->text[0] = 0;
    if (value.tag != PV_DECIMAL || value.as.s == slot->initial)
        return;
    size_t n = strlen(value.as.s);
    if (n >= sizeof(slot->text)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, line);
        return;
    }
    memcpy(slot->text, value.as.s, n + 1);
}

typedef struct {
    const char *initial;
    char *buf;
    size_t cap;
    size_t len;
    bool active;
} prpl_text_carry;

static void pv_keep_text(prpl_text_carry *slot, prpl_val_t value, int line) {
    slot->active = false;
    if (value.tag != PV_TEXT || !value.as.s || value.as.s == slot->initial)
        return;
    size_t n = pv_text_bytes(value);
    if (n + 1u > slot->cap) {
        char *nb = (char *)realloc(slot->buf, n + 1u);
        if (!nb) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
            return;
        }
        slot->buf = nb;
        slot->cap = n + 1u;
    }
    memcpy(slot->buf, value.as.s, n);
    slot->buf[n] = '\0';
    slot->len = n;
    slot->active = true;
}

static prpl_val_t pv_restore_text(const prpl_text_carry *slot) {
    char *copy = (char *)prpl_rt_alloc(slot->len + 1u);
    if (!copy)
        return pv_text("");
    if (slot->len > 0)
        memcpy(copy, slot->buf, slot->len);
    copy[slot->len] = '\0';
    return pv_text_n(copy, slot->len);
}

static void pv_free_text_carry(prpl_text_carry *slot) {
    free(slot->buf);
    slot->buf = NULL;
    slot->cap = 0;
    slot->len = 0;
    slot->active = false;
}

static prpl_val_t pv_dec_val_op(const char *op, prpl_val_t a, prpl_val_t b, int line);
static int pv_dec_val_cmp(prpl_val_t a, prpl_val_t b);
static prpl_val_t pv_dec_val_neg(prpl_val_t a, int line);
static prpl_val_t pv_dec_val_cast(prpl_val_t v, int line, bool fault_on_err);

#if defined(__GNUC__) || defined(__clang__)
__attribute__((noinline))
#endif
static void
pv_fmt_word(prpl_sbuf_t *sb, prpl_val_t v) {
    char digits[160];
    word_decimal(*v.as.word, digits);
    sb_append(sb, digits);
}

static void pv_fmt_into(prpl_sbuf_t *sb, prpl_val_t v, bool quoted) {
    char tmp[21];
    switch (v.tag) {
    case PV_NULL:
        sb_append(sb, "null");
        break;
    case PV_UINT:
        sb_append(sb, pv_unsigned_decimal(tmp + sizeof(tmp), v.as.u));
        break;
    case PV_WORD:
        pv_fmt_word(sb, v);
        break;
    case PV_INT:
        sb_append(sb, pv_decimal(tmp + sizeof(tmp), v.as.i));
        break;
    case PV_FLOAT:
#ifndef PRPL_EMBEDDED_NO_FLOAT
        pv_fmt_float(sb, v.as.f);
#endif
        break;
    case PV_DECIMAL:
        sb_append(sb, v.as.s);
        break;
    case PV_QTY:
#ifndef PRPL_EMBEDDED_NO_FLOAT
        pv_fmt_quantity(sb, v.as.qty);
#endif
        break;
    case PV_BOOL:
        sb_append(sb, pv_bool_text(v.as.b));
        break;
    case PV_CSV:
    case PV_TEXT:
        pv_fmt_text(sb, v, quoted);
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
        sb_append(sb, v.as.err->kind);
        sb_append(sb, "(");
        sb_append(sb, v.as.err->msg);
        sb_append(sb, ")");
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

static prpl_val_t pv_as_text_value(prpl_val_t value) {
    return value.tag == PV_TEXT ? value : pv_text(pv_to_str(value));
}

static prpl_val_t pv_concat_parts(int n, const prpl_val_t *parts) {
    prpl_sbuf_t sb = {NULL, 0, 0};
    for (int i = 0; i < n; ++i)
        pv_fmt_into(&sb, parts[i], false);
    return pv_text_n(sb.data, sb.len);
}

static void pv_write_values(int n, const prpl_val_t *parts, bool spaces) {
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_in_fault)
        return;
#endif
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_sbuf_t sb = {NULL, 0, 0};
    for (int i = 0; i < n; ++i) {
        if (spaces && i > 0)
            sb_append_n(&sb, " ", 1);
        pv_fmt_into(&sb, parts[i], false);
    }
    sb_append_n(&sb, "\n", 1);
#if defined(PRPL_EMBEDDED_NO_STD)
    prpl_emb_write(stdout, sb.data, sb.len);
#elif defined(PRPL_WASM_FREESTANDING)
    prpl_write_stream(stdout, sb.data, sb.len);
#else
    fwrite(sb.data, 1, sb.len, stdout);
#endif
    prpl_arena_rewind(mark);
}

static void pv_print_parts(int n, const prpl_val_t *parts) { pv_write_values(n, parts, false); }

static void pv_print_args(int n, const prpl_val_t *parts) { pv_write_values(n, parts, true); }

#ifdef PRPL_NATIVE_ROOT
void prpl_print_i64(int64_t value) {
#else
static void prpl_print_i64(int64_t value) {
#endif
    prpl_val_t item = pv_int(value);
    pv_print_parts(1, &item);
}

static inline const prpl_val_t *pv_record_lookup(const prpl_vrec_t *record, const char *key) {
    int64_t i = pv_rec_position(record, key);
    return i < 0 ? NULL : &record->entries[i].val;
}

static const prpl_val_t *pv_record_lookup_n(const prpl_vrec_t *r, const char *key, size_t n) {
    if (r && r->map) {
        int64_t i = pv_map_position(r, key, n);
        return i < 0 ? NULL : &r->entries[i].val;
    }
    if (prpl_memchr_simd((const uint8_t *)key, n, 0))
        return NULL;
    return pv_record_lookup(r, key);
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
        const prpl_val_t *field =
            pv_record_lookup_n(b, a->entries[i].key, pv_map_key_size(a, (size_t)i));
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
    case PV_WORD:
        return word_compare(*a.as.word, *b.as.word) == 0;
    case PV_INT:
        return a.as.i == b.as.i;
    case PV_FLOAT:
        return a.as.f == b.as.f;
    case PV_BOOL:
        return a.as.b == b.as.b;
    case PV_CSV:
    case PV_TEXT:
        return pv_text_compare(a, b) == 0;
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
    if (pv_integer_pair(a, b))
        return word_compare(pv_word_read(a), pv_word_read(b));
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_cmp(a, b);
    if (a.tag == PV_INT && b.tag == PV_INT)
        return (a.as.i > b.as.i) - (a.as.i < b.as.i);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return (a.as.f > b.as.f) - (a.as.f < b.as.f);
    if (a.tag == PV_QTY && b.tag == PV_QTY)
        return (a.as.qty.val > b.as.qty.val) - (a.as.qty.val < b.as.qty.val);
    if (a.tag == PV_TEXT && b.tag == PV_TEXT)
        return pv_text_compare(a, b);
    if (a.tag == PV_BOOL && b.tag == PV_BOOL)
        return (int)a.as.b - (int)b.as.b;
    return strcmp(pv_to_str(a), pv_to_str(b));
}

static prpl_val_t pv_neg(prpl_val_t a, int line) {
    if (a.tag == PV_INT) {
        if (a.as.i == INT64_MIN)
            return pv_word_failure(PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return pv_int(-a.as.i);
    }
    if (pv_integer_tag(a.tag)) {
        prpl_word x = pv_word_read(a);
        return pv_word_unary(a, x.count * 32u, x.sign, false, line);
    }
    if (a.tag == PV_FLOAT)
        return pv_float(-a.as.f);
    if (a.tag == PV_DECIMAL)
        return pv_dec_val_neg(a, line);
    return a;
}

enum prpl_math_op { PV_ADD, PV_SUB, PV_MUL, PV_DIV, PV_REM, PV_POW };

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, enum prpl_math_op op, int line);

static prpl_val_t pv_invalid_operands(int line) {
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_UNSUPPORTED_OPERANDS, line);
    return pv_null();
}

static prpl_val_t pv_add_other(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_ADD, line);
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
    return pv_invalid_operands(line);
}

PRPL_INLINE prpl_val_t pv_add(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_add_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_ADD, line);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(a.as.f + b.as.f);
    return pv_add_other(a, b, line);
}

static prpl_val_t pv_sub_other(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_SUB, line);
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("sub", a, b, line);
    if (a.tag == PV_QTY && b.tag == PV_QTY) {
        a.as.qty.val -= b.as.qty.val;
        return a;
    }
    return pv_invalid_operands(line);
}

PRPL_INLINE prpl_val_t pv_sub(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_sub_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_SUB, line);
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
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_MUL, line);
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("mul", a, b, line);
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        if ((a.tag != PV_QTY && a.tag != PV_FLOAT) || (b.tag != PV_QTY && b.tag != PV_FLOAT))
            return pv_invalid_operands(line);
        prpl_qty_t left = pv_as_quantity(a), right = pv_as_quantity(b);
        return pv_qty(left.val * right.val, (int8_t)(left.m + right.m), (int8_t)(left.s + right.s),
                      (int8_t)(left.kg + right.kg), (int8_t)(left.a + right.a),
                      (int8_t)(left.rad + right.rad));
    }
    return pv_invalid_operands(line);
}

PRPL_INLINE prpl_val_t pv_mul(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_mul_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_MUL, line);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT)
        return pv_float(a.as.f * b.as.f);
    return pv_mul_other(a, b, line);
}

static prpl_val_t pv_div(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_DIV, line);
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("div", a, b, line);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) {
        if (b.as.f == 0.0) {
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
            return pv_null();
        }
        return pv_float(a.as.f / b.as.f);
    }
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        if ((a.tag != PV_QTY && a.tag != PV_FLOAT) || (b.tag != PV_QTY && b.tag != PV_FLOAT))
            return pv_invalid_operands(line);
        prpl_qty_t left = pv_as_quantity(a), right = pv_as_quantity(b);
        if (right.val == 0.0) {
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
            return pv_null();
        }
        return pv_qty(left.val / right.val, (int8_t)(left.m - right.m), (int8_t)(left.s - right.s),
                      (int8_t)(left.kg - right.kg), (int8_t)(left.a - right.a),
                      (int8_t)(left.rad - right.rad));
    }
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_div_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_DIV, line);
    return pv_invalid_operands(line);
}

static bool pv_match_axes(prpl_val_t value, int64_t *sizes, const int *slots, int axis, int rank) {
    if (axis == rank)
        return value.tag != PV_LIST;
    if (value.tag != PV_LIST || !value.as.list)
        return false;
    const prpl_vlist_t *list = value.as.list;
    int64_t *extent = &sizes[slots[axis]];
    if (*extent == -1)
        *extent = list->len;
    if (*extent != list->len)
        return false;
    for (int64_t i = 0; i < list->len; ++i) {
        if (!pv_match_axes(pv_at(list, i), sizes, slots, axis + 1, rank))
            return false;
    }
    return true;
}

static prpl_val_t pv_checked_array(prpl_val_t value, int64_t *sizes, const int *slots, int rank,
                                   int line) {
    if (!pv_match_axes(value, sizes, slots, 0, rank))
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_SHAPE_MISMATCH, line);
    value.array_rank = (uint32_t)rank;
    return value;
}

static int pv_list_depth(prpl_val_t v) {
    if (v.tag == PV_LIST && v.array_rank)
        return (int)v.array_rank;
    int d = 0;
    while (v.tag == PV_LIST && v.as.list) {
        d++;
        if (v.as.list->len == 0)
            break;
        v = pv_at(v.as.list, 0);
    }
    return d;
}

static prpl_val_t pv_bit(prpl_val_t a, prpl_val_t b, enum prpl_bit_op op, int limit, int line) {
    if (pv_integer_pair(a, b)) {
        if (a.tag == PV_INT && op != PRPL_AND && op != PRPL_OR && op != PRPL_XOR)
            return pv_word_failure(prpl_shift_message(limit), line);
        prpl_word x = pv_word_read(a);
        return pv_word_bits(a, b, x.count * 32u, x.sign, op, line);
    }
    if (a.tag != PV_INT || b.tag != PV_INT) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_EXPECTED_INT, line);
        return pv_int(0);
    }
    return pv_int(prpl_bit_i64(a.as.i, b.as.i, op, limit, line));
}

static prpl_val_t pv_rem(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_REM, line);
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_rem_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_REM, line);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) {
        if (b.as.f == 0.0) {
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
            return pv_null();
        }
        return pv_float(fmod(a.as.f, b.as.f));
    }
    return pv_invalid_operands(line);
}

static prpl_val_t pv_pow(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_LIST || b.tag == PV_LIST)
        return pv_broadcast_op(a, b, PV_POW, line);
    if (a.tag == PV_DECIMAL || b.tag == PV_DECIMAL)
        return pv_dec_val_op("pow", a, b, line);
    if (a.tag == PV_INT && b.tag == PV_INT)
        return pv_int(prpl_pow_i64(a.as.i, b.as.i, line));
    if (pv_integer_pair(a, b))
        return pv_word_dynamic(a, b, PRPL_WORD_POW, line);
    if (a.tag == PV_QTY && b.tag == PV_INT) {
        int64_t e = b.as.i;
        return pv_qty(pow(a.as.qty.val, (double)e), (int8_t)(a.as.qty.m * e),
                      (int8_t)(a.as.qty.s * e), (int8_t)(a.as.qty.kg * e), (int8_t)(a.as.qty.a * e),
                      (int8_t)(a.as.qty.rad * e));
    }
    if (a.tag != PV_FLOAT || (b.tag != PV_FLOAT && b.tag != PV_INT))
        return pv_invalid_operands(line);
    double base = a.as.f;
    double exp = b.tag == PV_FLOAT ? b.as.f : (double)b.as.i;
    return pv_float(pow(base, exp));
}

static prpl_val_t pv_apply_arith(prpl_val_t a, prpl_val_t b, enum prpl_math_op op, int line) {
    switch (op) {
    case PV_ADD:
        return pv_add(a, b, line);
    case PV_SUB:
        return pv_sub(a, b, line);
    case PV_MUL:
        return pv_mul(a, b, line);
    case PV_DIV:
        return pv_div(a, b, line);
    case PV_REM:
        return pv_rem(a, b, line);
    case PV_POW:
        return pv_pow(a, b, line);
    }
    return pv_invalid_operands(line);
}

// Align trailing axes. A missing outer axis repeats the entire smaller operand.
static prpl_val_t pv_expand_axes(prpl_val_t a, prpl_val_t b, int da, int db, enum prpl_math_op op,
                                 int line) {
    if ((da > 0) != (a.tag == PV_LIST) || (db > 0) != (b.tag == PV_LIST)) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_SHAPE_MISMATCH, line);
        return pv_null();
    }
    if (da == 0 && db == 0)
        return pv_apply_arith(a, b, op, line);
    int64_t nx = da >= db ? a.as.list->len : 1;
    int64_t ny = db >= da ? b.as.list->len : 1;
    if (nx != ny && nx != 1 && ny != 1) {
        char message[96];
        snprintf(message, sizeof(message), PRPL_MSG_ARRAY_LENGTH_MISMATCH, (long long)nx,
                 (long long)ny);
        prpl_fault(PRPL_CODE_F009, message, line);
        return pv_null();
    }
    int64_t length = nx == 1 ? ny : nx;
    prpl_val_t result = pv_list_new();
    result.array_rank = (uint32_t)(da > db ? da : db);
    for (int64_t i = 0; i < length; ++i) {
        prpl_val_t left = da >= db ? pv_at(a.as.list, nx == 1 ? 0 : i) : a;
        prpl_val_t right = db >= da ? pv_at(b.as.list, ny == 1 ? 0 : i) : b;
        prpl_val_t item = pv_expand_axes(left, right, da - (da >= db), db - (db >= da), op, line);
        pv_list_push_mut(result.as.list, item);
    }
    return result;
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, enum prpl_math_op op, int line) {
    return pv_expand_axes(a, b, pv_list_depth(a), pv_list_depth(b), op, line);
}

static inline prpl_uvec_i64_t prpl_uvec_i64_from_pv(prpl_val_t v) {
    prpl_uvec_i64_t out = {NULL, 0, NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        const prpl_vlist_t *l = v.as.list;
        if (pv_list_wide(l) && l->integers)
            return (prpl_uvec_i64_t){l->integers->values, l->len, NULL, 0};
#if !defined(PRPL_EMBEDDED_NO_STD)
        if (l->packing >= PRPL_PACK_I8 && l->packing <= PRPL_PACK_U32 && l->packed)
            return (prpl_uvec_i64_t){NULL, l->len, l->packed, l->packing};
#endif
        if (l->signed_bytes)
            return (prpl_uvec_i64_t){NULL, l->len, l->signed_bytes, PRPL_PACK_I8};
        int64_t n = l->len;
        out.data = (int64_t *)prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t elem = pv_at(l, i);
            out.data[i] = elem.tag == PV_INT ? elem.as.i : 0;
        }
    }
    return out;
}

static inline prpl_uvec_i64_t prpl_uvec_i64_ensure_wide(prpl_uvec_i64_t xs) {
    if (!xs.packing || xs.len <= 0)
        return xs;
    int64_t *buf = (int64_t *)prpl_rt_alloc_raw((size_t)xs.len * sizeof(int64_t));
    if (!buf)
        return (prpl_uvec_i64_t){NULL, 0, NULL, 0};
    for (int64_t i = 0; i < xs.len; ++i)
        buf[i] = prpl_uvec_i64_get(xs, i);
    return (prpl_uvec_i64_t){buf, xs.len, NULL, 0};
}

static prpl_val_t prpl_uvec_i64_to_pv_list(prpl_uvec_i64_t v) {
    prpl_val_t lst = pv_list_new();
    for (int64_t i = 0; i < v.len; ++i)
        pv_list_push_mut(lst.as.list, pv_int(prpl_uvec_i64_get(v, i)));
    return lst;
}

static prpl_val_t prpl_uvec_f64_to_pv_list(prpl_uvec_f64_t v) {
    prpl_val_t lst = pv_list_new();
    for (int64_t i = 0; i < v.len; ++i)
        pv_list_push_mut(lst.as.list, pv_float(v.data[i]));
    return lst;
}

static inline prpl_uvec_f64_t prpl_uvec_f64_from_pv(prpl_val_t v) {
    prpl_uvec_f64_t out = {NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        if (v.as.list->numbers)
            return (prpl_uvec_f64_t){v.as.list->numbers, v.as.list->len};
        int64_t n = v.as.list->len;
        out.data = (double *)prpl_rt_alloc_raw((size_t)n * sizeof(double));
        out.len = n;
        if (v.as.list->singles) {
            for (int64_t i = 0; i < n; ++i)
                out.data[i] = (double)v.as.list->singles[i];
            return out;
        }
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t elem = pv_at(v.as.list, i);
            out.data[i] = elem.tag == PV_FLOAT ? elem.as.f : (double)elem.as.i;
        }
    }
    return out;
}

static inline prpl_uvec_f64_t prpl_uvec_f64_fill(int64_t n, double val) {
    prpl_uvec_f64_t v;
    v.len = n > 0 ? n : 0;
    if (!pv_charge_list_allocation(v.len, sizeof(double)))
        return (prpl_uvec_f64_t){NULL, 0};
    v.data = v.len > 0 ? (double *)prpl_rt_alloc_raw((size_t)v.len * sizeof(double)) : NULL;
    if (v.data) {
        for (int64_t i = 0; i < v.len; ++i)
            v.data[i] = val;
    }
    return v;
}

static inline prpl_uvec_bool_t prpl_uvec_bool_from_pv(prpl_val_t v) {
    prpl_uvec_bool_t out = {NULL, 1u, 0};
    if (v.tag != PV_LIST || !v.as.list || v.as.list->len <= 0)
        return out;
    if (v.as.list->marks)
        return (prpl_uvec_bool_t){v.as.list->marks->values, v.as.list->marks->generation,
                                  v.as.list->len};
    int64_t n = v.as.list->len;
    out.values = (uint32_t *)prpl_rt_alloc_raw((size_t)n * sizeof(uint32_t));
    out.len = n;
    for (int64_t i = 0; i < n; ++i)
        out.values[i] = pv_truthy(pv_at(v.as.list, i)) ? 1u : 0u;
    return out;
}

static prpl_uvec_bool_t prpl_mut_bool(volatile prpl_val_t *v) {
    prpl_vlist_t *src = v->as.list;
    if (!src || src->len <= 0)
        return (prpl_uvec_bool_t){NULL, 1u, 0};
    if (!src->shared && src->marks)
        return (prpl_uvec_bool_t){src->marks->values, src->marks->generation, src->len};
    prpl_vlist_t *dst = pv_list_alloc(0);
    dst->len = src->len;
    dst->marks = pv_new_marks(sizeof(prpl_marks) + (size_t)src->len * sizeof(uint32_t));
    dst->marks->generation = 1u;
    for (int64_t i = 0; i < src->len; ++i)
        dst->marks->values[i] = pv_truthy(pv_at(src, i)) ? 1u : 0u;
    v->as.list = dst;
    return (prpl_uvec_bool_t){dst->marks->values, 1u, src->len};
}

static inline prpl_uvec_text_t prpl_uvec_text_from_pv(prpl_val_t v) {
    prpl_uvec_text_t out = {NULL, 0};
    if (v.tag == PV_LIST && v.as.list && v.as.list->len > 0) {
        int64_t n = v.as.list->len;
        out.data = (prpl_utext_t *)prpl_rt_alloc_raw((size_t)n * sizeof(prpl_utext_t));
        out.len = n;
        for (int64_t i = 0; i < n; ++i) {
            out.data[i] = pv_text_view(pv_at(v.as.list, i));
        }
    }
    return out;
}

// A mutable numeric view owns its storage. Detach aliases once, before the first write.
static prpl_uvec_i64_t prpl_mut_i64(volatile prpl_val_t *v) {
    prpl_vlist_t *src = v->as.list;
    if (!src->shared && pv_list_wide(src) && src->integers)
        return (prpl_uvec_i64_t){src->integers->values, src->len, NULL, 0};
    prpl_val_t dst = pv_int_range(0, src->len);
    if (!src->len)
        return (prpl_uvec_i64_t){NULL, 0, NULL, 0};
    dst.as.list->shared = false;
    int64_t *data = dst.as.list->integers->values;
    for (int64_t i = 0; i < src->len; ++i)
        data[i] = pv_at(src, i).as.i;
    *v = dst;
    return (prpl_uvec_i64_t){data, src->len, NULL, 0};
}

static prpl_uvec_f64_t prpl_mut_f64(volatile prpl_val_t *v) {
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
