/* Pure-MIT ISO C11 format specifiers ({x:.2}, {n:04x}, {n:08b}, {s:>10}) and
 * escaping helpers (url_encode, shell_escape, regex_escape): freestanding-safe. */

typedef struct {
    char fill;
    char align;
    int zero_pad;
    int width;
    int has_prec;
    int prec;
    char kind;
} pv_fmt_spec_t;

static int pv_is_align(char c) { return c == '<' || c == '>' || c == '^'; }

static size_t pv_read_uint_cap(const char *s, size_t n, size_t i, int cap, int *out) {
    int v = 0;
    while (i < n && s[i] >= '0' && s[i] <= '9') {
        if (v < cap)
            v = v * 10 + (s[i] - '0');
        i++;
    }
    *out = v > cap ? cap : v;
    return i;
}

static pv_fmt_spec_t pv_parse_fmt_spec(const char *s) {
    pv_fmt_spec_t sp = {' ', '\0', 0, 0, 0, 0, '\0'};
    if (!s || !*s)
        return sp;
    size_t n = strlen(s);
    size_t i = 0;
    if (n >= 2 && pv_is_align(s[1])) {
        sp.fill = s[0];
        sp.align = s[1];
        i = 2;
    } else if (n >= 1 && pv_is_align(s[0])) {
        sp.align = s[0];
        i = 1;
    }
    if (i < n && s[i] == '0' && sp.align == '\0') {
        sp.zero_pad = 1;
        sp.fill = '0';
        sp.align = '>';
        i++;
    }
    i = pv_read_uint_cap(s, n, i, 128, &sp.width);
    if (i < n && s[i] == '.') {
        sp.has_prec = 1;
        i = pv_read_uint_cap(s, n, i + 1, 18, &sp.prec);
    }
    if (i < n)
        sp.kind = s[i];
    return sp;
}

static void pv_fmt_int_radix(int64_t val, int radix, int upper, char *out) {
    const char *dig = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    uint64_t mag = val < 0 ? (uint64_t)(-(val + 1)) + 1u : (uint64_t)val;
    char rev[72];
    int len = 0;
    if (mag == 0) {
        rev[len++] = '0';
    } else {
        while (mag > 0) {
            rev[len++] = dig[mag % (uint64_t)radix];
            mag /= (uint64_t)radix;
        }
    }
    int pos = 0;
    if (val < 0)
        out[pos++] = '-';
    for (int i = len - 1; i >= 0; i--)
        out[pos++] = rev[i];
    out[pos] = '\0';
}

static void pv_fmt_u64_dec(uint64_t v, char *out) {
    char rev[32];
    int len = 0;
    if (v == 0) {
        rev[len++] = '0';
    } else {
        while (v > 0) {
            rev[len++] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    for (int i = 0; i < len; i++)
        out[i] = rev[len - 1 - i];
    out[len] = '\0';
}

static void pv_fmt_fixed_f64(double val, int prec, char *out) {
    if (val != val) {
        memcpy(out, "NaN", 4);
        return;
    }
    double scale = 1.0;
    for (int i = 0; i < prec; i++)
        scale *= 10.0;
    int neg = val < 0.0;
    double abs_v = neg ? -val : val;
    double scaled = abs_v * scale + 0.5;
    uint64_t rounded = (uint64_t)scaled;
    uint64_t ipow = (uint64_t)scale;
    uint64_t whole = ipow > 0 ? rounded / ipow : rounded;
    uint64_t frac = ipow > 0 ? rounded % ipow : 0;
    int pos = 0;
    if (neg && rounded > 0)
        out[pos++] = '-';
    char wbuf[32];
    pv_fmt_u64_dec(whole, wbuf);
    size_t wlen = strlen(wbuf);
    memcpy(out + pos, wbuf, wlen);
    pos += (int)wlen;
    if (prec > 0) {
        out[pos++] = '.';
        char fbuf[32];
        pv_fmt_u64_dec(frac, fbuf);
        size_t flen = strlen(fbuf);
        for (int i = (int)flen; i < prec; i++)
            out[pos++] = '0';
        memcpy(out + pos, fbuf, flen);
        pos += (int)flen;
    }
    out[pos] = '\0';
}

static prpl_val_t pv_fmt_apply_pad(const char *core, size_t len, pv_fmt_spec_t sp, int is_num) {
    if (sp.width <= 0 || len >= (size_t)sp.width)
        return pv_text_segment(core, len);
    int pad = sp.width - (int)len;
    char align = sp.align != '\0' ? sp.align : (is_num ? '>' : '<');
    char *out = (char *)prpl_rt_alloc(len + (size_t)pad + 1);
    size_t pos = 0;
    if (sp.zero_pad && core[0] == '-') {
        out[pos++] = '-';
        for (int i = 0; i < pad; i++)
            out[pos++] = '0';
        memcpy(out + pos, core + 1, len - 1);
        pos += len - 1;
    } else if (align == '>') {
        for (int i = 0; i < pad; i++)
            out[pos++] = sp.fill;
        memcpy(out + pos, core, len);
        pos += len;
    } else if (align == '^') {
        int left = pad / 2;
        for (int i = 0; i < left; i++)
            out[pos++] = sp.fill;
        memcpy(out + pos, core, len);
        pos += len;
        for (int i = 0; i < pad - left; i++)
            out[pos++] = sp.fill;
    } else {
        memcpy(out + pos, core, len);
        pos += len;
        for (int i = 0; i < pad; i++)
            out[pos++] = sp.fill;
    }
    out[pos] = '\0';
    return pv_text_n(out, pos);
}

static prpl_val_t pv_format_with_spec(prpl_val_t val, const char *spec_str) {
    pv_fmt_spec_t sp = pv_parse_fmt_spec(spec_str);
    char buf[128];
    if (val.tag == PV_INT) {
        if (sp.kind == 'x')
            pv_fmt_int_radix(val.as.i, 16, 0, buf);
        else if (sp.kind == 'X')
            pv_fmt_int_radix(val.as.i, 16, 1, buf);
        else if (sp.kind == 'b')
            pv_fmt_int_radix(val.as.i, 2, 0, buf);
        else if (sp.kind == 'o')
            pv_fmt_int_radix(val.as.i, 8, 0, buf);
        else if (sp.kind == 'f' || sp.kind == 'F' || sp.has_prec)
            pv_fmt_fixed_f64((double)val.as.i, sp.has_prec ? sp.prec : 6, buf);
        else
            pv_fmt_int_radix(val.as.i, 10, 0, buf);
        return pv_fmt_apply_pad(buf, strlen(buf), sp, 1);
    }
    if (val.tag == PV_FLOAT) {
        if (sp.kind == 'f' || sp.kind == 'F' || sp.has_prec) {
            pv_fmt_fixed_f64(val.as.f, sp.has_prec ? sp.prec : 6, buf);
            return pv_fmt_apply_pad(buf, strlen(buf), sp, 1);
        }
        const char *number = pv_to_str(val);
        return pv_fmt_apply_pad(number, strlen(number), sp, 1);
    }
    prpl_val_t text = pv_as_text_value(val);
    return pv_fmt_apply_pad(text.as.s, pv_text_bytes(text), sp, 0);
}

static prpl_val_t pv_text_url_encode(const char *s, size_t n) {
    static const char HEX[] = "0123456789ABCDEF";
    char *out = (char *)prpl_rt_alloc(n * 3 + 1);
    size_t pos = 0;
    for (size_t i = 0; i < n; i++) {
        uint8_t b = (uint8_t)s[i];
        int ok = (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9') ||
                 b == '-' || b == '_' || b == '.' || b == '~';
        if (ok) {
            out[pos++] = (char)b;
        } else {
            out[pos++] = '%';
            out[pos++] = HEX[b >> 4];
            out[pos++] = HEX[b & 0x0F];
        }
    }
    out[pos] = '\0';
    return pv_text_n(out, pos);
}

static prpl_val_t pv_text_shell_escape(const char *s, size_t n) {
    char *out = (char *)prpl_rt_alloc(n * 4 + 3);
    size_t pos = 0;
    out[pos++] = '\'';
    for (size_t i = 0; i < n; i++) {
        if (s[i] == '\'') {
            out[pos++] = '\'';
            out[pos++] = '\\';
            out[pos++] = '\'';
            out[pos++] = '\'';
        } else {
            out[pos++] = s[i];
        }
    }
    out[pos++] = '\'';
    out[pos] = '\0';
    return pv_text_n(out, pos);
}

static int pv_is_regex_meta(char c) {
    static const char META[] = "\\.+*?()|[]{}^$";
    for (size_t i = 0; META[i] != '\0'; i++) {
        if (META[i] == c)
            return 1;
    }
    return 0;
}

static prpl_val_t pv_text_regex_escape(const char *s, size_t n) {
    char *out = (char *)prpl_rt_alloc(n * 2 + 1);
    size_t pos = 0;
    for (size_t i = 0; i < n; i++) {
        if (pv_is_regex_meta(s[i]))
            out[pos++] = '\\';
        out[pos++] = s[i];
    }
    out[pos] = '\0';
    return pv_text_n(out, pos);
}
