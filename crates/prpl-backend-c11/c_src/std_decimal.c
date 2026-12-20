/* Pure-MIT ISO C11 std/decimal runtime: exact base-10 fixed-point arithmetic. */

#ifdef __SIZEOF_INT128__
typedef __int128 pv_dec_i128_t;
typedef unsigned __int128 pv_dec_u128_t;
#else
typedef int64_t pv_dec_i128_t;
typedef uint64_t pv_dec_u128_t;
#endif

#define PRPL_DEC_MAX_SCALE 28

typedef struct {
    pv_dec_i128_t mantissa;
    int scale;
} pv_dec_t;

static pv_dec_i128_t pv_dec_pow10(int exp) {
    pv_dec_i128_t p = 1;
    for (int i = 0; i < exp; i++)
        p *= 10;
    return p;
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
        if (seen_dot && ++scale > PRPL_DEC_MAX_SCALE)
            return 0;
        acc = acc * 10 + (c - '0');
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
    pv_dec_u128_t abs = neg ? (pv_dec_u128_t)(-d.mantissa) : (pv_dec_u128_t)d.mantissa;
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
    pv_dec_i128_t num = (shift >= 0) ? a.mantissa * pv_dec_pow10(shift) : a.mantissa;
    pv_dec_i128_t den = (shift < 0) ? b.mantissa * pv_dec_pow10(-shift) : b.mantissa;
    pv_dec_i128_t q = num / den;
    pv_dec_i128_t r = num % den;
    if (r < 0)
        r = -r;
    pv_dec_i128_t aden = den < 0 ? -den : den;
    if (r * 2 >= aden)
        q += ((num < 0) ^ (den < 0)) ? -1 : 1;
    pv_dec_t out = {q, scale};
    return pv_dec_format(out);
}

static prpl_val_t pv_dec_round_op(pv_dec_t d, int scale) {
    if (scale < 0 || scale > PRPL_DEC_MAX_SCALE)
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    if (d.scale <= scale) {
        pv_dec_t out = {d.mantissa * pv_dec_pow10(scale - d.scale), scale};
        return pv_dec_format(out);
    }
    pv_dec_i128_t f = pv_dec_pow10(d.scale - scale);
    pv_dec_i128_t q = d.mantissa / f;
    pv_dec_i128_t r = d.mantissa % f;
    if (r < 0)
        r = -r;
    if (r * 2 >= f)
        q += (d.mantissa < 0) ? -1 : 1;
    pv_dec_t out = {q, scale};
    return pv_dec_format(out);
}

static prpl_val_t pv_dec_binary(const char *method, pv_dec_t da, pv_dec_t db, int scale_arg) {
    if (strcmp(method, "div") == 0)
        return pv_dec_div_op(da, db, scale_arg);
    if (strcmp(method, "mul") == 0) {
        if (da.scale + db.scale > PRPL_DEC_MAX_SCALE)
            return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
        pv_dec_t out = {da.mantissa * db.mantissa, da.scale + db.scale};
        return pv_dec_format(out);
    }
    int s = da.scale > db.scale ? da.scale : db.scale;
    pv_dec_i128_t ma = da.mantissa * pv_dec_pow10(s - da.scale);
    pv_dec_i128_t mb = db.mantissa * pv_dec_pow10(s - db.scale);
    if (strcmp(method, "add") == 0) {
        pv_dec_t out = {ma + mb, s};
        return pv_dec_format(out);
    }
    if (strcmp(method, "sub") == 0) {
        pv_dec_t out = {ma - mb, s};
        return pv_dec_format(out);
    }
    if (strcmp(method, "cmp") == 0)
        return pv_int(ma < mb ? -1 : (ma > mb ? 1 : 0));
    return pv_null();
}

static prpl_val_t pv_std_decimal(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "from_int") == 0) {
        pv_dec_t d = {argc > 0 ? (pv_dec_i128_t)argv[0].as.i : 0, 0};
        return pv_dec_format(d);
    }
    const char *sa = argc > 0 ? pv_to_str(argv[0]) : "";
    pv_dec_t da;
    if (!pv_dec_parse_str(sa, &da))
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    if (strcmp(method, "parse") == 0)
        return pv_dec_format(da);
    if (strcmp(method, "to_float") == 0) {
        prpl_val_t formatted = pv_dec_format(da);
        return pv_float(strtod(formatted.as.s, NULL));
    }
    if (strcmp(method, "round") == 0)
        return pv_dec_round_op(da, argc > 1 ? (int)argv[1].as.i : 0);
    const char *sb = argc > 1 ? pv_to_str(argv[1]) : "";
    pv_dec_t db;
    if (!pv_dec_parse_str(sb, &db))
        return pv_err("ValidationError", PRPL_MSG_INVALID_DECIMAL);
    return pv_dec_binary(method, da, db, argc > 2 ? (int)argv[2].as.i : 0);
}
