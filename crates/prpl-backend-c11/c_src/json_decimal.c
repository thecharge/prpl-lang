// The JSON lexer has checked the grammar. Up to 18 digits fit without overflow.
static prpl_val_t pv_json_integer(const char *start, size_t length) {
    size_t sign = *start == '-' ? 1u : 0u;
    // JSON negative zero retains its floating sign in the reference VM.
    if (sign && length == 2 && start[1] == '0')
        return pv_float(-0.0);
    if (length - sign <= 18u) {
        int64_t value = 0;
        for (size_t i = sign; i < length; ++i)
            value = value * 10 + (start[i] - '0');
        return pv_int(sign ? -value : value);
    }
    // The caller limits the token to 20 bytes, including any minus sign.
    char text[21];
    memcpy(text, start, length);
    text[length] = '\0';
    return pv_decimal_value(text, true);
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static const double prpl_tens[] = {
    1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,  1e8,  1e9,  1e10, 1e11,
    1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
};

#if defined(__SIZEOF_INT128__)
typedef struct {
    uint64_t hi, lo;
    int shift;
} prpl_inv_ten;

// Normalized 128-bit floor(2^shift / 10^p) reciprocals for Eisel-Lemire fast-path.
static const prpl_inv_ten prpl_inv_tens[23] = {
    {UINT64_C(0x8000000000000000), UINT64_C(0x0000000000000000), 127},
    {UINT64_C(0xcccccccccccccccc), UINT64_C(0xcccccccccccccccc), 131},
    {UINT64_C(0xa3d70a3d70a3d70a), UINT64_C(0x3d70a3d70a3d70a3), 134},
    {UINT64_C(0x83126e978d4fdf3b), UINT64_C(0x645a1cac083126e9), 137},
    {UINT64_C(0xd1b71758e219652b), UINT64_C(0xd3c36113404ea4a8), 141},
    {UINT64_C(0xa7c5ac471b478423), UINT64_C(0x0fcf80dc33721d53), 144},
    {UINT64_C(0x8637bd05af6c69b5), UINT64_C(0xa63f9a49c2c1b10f), 147},
    {UINT64_C(0xd6bf94d5e57a42bc), UINT64_C(0x3d32907604691b4c), 151},
    {UINT64_C(0xabcc77118461cefc), UINT64_C(0xfdc20d2b36ba7c3d), 154},
    {UINT64_C(0x89705f4136b4a597), UINT64_C(0x31680a88f8953030), 157},
    {UINT64_C(0xdbe6fecebdedd5be), UINT64_C(0xb573440e5a884d1b), 161},
    {UINT64_C(0xafebff0bcb24aafe), UINT64_C(0xf78f69a51539d748), 164},
    {UINT64_C(0x8cbccc096f5088cb), UINT64_C(0xf93f87b7442e45d3), 167},
    {UINT64_C(0xe12e13424bb40e13), UINT64_C(0x2865a5f206b06fb9), 171},
    {UINT64_C(0xb424dc35095cd80f), UINT64_C(0x538484c19ef38c94), 174},
    {UINT64_C(0x901d7cf73ab0acd9), UINT64_C(0x0f9d37014bf60a10), 177},
    {UINT64_C(0xe69594bec44de15b), UINT64_C(0x4c2ebe687989a9b3), 181},
    {UINT64_C(0xb877aa3236a4b449), UINT64_C(0x09befeb9fad487c2), 184},
    {UINT64_C(0x9392ee8e921d5d07), UINT64_C(0x3aff322e62439fcf), 187},
    {UINT64_C(0xec1e4a7db69561a5), UINT64_C(0x2b31e9e3d06c32e5), 191},
    {UINT64_C(0xbce5086492111aea), UINT64_C(0x88f4bb1ca6bcf584), 194},
    {UINT64_C(0x971da05074da7bee), UINT64_C(0xd3f6fc16ebca5e03), 197},
    {UINT64_C(0xf1c90080baf72cb1), UINT64_C(0x5324c68b12dd6338), 201},
};

// A denominator through 10^22 needs at most 74 bits. The shifted dividend fits in 127.
// Round the exact rational to nearest, breaking ties on the low bit of the significand.
static double pv_decimal_ratio(uint64_t digits, double divisor) {
    __uint128_t den = (__uint128_t)divisor;
    __uint128_t numerator = digits;
    int places = 52;
    while (numerator < den) {
        numerator <<= 1;
        ++places;
    }
    numerator <<= 52;
    uint64_t bits = (uint64_t)(numerator / den);
    __uint128_t twice = (numerator % den) << 1;
    if (twice > den || (twice == den && (bits & 1)))
        ++bits;
    return ldexp((double)bits, -places);
}

// Fast Eisel-Lemire 128-bit multiply conversion; falls back on halfway ambiguity.
static bool pv_eisel_lemire(uint64_t digits, int64_t places, bool negative, double *out) {
    if (!digits) {
        *out = negative ? -0.0 : 0.0;
        return true;
    }
    int lz = __builtin_clzll(digits);
    uint64_t sig = digits << lz;
    prpl_inv_ten inv = prpl_inv_tens[places];
    __uint128_t hi = (__uint128_t)sig * inv.hi;
    uint64_t lo_carry = (uint64_t)(((__uint128_t)sig * inv.lo) >> 64);
    __uint128_t prod = hi + lo_carry;
    uint64_t upper = (uint64_t)(prod >> 64);
    uint64_t lower = (uint64_t)prod;
    int msb = (int)(upper >> 63);
    int rshift = 10 + msb;
    uint64_t mask = (UINT64_C(1) << rshift) - 1u;
    uint64_t rem = upper & mask;
    uint64_t half = UINT64_C(1) << (rshift - 1);
    // Reject near-halfway or near-carry ambiguity (error bound <= 2 ULPs of lower).
    if (lower >= UINT64_C(0xfffffffffffffffe) && (rem == half - 1u || rem == mask))
        return false;
    if (lower <= 2u && rem == half)
        return false;
    uint64_t mant = upper >> rshift;
    if (rem > half || (rem == half && ((mant & 1u) || lower > 0)))
        ++mant;
    int exp = 128 - lz - inv.shift + rshift + 52 + 1023;
    if (mant >= (UINT64_C(1) << 53)) {
        mant >>= 1;
        ++exp;
    }
    if (exp <= 0 || exp >= 2047)
        return false;
    uint64_t ieee =
        ((uint64_t)negative << 63) | ((uint64_t)exp << 52) | (mant & ((UINT64_C(1) << 52) - 1u));
    memcpy(out, &ieee, sizeof(*out));
    return true;
}
#endif

// The caller checked the JSON grammar. Large exponents use the platform conversion.
static int pv_decimal_shift(const char *cursor, const char *end) {
    if (cursor == end)
        return 0;
    ++cursor;
    bool negative = *cursor == '-';
    if (negative || *cursor == '+')
        ++cursor;
    int exponent = 0;
    for (; cursor < end && exponent < 100; ++cursor)
        exponent = exponent * 10 + (*cursor - '0');
    return negative ? -exponent : exponent;
}

static double pv_scaled_decimal(const char *start, uint64_t digits, int64_t places) {
    if (places < 0 || (size_t)places >= sizeof(prpl_tens) / sizeof(*prpl_tens))
        return strtod(start, NULL);
    bool negative = *start == '-';
    double divisor = prpl_tens[places];
    if (digits <= (UINT64_C(1) << 53))
        return (negative ? -(double)digits : (double)digits) / divisor;
#if defined(__SIZEOF_INT128__)
    double fast;
    if (pv_eisel_lemire(digits, places, negative, &fast))
        return fast;
    if ((__uint128_t)digits < (__uint128_t)divisor) {
        double value = pv_decimal_ratio(digits, divisor);
        return negative ? -value : value;
    }
#endif
    return strtod(start, NULL);
}
#endif

static double pv_json_decimal(const char *start, const char *end) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *cursor = start + (*start == '-');
    const char *fraction = NULL;
    uint64_t digits = 0;
    for (; cursor < end && *cursor != 'e' && *cursor != 'E'; ++cursor) {
        if (*cursor == '.') {
            fraction = cursor + 1;
            continue;
        }
        if (digits > (UINT64_MAX - 9) / 10)
            return strtod(start, NULL);
        digits = digits * 10u + (uint64_t)(*cursor - '0');
    }
    int shift = pv_decimal_shift(cursor, end);
    if (shift <= -100 || shift >= 100)
        return strtod(start, NULL);
    int64_t places = (fraction ? cursor - fraction : 0) - shift;
    return pv_scaled_decimal(start, digits, places);
#else
    (void)end;
#endif
    return strtod(start, NULL);
}

/* A short decimal without an exponent always fits binary64. Skipping a
 * value must still reject out-of-range numbers, just like decoding it. */
static bool pv_json_decimal_fits(const char *start, const char *end, bool fractional) {
    size_t bytes = (size_t)(end - start);
    const uint8_t *input = (const uint8_t *)start;
    if (bytes <= 308 && (!fractional || (!prpl_memchr_simd(input, bytes, 'E') &&
                                         !prpl_memchr_simd(input, bytes, 'e'))))
        return true;
    double number = pv_json_decimal(start, end);
    return (number - number) == 0.0;
}
