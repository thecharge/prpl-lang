// Consume a complete decimal directly from the current input window.
// The generic decoder handles partial tokens and wider significands.
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
static inline bool http_eight_digits(uint64_t val) {
    return ((val & 0xF0F0F0F0F0F0F0F0ULL) |
            (((val + 0x0606060606060606ULL) & 0xF0F0F0F0F0F0F0F0ULL) >> 4)) ==
           0x3333333333333333ULL;
}

static inline uint32_t http_pack_eight_digits(uint64_t val) {
    const uint64_t mask = 0x000000FF000000FFULL;
    const uint64_t mul1 = 0x000F424000000064ULL;
    const uint64_t mul2 = 0x0000271000000001ULL;
    val -= 0x3030303030303030ULL;
    val = (val * 10) + (val >> 8);
    return (uint32_t)((((val & mask) * mul1) + (((val >> 16) & mask) * mul2)) >> 32);
}
#endif

static inline bool http_decimal_digits(const unsigned char **at, const unsigned char *end,
                                       uint64_t *digits) {
    const unsigned char *p = *at;
    uint64_t v = *digits;
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    while (p + 8 <= end && v <= (UINT64_MAX - 99999999ULL) / 100000000ULL) {
        uint64_t chunk;
        memcpy(&chunk, p, sizeof(chunk));
        if (!http_eight_digits(chunk))
            break;
        v = v * 100000000ULL + http_pack_eight_digits(chunk);
        p += 8;
    }
#endif
    while (p < end && *p >= '0' && *p <= '9') {
        if (v > (UINT64_MAX - 9) / 10)
            return false;
        v = v * 10 + (uint64_t)(*p++ - '0');
    }
    if (p == *at)
        return false;
    *digits = v;
    *at = p;
    return true;
}

static inline bool http_decimal_exp(const unsigned char **at, const unsigned char *end,
                                    int *shift) {
    const unsigned char *p = *at;
    if (p == end || (*p != 'e' && *p != 'E'))
        return true;
    ++p;
    bool neg = p < end && *p == '-';
    if (p < end && (*p == '-' || *p == '+'))
        ++p;
    const unsigned char *start = p;
    int exp = 0;
    while (p < end && *p >= '0' && *p <= '9') {
        if (exp < 100)
            exp = exp * 10 + (*p - '0');
        ++p;
    }
    if (p == start || exp >= 100)
        return false;
    *shift = neg ? -exp : exp;
    *at = p;
    return true;
}

static inline bool http_window_finish(prpl_json_stream *s, const unsigned char *start, size_t size,
                                      uint64_t digits, int64_t places, double *value) {
    if (size > s->token_cap || places < 0 || places > 22)
        return false;
    if (digits > (UINT64_C(1) << 53)) {
#if defined(__SIZEOF_INT128__)
        if (pv_eisel_lemire(digits, places, *start == '-', value)) {
            s->at += size;
            return true;
        }
        if ((__uint128_t)digits >= (__uint128_t)prpl_tens[places])
            return false;
#else
        return false;
#endif
    }
    *value = pv_scaled_decimal((const char *)start, digits, places);
    s->at += size;
    return true;
}

static inline bool http_window_decimal(prpl_json_stream *s, double *value) {
    if (s->at == s->end)
        return false;
    const unsigned char *start = s->data + s->at, *end = s->data + s->end;
    const unsigned char *whole = start + (*start == '-'), *at = whole;
    uint64_t digits = 0;
    if (at + 1 < end && *at == '0' && at[1] == '.') {
        at += 2;
    } else {
        if (!http_decimal_digits(&at, end, &digits) || at == end || *at != '.')
            return false;
        if (*whole == '0' && at != whole + 1)
            return false;
        ++at;
    }
    const unsigned char *fraction = at;
    if (!http_decimal_digits(&at, end, &digits) || at == end)
        return false;
    int64_t frac_len = at - fraction;
    int shift = 0;
    if (!http_decimal_exp(&at, end, &shift) || at == end || !http_token_end(*at))
        return false;
    return http_window_finish(s, start, (size_t)(at - start), digits, frac_len - shift, value);
}
