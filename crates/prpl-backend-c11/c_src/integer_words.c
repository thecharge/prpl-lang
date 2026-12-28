// Fixed-width integers for hosts, Wasm and freestanding targets.
// Least significant limb first. Every carry fits in a C11 uint64_t.
// A word has 1, 2, 4, 8 or 16 live limbs (up to 512 bits). Padding above live limbs is zero.
typedef struct {
    uint32_t limb[16];
    unsigned count;
    bool sign;
} prpl_word;

static prpl_word word_zero(unsigned width, bool sign) {
    return (prpl_word){.count = width / 32u, .sign = sign};
}

static bool word_negative(prpl_word a) { return a.sign && (a.limb[a.count - 1] >> 31) != 0; }

static uint32_t word_part(prpl_word a, unsigned i) {
    if (i < a.count)
        return a.limb[i];
    return word_negative(a) ? UINT32_MAX : 0;
}

static prpl_word word_from_u64(uint64_t x, bool sign) {
    prpl_word a = word_zero(64, sign);
    a.limb[0] = (uint32_t)x;
    a.limb[1] = (uint32_t)(x >> 32);
    return a;
}

static prpl_word word_from_u64x8(uint64_t l0, uint64_t l1, uint64_t l2, uint64_t l3, uint64_t l4,
                                 uint64_t l5, uint64_t l6, uint64_t l7, bool sign) {
    prpl_word a = word_zero(512, sign);
    uint64_t src[8] = {l0, l1, l2, l3, l4, l5, l6, l7};
    for (unsigned i = 0; i < 8; ++i) {
        a.limb[2 * i] = (uint32_t)src[i];
        a.limb[2 * i + 1] = (uint32_t)(src[i] >> 32);
    }
    return a;
}

static uint64_t word_low(prpl_word a) { return ((uint64_t)word_part(a, 1) << 32) | a.limb[0]; }

// Compare the mathematical values, including differently sized operands.
static int word_compare(prpl_word a, prpl_word b) {
    if (word_negative(a) != word_negative(b))
        return word_negative(a) ? -1 : 1;
    unsigned n = a.count > b.count ? a.count : b.count;
    while (n != 0) {
        --n;
        uint32_t x = word_part(a, n), y = word_part(b, n);
        if (x != y)
            return x < y ? -1 : 1;
    }
    return 0;
}

static prpl_word word_resize(prpl_word a, unsigned width, bool sign) {
    prpl_word result = word_zero(width, sign);
    for (unsigned i = 0; i < result.count; ++i)
        result.limb[i] = word_part(a, i);
    return result;
}

static prpl_word word_complement(prpl_word a) {
    for (unsigned i = 0; i < a.count; ++i)
        a.limb[i] = ~a.limb[i];
    return a;
}

static prpl_word word_negate_bits(prpl_word a) {
    uint64_t carry = 1;
    for (unsigned i = 0; i < a.count; ++i) {
        uint64_t item = (uint64_t)~a.limb[i] + carry;
        a.limb[i] = (uint32_t)item;
        carry = item >> 32;
    }
    return a;
}

static prpl_word word_magnitude(prpl_word a) {
    if (word_negative(a))
        a = word_negate_bits(a);
    a.sign = false;
    return a;
}

static bool word_is_zero(prpl_word a) {
    for (unsigned i = 0; i < a.count; ++i) {
        if (a.limb[i] != 0)
            return false;
    }
    return true;
}

static prpl_word word_mask(prpl_word a, prpl_word b, enum prpl_bit_op op) {
    for (unsigned i = 0; i < a.count; ++i) {
        uint32_t v = word_part(b, i);
        if (op == PRPL_AND)
            a.limb[i] &= v;
        else if (op == PRPL_OR)
            a.limb[i] |= v;
        else
            a.limb[i] ^= v;
    }
    return a;
}

// Test the full count before narrowing. A shift by a multiple of 32 never
// evaluates an expression that shifts a uint32_t by its entire width.
static bool word_shift(prpl_word a, prpl_word b, enum prpl_bit_op op, prpl_word *out) {
    unsigned width = 32 * a.count;
    if (word_negative(b) || word_compare(b, word_from_u64(width, false)) >= 0)
        return false;
    unsigned skip = b.limb[0] / 32, bits = b.limb[0] % 32;
    *out = word_zero(width, a.sign);
    if (op == PRPL_USHR)
        a.sign = false;
    for (unsigned i = 0; i < a.count; ++i) {
        if (op == PRPL_SHL) {
            if (i < skip)
                continue;
            out->limb[i] = a.limb[i - skip] << bits;
            if (bits && i > skip)
                out->limb[i] |= a.limb[i - skip - 1] >> (32 - bits);
        } else {
            out->limb[i] = word_part(a, i + skip) >> bits;
            if (bits)
                out->limb[i] |= word_part(a, i + skip + 1) << (32 - bits);
        }
    }
    return true;
}

// The operands of checked arithmetic have already passed the same width
// conversion. Subtraction adds the one's complement and an incoming carry.
static bool word_add(prpl_word a, prpl_word b, bool subtract, prpl_word *result) {
    uint64_t carry = subtract ? 1 : 0;
    bool negative = word_negative(a);
    for (unsigned i = 0; i < a.count; ++i) {
        uint32_t term = subtract ? ~b.limb[i] : b.limb[i];
        uint64_t item = (uint64_t)a.limb[i] + term + carry;
        a.limb[i] = (uint32_t)item;
        carry = item >> 32;
    }
    *result = a;
    if (!a.sign)
        return (carry != 0) == subtract;
    return negative != (word_negative(b) != subtract) || negative == word_negative(a);
}

static bool word_apply_sign(prpl_word magnitude, bool sign, bool negative, prpl_word *result) {
    if (word_is_zero(magnitude))
        negative = false;
    *result = negative ? word_negate_bits(magnitude) : magnitude;
    result->sign = sign;
    return word_negative(*result) == negative;
}

static bool word_multiply(prpl_word a, prpl_word b, prpl_word *result) {
    prpl_word x = word_magnitude(a), y = word_magnitude(b);
    prpl_word product = word_zero(a.count * 32, false);
    for (unsigned i = 0; i < a.count; ++i) {
        if (x.limb[i] == 0)
            continue;
        uint64_t carry = 0;
        for (unsigned j = 0; j < b.count; ++j) {
            uint64_t term = (uint64_t)x.limb[i] * y.limb[j];
            if (i + j >= a.count) {
                if (term != 0)
                    return false;
                continue;
            }
            // (2^32 - 1)^2 + 2(2^32 - 1) fits exactly in 64 bits.
            uint64_t item = term + product.limb[i + j] + carry;
            product.limb[i + j] = (uint32_t)item;
            carry = item >> 32;
        }
        if (carry != 0)
            return false;
    }
    return word_apply_sign(product, a.sign, word_negative(a) != word_negative(b), result);
}

// Divide magnitudes from the most significant bit. The partial remainder is
// bounded by the prefix of the dividend, so it always fits the same width.
static bool word_divide(prpl_word a, prpl_word b, bool remainder, prpl_word *result) {
    if (word_is_zero(b))
        return false;
    prpl_word x = word_magnitude(a), y = word_magnitude(b);
    prpl_word q = word_zero(a.count * 32, false), r = q;
    for (unsigned bit = a.count * 32; bit != 0;) {
        --bit;
        uint32_t incoming = (x.limb[bit / 32] >> (bit % 32)) & 1u;
        for (unsigned i = 0; i < r.count; ++i) {
            uint32_t next = r.limb[i] >> 31;
            r.limb[i] = (r.limb[i] << 1) | incoming;
            incoming = next;
        }
        if (word_compare(r, y) >= 0) {
            if (!word_add(r, y, true, &r))
                return false;
            q.limb[bit / 32] |= UINT32_C(1) << (bit % 32);
        }
    }
    if (remainder)
        return word_apply_sign(r, a.sign, word_negative(a), result);
    return word_apply_sign(q, a.sign, word_negative(a) != word_negative(b), result);
}

static bool word_power(prpl_word base, prpl_word exponent, prpl_word *result) {
    if (word_negative(exponent))
        return false;
    *result = word_zero(base.count * 32, base.sign);
    result->limb[0] = 1;
    while (!word_is_zero(exponent)) {
        if ((exponent.limb[0] & 1u) != 0 && !word_multiply(*result, base, result))
            return false;
        if (!word_shift(exponent, word_from_u64(1, false), PRPL_USHR, &exponent))
            return false;
        if (!word_is_zero(exponent) && !word_multiply(base, base, &base))
            return false;
    }
    return true;
}

// 2^512 - 1 has 155 digits. Include a possible minus sign and the terminator.
static size_t word_decimal(prpl_word a, char out[160]) {
    prpl_word v = word_magnitude(a);
    size_t n = 0;
    do {
        uint64_t rest = 0;
        for (unsigned i = v.count; i != 0;) {
            --i;
            uint64_t x = (rest << 32) | v.limb[i];
            v.limb[i] = (uint32_t)(x / 10u);
            rest = x % 10u;
        }
        out[n++] = (char)('0' + rest);
    } while (!word_is_zero(v));
    if (word_negative(a))
        out[n++] = '-';
    for (size_t i = 0; i < n / 2; ++i) {
        char c = out[i];
        out[i] = out[n - i - 1];
        out[n - i - 1] = c;
    }
    out[n] = '\0';
    return n;
}
