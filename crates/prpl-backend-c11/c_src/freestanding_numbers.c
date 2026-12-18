/* Numeric conversions shared by the embedded and WebAssembly C runtimes. */
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>

static bool prpl_decimal_digit(char c) { return c >= '0' && c <= '9'; }

static int prpl_hex_digit(char c) {
    if (prpl_decimal_digit(c))
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

static bool prpl_take_sign(const char **cursor) {
    char sign = **cursor;
    if (sign == '-' || sign == '+')
        ++*cursor;
    return sign == '-';
}

static const char *prpl_skip_ascii_space(const char *s) {
    while (*s == ' ' || (*s >= '\t' && *s <= '\r'))
        ++s;
    return s;
}

static int64_t prpl_fs_strtoll(const char *input, char **end, int base) {
    const char *p = prpl_skip_ascii_space(input);
    bool negative = prpl_take_sign(&p);
    if ((base == 0 || base == 16) && p[0] == '0' && (p[1] == 'x' || p[1] == 'X') &&
        prpl_hex_digit(p[2]) >= 0) {
        base = 16;
        p += 2;
    }
    if (base == 0)
        base = 10;
    const char *digits = p;
    uint64_t limit = (uint64_t)INT64_MAX + (unsigned)negative;
    uint64_t magnitude = 0;
    for (int d = prpl_hex_digit(*p); d >= 0 && d < base; d = prpl_hex_digit(*++p)) {
        uint64_t digit = (unsigned)d;
        magnitude = magnitude > (limit - digit) / (unsigned)base
                        ? limit
                        : magnitude * (unsigned)base + digit;
    }
    if (end)
        *end = (char *)(p == digits ? input : p);
    if (magnitude > (uint64_t)INT64_MAX)
        return INT64_MIN;
    return negative ? -(int64_t)magnitude : (int64_t)magnitude;
}

static int prpl_decimal_exponent(const char **cursor) {
    const char *p = *cursor;
    if (*p != 'e' && *p != 'E')
        return 0;
    ++p;
    bool negative = prpl_take_sign(&p);
    if (!prpl_decimal_digit(*p))
        return 0;
    int magnitude = 0;
    while (prpl_decimal_digit(*p)) {
        if (magnitude <= (INT_MAX - 9) / 10)
            magnitude = magnitude * 10 + (*p - '0');
        ++p;
    }
    *cursor = p;
    return negative ? -magnitude : magnitude;
}

static double prpl_scale_decimal(double mantissa, int64_t exponent) {
    if (mantissa == 0.0)
        return 0.0;
    if (exponent > 308)
        return __builtin_huge_val();
    if (exponent < -350)
        return 0.0;
    if (exponent < -256) {
        mantissa /= 1e256;
        exponent += 256;
    }
    unsigned power = (unsigned)(exponent < 0 ? -exponent : exponent);
    double scale = 1.0, factor = 10.0;
    while (power > 0) {
        if (power & 1u)
            scale *= factor;
        power >>= 1;
        if (power > 0)
            factor *= factor;
    }
    return exponent < 0 ? mantissa / scale : mantissa * scale;
}

static double prpl_fs_strtod(const char *input, char **end) {
    const char *p = prpl_skip_ascii_space(input);
    bool negative = prpl_take_sign(&p);
    bool fraction = false, consumed = false;
    uint64_t mantissa = 0;
    int64_t exponent = 0;
    for (; prpl_decimal_digit(*p) || (*p == '.' && !fraction); ++p) {
        if (*p == '.') {
            fraction = true;
            continue;
        }
        consumed = true;
        if (mantissa < UINT64_C(100000000000000000)) {
            mantissa = mantissa * 10u + (unsigned)(*p - '0');
            exponent -= fraction;
        } else if (!fraction) {
            ++exponent;
        }
    }
    if (consumed)
        exponent += prpl_decimal_exponent(&p);
    if (end)
        *end = (char *)(consumed ? p : input);
    double result = prpl_scale_decimal((double)mantissa, exponent);
    return negative ? -result : result;
}
