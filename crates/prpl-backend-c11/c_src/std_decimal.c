/* Pure-MIT ISO C11 std/decimal runtime: exact base-10 fixed-point arithmetic. */

#ifdef __SIZEOF_INT128__
typedef __int128 pv_dec_i128_t;
typedef unsigned __int128 pv_dec_u128_t;
#define PRPL_DEC_MAX_SCALE 28
#else
typedef int64_t pv_dec_i128_t;
typedef uint64_t pv_dec_u128_t;
#define PRPL_DEC_MAX_SCALE 12
#endif

typedef struct {
    pv_dec_i128_t mantissa;
    int scale;
} pv_dec_t;

static prpl_val_t pv_big_op(const char *method, const char *sa, const char *sb);

static bool pv_dec_scale(pv_dec_i128_t value, int places, pv_dec_i128_t *result) {
    pv_dec_i128_t factor = 1;
    for (int i = 0; i < places; i++)
        if (__builtin_mul_overflow(factor, 10, &factor))
            return false;
    return !__builtin_mul_overflow(value, factor, result);
}

static int pv_dec_is_space(char c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r'; }

static int pv_dec_parse_body(const char *raw, size_t len, pv_dec_i128_t *out_acc, int *out_scale) {
    pv_dec_i128_t acc = 0;
    int scale = 0, seen_dot = 0, seen_digit = 0;
    for (size_t i = 0; i < len; i++) {
        char c = raw[i];
        if (c == '.' && !seen_dot) {
            seen_dot = 1;
            continue;
        }
        if (c < '0' || c > '9')
            return 0;
        seen_digit = 1;
        if (__builtin_mul_overflow(acc, 10, &acc) || __builtin_add_overflow(acc, c - '0', &acc))
            return 0;
        if (seen_dot && ++scale > PRPL_DEC_MAX_SCALE)
            return 0;
    }
    *out_acc = acc;
    *out_scale = scale;
    return seen_digit;
}

static int pv_dec_parse_str(const char *raw, pv_dec_t *out) {
    if (!raw)
        return 0;
    while (pv_dec_is_space(*raw))
        raw++;
    size_t len = strlen(raw);
    while (len > 0 && pv_dec_is_space(raw[len - 1]))
        len--;
    if (len == 0)
        return 0;
    int neg = 0;
    if (raw[0] == '-' || raw[0] == '+') {
        neg = (raw[0] == '-');
        raw++;
        len--;
    }
    pv_dec_i128_t acc = 0;
    int scale = 0;
    if (!pv_dec_parse_body(raw, len, &acc, &scale))
        return 0;
    out->mantissa = neg ? -acc : acc;
    out->scale = scale;
    return 1;
}

static prpl_val_t pv_dec_format(pv_dec_t d) {
    char buf[96];
    int neg = d.mantissa < 0;
    pv_dec_u128_t abs = (pv_dec_u128_t)d.mantissa;
    if (neg)
        abs = 0u - abs;
    char digits[64];
    int n = 0;
    if (abs == 0) {
        digits[n++] = '0';
    } else {
        while (abs > 0) {
            digits[n++] = (char)('0' + (int)(abs % 10));
            abs /= 10;
        }
    }
    int pos = 0;
    if (neg && d.mantissa != 0)
        buf[pos++] = '-';
    if (d.scale == 0) {
        for (int i = n - 1; i >= 0; i--)
            buf[pos++] = digits[i];
    } else if (n <= d.scale) {
        buf[pos++] = '0';
        buf[pos++] = '.';
        for (int i = 0; i < d.scale - n; i++)
            buf[pos++] = '0';
        for (int i = n - 1; i >= 0; i--)
            buf[pos++] = digits[i];
    } else {
        for (int i = n - 1; i >= d.scale; i--)
            buf[pos++] = digits[i];
        buf[pos++] = '.';
        for (int i = d.scale - 1; i >= 0; i--)
            buf[pos++] = digits[i];
    }
    buf[pos] = '\0';
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_dec_div_op(pv_dec_t a, pv_dec_t b, int scale) {
    if (scale < 0 || scale > PRPL_DEC_MAX_SCALE)
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    if (b.mantissa == 0)
        return pv_err("ValidationError", PRPL_MSG_DECIMAL_DIV_ZERO);
    int shift = scale + b.scale - a.scale;
    pv_dec_i128_t num = a.mantissa, den = b.mantissa;
    if (shift >= 0 ? !pv_dec_scale(num, shift, &num) : !pv_dec_scale(den, -shift, &den))
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    pv_dec_i128_t q = num / den;
    pv_dec_i128_t r = num % den;
    if (r < 0)
        r = -r;
    pv_dec_i128_t aden = den < 0 ? -den : den;
    if (r >= aden - r)
        q += ((num < 0) ^ (den < 0)) ? -1 : 1;
    pv_dec_t out = {q, scale};
    return pv_dec_format(out);
}

static prpl_val_t pv_dec_round_op(pv_dec_t d, int scale) {
    if (scale < 0 || scale > PRPL_DEC_MAX_SCALE)
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    if (d.scale <= scale) {
        pv_dec_t out = {0, scale};
        if (!pv_dec_scale(d.mantissa, scale - d.scale, &out.mantissa)) {
            prpl_sbuf_t padded = {0};
            sb_append(&padded, pv_dec_format(d).as.s);
            if (d.scale == 0)
                sb_append(&padded, ".");
            for (int i = d.scale; i < scale; i++)
                sb_append(&padded, "0");
            return pv_text(padded.data);
        }
        return pv_dec_format(out);
    }
    pv_dec_i128_t f;
    if (!pv_dec_scale(1, d.scale - scale, &f))
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    pv_dec_i128_t q = d.mantissa / f;
    pv_dec_i128_t r = d.mantissa % f;
    if (r < 0)
        r = -r;
    if (r * 2 >= f)
        q += (d.mantissa < 0) ? -1 : 1;
    pv_dec_t out = {q, scale};
    return pv_dec_format(out);
}

static prpl_val_t pv_dec_binary(const char *method, pv_dec_t da, pv_dec_t db, int scale_arg,
                                const char *sa, const char *sb) {
    if (strcmp(method, "div") == 0)
        return pv_dec_div_op(da, db, scale_arg);
    if (strcmp(method, "mul") == 0) {
        pv_dec_i128_t prod = 0;
        if (da.scale + db.scale > PRPL_DEC_MAX_SCALE ||
            __builtin_mul_overflow(da.mantissa, db.mantissa, &prod))
            return pv_big_op(method, sa, sb);
        pv_dec_t out = {prod, da.scale + db.scale};
        return pv_dec_format(out);
    }
    int s = da.scale > db.scale ? da.scale : db.scale;
    pv_dec_i128_t ma = 0, mb = 0;
    if (!pv_dec_scale(da.mantissa, s - da.scale, &ma) ||
        !pv_dec_scale(db.mantissa, s - db.scale, &mb))
        return pv_big_op(method, sa, sb);
    if (strcmp(method, "add") == 0) {
        pv_dec_i128_t sum = 0;
        if (__builtin_add_overflow(ma, mb, &sum))
            return pv_big_op(method, sa, sb);
        pv_dec_t out = {sum, s};
        return pv_dec_format(out);
    }
    if (strcmp(method, "sub") == 0) {
        pv_dec_i128_t diff = 0;
        if (__builtin_sub_overflow(ma, mb, &diff))
            return pv_big_op(method, sa, sb);
        pv_dec_t out = {diff, s};
        return pv_dec_format(out);
    }
    if (strcmp(method, "cmp") == 0)
        return pv_int(ma < mb ? -1 : (ma > mb ? 1 : 0));
    return pv_null();
}

static int pv_big_scan_digits(const char *raw, size_t len, char *buf, size_t *pos, size_t *sc) {
    int seen_dot = 0, seen_digit = 0;
    for (size_t i = 0; i < len; i++) {
        char c = raw[i];
        if (c == '.' && !seen_dot) {
            seen_dot = 1;
            continue;
        }
        if (c < '0' || c > '9')
            return 0;
        seen_digit = 1;
        if (seen_dot)
            (*sc)++;
        buf[(*pos)++] = (char)(c - '0');
    }
    return seen_digit;
}

static int pv_big_parse(const char *raw, int *neg, char **digits, size_t *dlen, size_t *scale) {
    if (!raw)
        return 0;
    while (pv_dec_is_space(*raw))
        raw++;
    size_t len = strlen(raw);
    while (len > 0 && pv_dec_is_space(raw[len - 1]))
        len--;
    if (len == 0)
        return 0;
    *neg = 0;
    if (raw[0] == '-' || raw[0] == '+') {
        *neg = (raw[0] == '-');
        raw++;
        len--;
    }
    char *buf = (char *)prpl_rt_alloc(len + 2u);
    size_t pos = 0, sc = 0;
    if (!pv_big_scan_digits(raw, len, buf, &pos, &sc))
        return 0;
    size_t lead = 0;
    while (lead + 1u < pos && buf[lead] == 0)
        lead++;
    *digits = buf + lead;
    *dlen = pos - lead;
    *scale = sc;
    if (*dlen == 1u && (*digits)[0] == 0)
        *neg = 0;
    return 1;
}

static prpl_val_t pv_big_format(int neg, const char *d, size_t n, size_t sc) {
    size_t lead = 0;
    while (lead + 1u < n && d[lead] == 0)
        lead++;
    d += lead;
    n -= lead;
    int is_zero = (n == 1u && d[0] == 0);
    char *out = (char *)prpl_rt_alloc(n + sc + 8u);
    size_t pos = 0;
    if (neg && !is_zero)
        out[pos++] = '-';
    if (sc == 0u) {
        for (size_t i = 0; i < n; i++)
            out[pos++] = (char)('0' + d[i]);
    } else if (n <= sc) {
        out[pos++] = '0';
        out[pos++] = '.';
        for (size_t i = 0; i < sc - n; i++)
            out[pos++] = '0';
        for (size_t i = 0; i < n; i++)
            out[pos++] = (char)('0' + d[i]);
    } else {
        size_t split = n - sc;
        for (size_t i = 0; i < split; i++)
            out[pos++] = (char)('0' + d[i]);
        out[pos++] = '.';
        for (size_t i = split; i < n; i++)
            out[pos++] = (char)('0' + d[i]);
    }
    out[pos] = '\0';
    return pv_text(out);
}

static prpl_val_t pv_big_mul(int neg, const char *da, size_t la, const char *db, size_t lb,
                             size_t sc) {
    size_t out_n = la + lb;
    char *acc = (char *)prpl_rt_alloc(out_n + 1u);
    memset(acc, 0, out_n + 1u);
    for (size_t i = la; i > 0; i--) {
        for (size_t j = lb; j > 0; j--) {
            int p = (int)da[i - 1] * (int)db[j - 1] + (int)acc[i + j - 1];
            acc[i + j - 1] = (char)(p % 10);
            acc[i + j - 2] = (char)(acc[i + j - 2] + p / 10);
        }
    }
    return pv_big_format(neg, acc, out_n, sc);
}

static prpl_val_t pv_big_add_same(int neg, const char *pa, size_t pa_n, const char *pb, size_t pb_n,
                                  size_t sc) {
    size_t rn = (pa_n > pb_n ? pa_n : pb_n) + 1u;
    char *res = (char *)prpl_rt_alloc(rn);
    int carry = 0;
    size_t i = pa_n, j = pb_n, k = rn;
    while (k > 0) {
        int s = (i > 0 ? pa[--i] : 0) + (j > 0 ? pb[--j] : 0) + carry;
        res[--k] = (char)(s % 10);
        carry = s / 10;
    }
    return pv_big_format(neg, res, rn, sc);
}

static prpl_val_t pv_big_sub_diff(int neg, const char *hi, size_t hi_n, const char *lo, size_t lo_n,
                                  size_t sc) {
    char *res = (char *)prpl_rt_alloc(hi_n + 1u);
    int borrow = 0;
    size_t i = hi_n, j = lo_n, k = hi_n;
    while (k > 0) {
        int diff = (int)hi[--i] - borrow - (j > 0 ? (int)lo[--j] : 0);
        if (diff < 0) {
            diff += 10;
            borrow = 1;
        } else {
            borrow = 0;
        }
        res[--k] = (char)diff;
    }
    return pv_big_format(neg, res, hi_n, sc);
}

static int pv_big_cmp_norm(int raw) { return raw < 0 ? -1 : (raw > 0 ? 1 : 0); }

static char *pv_big_pad_digits(const char *d, size_t len, size_t extra, size_t *out_n) {
    size_t pn = (len == 1u && d[0] == 0) ? 1u : (len + extra);
    char *p = (char *)prpl_rt_alloc(pn + 1u);
    memset(p, 0, pn);
    memcpy(p, d, len);
    *out_n = pn;
    return p;
}

static prpl_val_t pv_big_op(const char *method, const char *sa, const char *sb) {
    int na = 0, nb = 0;
    char *da = NULL, *db = NULL;
    size_t la = 0, lb = 0, sca = 0, scb = 0;
    if (!pv_big_parse(sa, &na, &da, &la, &sca) || !pv_big_parse(sb, &nb, &db, &lb, &scb))
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    if (strcmp(method, "mul") == 0)
        return pv_big_mul(na ^ nb, da, la, db, lb, sca + scb);
    if (strcmp(method, "sub") == 0)
        nb = !nb;
    size_t sc = sca > scb ? sca : scb, pa_n = 0u, pb_n = 0u;
    char *pa = pv_big_pad_digits(da, la, sc - sca, &pa_n);
    char *pb = pv_big_pad_digits(db, lb, sc - scb, &pb_n);
    int cmp = pv_big_cmp_norm(pa_n != pb_n ? (pa_n < pb_n ? -1 : 1) : memcmp(pa, pb, pa_n));
    if (strcmp(method, "cmp") == 0)
        return pv_int(na != nb ? (na ? -1 : 1) : (na ? -cmp : cmp));
    if (na == nb)
        return pv_big_add_same(na, pa, pa_n, pb, pb_n, sc);
    return cmp >= 0 ? pv_big_sub_diff(na, pa, pa_n, pb, pb_n, sc)
                    : pv_big_sub_diff(nb, pb, pb_n, pa, pa_n, sc);
}

static prpl_val_t pv_big_or_err(const char *m, const char *sa, const char *sb) {
    if (strcmp(m, "parse") == 0) {
        int n = 0;
        char *d = NULL;
        size_t dl = 0, sc = 0;
        return pv_big_parse(sa, &n, &d, &dl, &sc)
                   ? pv_big_format(n, d, dl, sc)
                   : pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    }
    if (strcmp(m, "add") == 0 || strcmp(m, "sub") == 0 || strcmp(m, "mul") == 0 ||
        strcmp(m, "cmp") == 0)
        return pv_big_op(m, sa, sb);
    return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
}

static prpl_val_t pv_std_decimal(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "from_int") == 0) {
        pv_dec_t d = {argc > 0 ? (pv_dec_i128_t)argv[0].as.i : 0, 0};
        return pv_dec_format(d);
    }
    const char *sa = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *sb = argc > 1 ? pv_to_str(argv[1]) : "";
    pv_dec_t da;
    if (!pv_dec_parse_str(sa, &da))
        return pv_big_or_err(method, sa, sb);
    if (strcmp(method, "parse") == 0)
        return pv_dec_format(da);
    if (strcmp(method, "to_float") == 0)
        return pv_float(strtod(pv_dec_format(da).as.s, NULL));
    if (strcmp(method, "round") == 0)
        return pv_dec_round_op(da, argc > 1 ? (int)argv[1].as.i : 0);
    pv_dec_t db;
    if (!pv_dec_parse_str(sb, &db) ||
        (strcmp(method, "mul") == 0 && da.scale + db.scale > PRPL_DEC_MAX_SCALE))
        return pv_big_or_err(method, sa, sb);
    return pv_dec_binary(method, da, db, argc > 2 ? (int)argv[2].as.i : 0, sa, sb);
}

/* Expand %g's exponent using its round-trip digits. Decimal never accepts exponent syntax. */
static const char *pv_dec_float(double value, char *buf, size_t cap) {
    pv_float_digits(buf, cap, value);
    const char *suffix = strchr(buf, 'e');
    if (!suffix)
        return buf;
    int exp = (int)strtoll(suffix + 1, NULL, 10);
    const char *start = buf + (buf[0] == '-');
    size_t digits = (size_t)(suffix - start) - (start[1] == '.');
    /* A positive %g exponent is at least the precision, so all digits precede the point. */
    size_t zeros = exp < 0 ? (size_t)(-exp - 1) : (size_t)exp + 1u - digits;
    char *plain = (char *)prpl_rt_alloc(digits + zeros + 4u);
    char *out = plain;
    if (buf[0] == '-')
        *out++ = '-';
    if (exp < 0) {
        *out++ = '0';
        *out++ = '.';
        memset(out, '0', zeros);
        out += zeros;
    }
    for (const char *p = start; p < suffix; p++)
        if (*p != '.')
            *out++ = *p;
    if (exp >= 0) {
        memset(out, '0', zeros);
        out += zeros;
    }
    *out = '\0';
    return plain;
}

static const char *pv_dec_to_raw(prpl_val_t v, char *buf, size_t cap) {
    if (v.tag == PV_DECIMAL)
        return v.as.s;
    if (v.tag == PV_INT) {
        snprintf(buf, cap, "%" PRId64, v.as.i);
        return buf;
    }
    if (v.tag == PV_FLOAT && (v.as.f - v.as.f) == 0.0)
        return pv_dec_float(v.as.f, buf, cap);
    return NULL;
}

static prpl_val_t pv_dec_trim_div(prpl_val_t res) {
    if (res.tag != PV_TEXT || !strchr(res.as.s, '.'))
        return pv_dec(res.as.s);
    size_t len = strlen(res.as.s);
    char *copy = (char *)prpl_rt_alloc(len + 1u);
    memcpy(copy, res.as.s, len + 1u);
    while (len > 0 && copy[len - 1] == '0')
        copy[--len] = '\0';
    if (len > 0 && copy[len - 1] == '.')
        copy[--len] = '\0';
    if (len == 0 || (len == 1 && copy[0] == '-'))
        return pv_dec("0");
    return pv_dec(copy);
}

static int64_t pv_dec_parse_exp(prpl_val_t b, int line) {
    if (b.tag == PV_INT)
        return b.as.i;
    if (b.tag == PV_DECIMAL) {
        char *end = NULL;
        int64_t exp = strtoll(b.as.s, &end, 10);
        if (end && *end == '\0')
            return exp;
    } else if (b.tag == PV_FLOAT && floor(b.as.f) == b.as.f) {
        return (int64_t)b.as.f;
    }
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_INVALID_DECIMAL, line);
    return 0;
}

static prpl_val_t pv_dec_mul_checked(prpl_val_t x, prpl_val_t y, int line) {
    prpl_val_t args[2] = {x, y};
    prpl_val_t res = pv_std_decimal("mul", 2, args);
    if (res.tag == PV_ERR)
        prpl_fault(PRPL_CODE_F002, res.as.err->msg, line);
    return res;
}

static void pv_dec_fault(prpl_val_t error, int line) {
    const char *msg = error.as.err->msg;
    prpl_fault(strcmp(msg, PRPL_MSG_DECIMAL_DIV_ZERO) == 0 ? PRPL_CODE_F004 : PRPL_CODE_F002, msg,
               line);
}

static prpl_val_t pv_dec_val_pow(const char *sa, prpl_val_t b, int line) {
    int64_t exp = pv_dec_parse_exp(b, line);
    if (exp == 0)
        return pv_dec("1");
    int neg = exp < 0;
    uint64_t n = neg ? (uint64_t)(-(exp + 1)) + 1u : (uint64_t)exp;
    prpl_val_t acc = pv_text("1");
    prpl_val_t cur = pv_text(sa);
    while (n > 0) {
        if (n & 1u)
            acc = pv_dec_mul_checked(acc, cur, line);
        n >>= 1u;
        if (n > 0)
            cur = pv_dec_mul_checked(cur, cur, line);
    }
    if (!neg)
        return pv_dec(acc.as.s);
    prpl_val_t dargs[3] = {pv_text("1"), acc, pv_int(18)};
    prpl_val_t q = pv_std_decimal("div", 3, dargs);
    if (q.tag == PV_ERR)
        pv_dec_fault(q, line);
    return pv_dec(q.as.s);
}

static prpl_val_t pv_dec_val_op(const char *op, prpl_val_t a, prpl_val_t b, int line) {
    char ba[64], bb[64];
    const char *sa = pv_dec_to_raw(a, ba, sizeof(ba));
    if (!sa)
        return pv_null();
    if (strcmp(op, "pow") == 0)
        return pv_dec_val_pow(sa, b, line);
    const char *sb = pv_dec_to_raw(b, bb, sizeof(bb));
    if (!sb)
        return pv_null();
    prpl_val_t args[3] = {pv_text(sa), pv_text(sb), pv_int(18)};
    int argc = strcmp(op, "div") == 0 ? 3 : 2;
    prpl_val_t res = pv_std_decimal(op, argc, args);
    if (res.tag == PV_ERR) {
        pv_dec_fault(res, line);
        return pv_null();
    }
    return strcmp(op, "div") == 0 ? pv_dec_trim_div(res) : pv_dec(res.as.s);
}

static int pv_dec_val_cmp(prpl_val_t a, prpl_val_t b) {
    char ba[64], bb[64];
    const char *sa = pv_dec_to_raw(a, ba, sizeof(ba));
    const char *sb = pv_dec_to_raw(b, bb, sizeof(bb));
    if (!sa || !sb)
        return 0;
    prpl_val_t args[2] = {pv_text(sa), pv_text(sb)};
    prpl_val_t res = pv_std_decimal("cmp", 2, args);
    return res.tag == PV_INT ? (int)res.as.i : 0;
}

static prpl_val_t pv_dec_val_neg(prpl_val_t a, int line) {
    return pv_dec_val_op("sub", pv_dec("0"), a, line);
}

static prpl_val_t pv_dec_val_cast(prpl_val_t v, int line, bool fault_on_err) {
    if (v.tag == PV_DECIMAL)
        return v;
    char buf[64];
    const char *raw = NULL;
    if (v.tag == PV_INT || v.tag == PV_FLOAT)
        raw = pv_dec_to_raw(v, buf, sizeof(buf));
    else if (v.tag == PV_TEXT)
        raw = v.as.s;
    if (raw) {
        prpl_val_t arg = pv_text(raw);
        prpl_val_t parsed = pv_std_decimal("parse", 1, &arg);
        if (parsed.tag != PV_ERR)
            return pv_dec(parsed.as.s);
    }
    if (fault_on_err) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_INVALID_DECIMAL, line);
        return pv_null();
    }
    return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
}
