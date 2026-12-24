/* Round finite binary64 values identically on hosted and freestanding targets.
 * Retain 18 significant digits and a sticky bit. At most 17 digits are needed
 * for a candidate, so the discarded places matter only at interval boundaries. */
typedef struct {
    uint64_t head;
    int point;
    bool tail;
} pv_decimal_head;

typedef struct {
    /* (2^55 - 1) * 5^1076 has fewer than 774 decimal digits. */
    uint32_t limb[86];
    int used;
} pv_decimal_limbs;

static void pv_scale_limbs(pv_decimal_limbs *a, uint32_t scale) {
    uint64_t carry = 0;
    for (int i = 0; i < a->used; ++i) {
        uint64_t v = (uint64_t)a->limb[i] * scale + carry;
        a->limb[i] = (uint32_t)(v % 1000000000u);
        carry = v / 1000000000u;
    }
    if (carry)
        a->limb[a->used++] = (uint32_t)carry;
}

static pv_decimal_head pv_binary_digits(uint64_t m, int shift) {
    pv_decimal_limbs a = {{(uint32_t)(m % 1000000000u), (uint32_t)(m / 1000000000u)}, 2};
    if (!a.limb[1])
        a.used = 1;
    int places = shift < 0 ? -shift : 0;
    int bits = shift < 0 ? -shift : shift;
    uint32_t radix = shift < 0 ? 5 : 2;
    while (bits >= 12) {
        pv_scale_limbs(&a, shift < 0 ? 244140625u : 4096u);
        bits -= 12;
    }
    while (bits--)
        pv_scale_limbs(&a, radix);
    int top = a.used - 1;
    uint64_t leading = (uint64_t)a.limb[top] * 1000000000u;
    if (top)
        leading += a.limb[top - 1];
    uint32_t next = top > 1 ? a.limb[top - 2] : 0;
    int point = a.used * 9 - places;
    for (uint32_t power = 100000000u; leading < UINT64_C(100000000000000000); power /= 10u) {
        leading = leading * 10u + next / power;
        next %= power;
        --point;
    }
    for (int i = 0; i < top - 2; ++i)
        next |= a.limb[i];
    return (pv_decimal_head){leading, point, next != 0};
}

static int pv_digit_compare(uint64_t candidate, int point, pv_decimal_head bound) {
    if (point != bound.point)
        return point - bound.point;
    if (candidate == bound.head)
        return bound.tail ? -1 : 0;
    return candidate < bound.head ? -1 : 1;
}

static bool pv_round_above(pv_decimal_head center, uint64_t unit, bool json) {
    uint64_t twice = (center.head % unit) * 2;
    if (twice != unit)
        return twice > unit;
    /* Display rounds decimal halfway cases upward. JSON rounds ties to even. */
    return !json || center.tail || (center.head / unit) % 2;
}

static pv_decimal_head pv_shortest_decimal(uint64_t bits, bool json) {
    int exponent = (int)(bits >> 52);
    uint64_t fraction = bits & ((UINT64_C(1) << 52) - 1u);
    uint64_t m = fraction + (exponent ? UINT64_C(1) << 52 : 0);
    int shift = (exponent ? exponent : 1) - 1077;
    bool even = (m & 1u) == 0;
    /* The predecessor of a normal power of two above the first binade is closer. */
    uint64_t gap = exponent > 1 && !fraction ? 1 : 2;
    pv_decimal_head center = pv_binary_digits(m * 4, shift);
    pv_decimal_head low = pv_binary_digits(m * 4 - gap, shift);
    pv_decimal_head high = pv_binary_digits(m * 4 + 2, shift);
    for (uint64_t unit = UINT64_C(100000000000000000); unit >= 10; unit /= 10) {
        uint64_t remainder = center.head % unit;
        uint64_t below = center.head - remainder;
        uint64_t above = below + unit;
        int up = above == UINT64_C(1000000000000000000);
        if (up)
            above /= 10;
        int l = pv_digit_compare(below, center.point, low);
        int h = pv_digit_compare(above, center.point + up, high);
        bool down_ok = l > 0 || (even && !l);
        bool up_ok = h < 0 || (even && !h);
        if (up_ok && (!down_ok || pv_round_above(center, unit, json)))
            return (pv_decimal_head){above, center.point + up, false};
        if (down_ok)
            return (pv_decimal_head){below, center.point, false};
    }
    return center;
}

static char *pv_write_exp(char *out, int exponent) {
    *out++ = 'e';
    *out++ = exponent < 0 ? '-' : '+';
    int magnitude = exponent < 0 ? -exponent : exponent;
    if (magnitude >= 100)
        *out++ = (char)('0' + magnitude / 100);
    if (magnitude >= 10)
        *out++ = (char)('0' + magnitude / 10 % 10);
    *out++ = (char)('0' + magnitude % 10);
    return out;
}

static char *pv_place_digits(char *out, const char *digits, int end, int point, bool json) {
    if (json && (point <= -5 || point > 16)) {
        *out++ = digits[0];
        if (end > 1)
            *out++ = '.';
        for (int i = 1; i < end; ++i)
            *out++ = digits[i];
        return pv_write_exp(out, point - 1);
    }
    if (point <= 0)
        *out++ = '0';
    for (int i = point < 0 ? point : 0; i < end || i < point; ++i) {
        if (i == point)
            *out++ = '.';
        *out++ = i < 0 || i >= end ? '0' : digits[i];
    }
    if (json && end <= point) {
        *out++ = '.';
        *out++ = '0';
    }
    return out;
}

/* Largest plain representation needs a sign, "0.", 323 zeros, digits and a terminator. */
static void pv_render_digits(double value, bool json, char out[330]) {
    uint64_t bits;
    memcpy(&bits, &value, sizeof(bits));
    if ((bits >> 63) && (value != 0.0 || json))
        *out++ = '-';
    bits &= UINT64_MAX >> 1;
    double magnitude = value < 0.0 ? -value : value;
    char digits[18];
    if (magnitude < 0x1p53 && (double)(uint64_t)magnitude == magnitude) {
        uint64_t whole = (uint64_t)magnitude;
        int n = 0;
        do {
            digits[17 - n++] = (char)('0' + whole % 10);
            whole /= 10;
        } while (whole);
        *pv_place_digits(out, digits + 18 - n, n, n, json) = 0;
        return;
    }
    pv_decimal_head number = pv_shortest_decimal(bits, json);
    for (int j = 17; j >= 0; --j) {
        digits[j] = (char)('0' + number.head % 10);
        number.head /= 10;
    }
    int end = 18;
    while (end > 1 && digits[end - 1] == '0')
        --end;
    *pv_place_digits(out, digits, end, number.point, json) = 0;
}
