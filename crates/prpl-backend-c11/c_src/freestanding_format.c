/* Shared freestanding formatter for the C backends. */
#include <stdarg.h>
#include <stddef.h>
static void prpl_fmt_ch(char *buf, size_t cap, size_t *pos, char ch) {
    if (*pos + 1 < cap)
        buf[*pos] = ch;
    (*pos)++;
}
static void prpl_fmt_str(char *buf, size_t cap, size_t *pos, const char *s, int max_len) {
    if (!s)
        s = "(null)";
    for (int i = 0; (max_len < 0 || i < max_len) && s[i]; ++i) {
        prpl_fmt_ch(buf, cap, pos, s[i]);
    }
}
static void prpl_fmt_u64(char *buf, size_t cap, size_t *pos, uint64_t v, unsigned base, bool upper,
                         int width, bool zero_pad) {
    char tmp[32];
    int n = 0;
    const char *digs = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    if (v == 0)
        tmp[n++] = '0';
    while (v > 0) {
        tmp[n++] = digs[v % base];
        v /= base;
    }
    for (int i = n; i < width; ++i)
        prpl_fmt_ch(buf, cap, pos, zero_pad ? '0' : ' ');
    while (n > 0)
        prpl_fmt_ch(buf, cap, pos, tmp[--n]);
}
static int prpl_fraction_digits(uint64_t ip, int prec, bool is_g) {
    int p = prec >= 0 ? prec : 6;
    int frac_digits = p;
    if (is_g) {
        int idigs = 0;
        uint64_t tmp = ip;
        while (tmp > 0) {
            ++idigs;
            tmp /= 10u;
        }
        frac_digits = p > idigs ? (p - idigs) : 0;
    }
    if (frac_digits > 17)
        frac_digits = 17;
    return frac_digits;
}
static void prpl_fmt_f64(char *buf, size_t cap, size_t *pos, double v, int prec, bool is_g) {
    if (__builtin_isnan(v)) {
        prpl_fmt_str(buf, cap, pos, "nan", -1);
        return;
    }
    if (v < 0.0) {
        prpl_fmt_ch(buf, cap, pos, '-');
        v = -v;
    }
    if (__builtin_isinf(v)) {
        prpl_fmt_str(buf, cap, pos, "inf", -1);
        return;
    }
    if (v >= 0x1p64) {
        unsigned exponent = 0;
        while (v >= 10.0) {
            v /= 10.0;
            ++exponent;
        }
        prpl_fmt_f64(buf, cap, pos, v, prec, is_g);
        prpl_fmt_str(buf, cap, pos, "e+", 2);
        prpl_fmt_u64(buf, cap, pos, exponent, 10u, false, 0, false);
        return;
    }
    uint64_t ip = (uint64_t)v;
    int frac_digits = prpl_fraction_digits(ip, prec, is_g);
    double rem = v - (double)ip;
    uint64_t scale = 1;
    for (int i = 0; i < frac_digits; ++i)
        scale *= 10u;
    uint64_t fp = (uint64_t)(rem * (double)scale + 0.5);
    if (fp >= scale) {
        ip += 1u;
        fp -= scale;
    }
    prpl_fmt_u64(buf, cap, pos, ip, 10u, false, 0, false);
    if (frac_digits == 0)
        return;
    char fbuf[20];
    for (int i = frac_digits - 1; i >= 0; --i) {
        fbuf[i] = (char)('0' + (fp % 10u));
        fp /= 10u;
    }
    int flen = frac_digits;
    if (is_g) {
        while (flen > 0 && fbuf[flen - 1] == '0')
            --flen;
        if (flen == 0)
            return;
    }
    prpl_fmt_ch(buf, cap, pos, '.');
    for (int i = 0; i < flen; ++i)
        prpl_fmt_ch(buf, cap, pos, fbuf[i]);
}

typedef struct {
    int width;
    int precision;
    unsigned longs;
    bool size;
    bool zero_pad;
} prpl_format_spec;

static int prpl_format_decimal(const char **cursor) {
    int n = 0;
    while (prpl_decimal_digit(**cursor)) {
        int digit = *(*cursor)++ - '0';
        n = n > (INT_MAX - digit) / 10 ? INT_MAX : n * 10 + digit;
    }
    return n;
}

static prpl_format_spec prpl_read_format(const char **cursor, va_list *args) {
    prpl_format_spec spec = {0, -1, 0, false, **cursor == '0'};
    spec.width = prpl_format_decimal(cursor);
    if (**cursor == '.') {
        ++*cursor;
        if (**cursor == '*') {
            ++*cursor;
            spec.precision = va_arg(*args, int);
        } else {
            spec.precision = prpl_format_decimal(cursor);
        }
    }
    while (**cursor == 'l' || **cursor == 'z') {
        if (**cursor == 'z')
            spec.size = true;
        else
            ++spec.longs;
        ++*cursor;
    }
    return spec;
}

static uint64_t prpl_unsigned_arg(va_list *ap, prpl_format_spec spec) {
    if (spec.size)
        return va_arg(*ap, size_t);
    if (spec.longs >= 2)
        return va_arg(*ap, unsigned long long);
    if (spec.longs == 1)
        return va_arg(*ap, unsigned long);
    return va_arg(*ap, unsigned int);
}

static int64_t prpl_signed_arg(va_list *ap, prpl_format_spec spec) {
    if (spec.size)
        return va_arg(*ap, ptrdiff_t);
    if (spec.longs >= 2)
        return va_arg(*ap, long long);
    if (spec.longs == 1)
        return va_arg(*ap, long);
    return va_arg(*ap, int);
}

static void prpl_format_arg(char *buf, size_t cap, size_t *pos, char code, prpl_format_spec spec,
                            va_list *ap) {
    switch (code) {
    case '%':
        prpl_fmt_ch(buf, cap, pos, '%');
        break;
    case 'c':
        prpl_fmt_ch(buf, cap, pos, (char)va_arg(*ap, int));
        break;
    case 's':
        prpl_fmt_str(buf, cap, pos, va_arg(*ap, const char *), spec.precision);
        break;
    case 'd':
    case 'i': {
        int64_t value = prpl_signed_arg(ap, spec);
        uint64_t magnitude = (uint64_t)value;
        if (value < 0) {
            prpl_fmt_ch(buf, cap, pos, '-');
            magnitude = 0u - magnitude;
            spec.width -= spec.width > 0;
        }
        prpl_fmt_u64(buf, cap, pos, magnitude, 10, false, spec.width, spec.zero_pad);
        break;
    }
    case 'x':
    case 'X':
    case 'u':
        prpl_fmt_u64(buf, cap, pos, prpl_unsigned_arg(ap, spec), code == 'u' ? 10 : 16, code == 'X',
                     spec.width, spec.zero_pad);
        break;
    case 'g':
    case 'G':
    case 'f':
#ifndef PRPL_EMBEDDED_NO_FLOAT
        prpl_fmt_f64(buf, cap, pos, va_arg(*ap, double), spec.precision, code != 'f');
#else
        (void)va_arg(*ap, double);
#endif
        break;
    }
}

static int prpl_fs_vsnprintf(char *buf, size_t cap, const char *fmt, va_list args) {
    size_t pos = 0;
    va_list ap;
    va_copy(ap, args);
    while (*fmt) {
        if (*fmt != '%') {
            prpl_fmt_ch(buf, cap, &pos, *fmt++);
            continue;
        }
        ++fmt;
        prpl_format_spec spec = prpl_read_format(&fmt, &ap);
        if (!*fmt)
            break;
        prpl_format_arg(buf, cap, &pos, *fmt++, spec, &ap);
    }
    va_end(ap);
    if (cap > 0)
        buf[pos < cap ? pos : cap - 1] = '\0';
    return pos > INT_MAX ? -1 : (int)pos;
}
