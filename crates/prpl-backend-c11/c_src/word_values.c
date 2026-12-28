// Keep the signed integer hot path inline. The wide payload is immutable
// and travels through arena promotion just like a text or a decimal.
static inline bool pv_integer_tag(prpl_tag_t tag) {
    return tag == PV_INT || tag == PV_UINT || tag == PV_WORD;
}

static inline bool pv_integer_pair(prpl_val_t a, prpl_val_t b) {
    return (a.tag != PV_INT || b.tag != PV_INT) && pv_integer_tag(a.tag) && pv_integer_tag(b.tag);
}

static prpl_word pv_word_read(prpl_val_t v) {
    if (v.tag == PV_WORD)
        return *v.as.word;
    if (v.tag == PV_UINT)
        return word_from_u64(v.as.u, false);
    return word_from_u64((uint64_t)v.as.i, true);
}

PRPL_INLINE prpl_val_t pv_word_value(prpl_word word) {
    uint32_t hi = 0;
    for (unsigned i = 2; i < word.count; ++i)
        hi |= word.limb[i];
    if (hi == 0) {
        uint64_t lo = ((uint64_t)word.limb[1] << 32) | word.limb[0];
        if (!word.sign || (lo >> 63) == 0) {
            if (lo <= (uint64_t)INT64_MAX)
                return pv_int((int64_t)lo);
            return (prpl_val_t){.tag = PV_UINT, .as.u = lo};
        }
        if (word.count == 2)
            return pv_int(prpl_pattern(lo));
    } else if (word.sign && word_negative(word)) {
        uint32_t all = UINT32_MAX;
        for (unsigned i = 2; i < word.count; ++i)
            all &= word.limb[i];
        if (all == UINT32_MAX && (word.limb[1] >> 31) != 0)
            return pv_int(prpl_pattern(((uint64_t)word.limb[1] << 32) | word.limb[0]));
    }
    prpl_word *copy = prpl_rt_alloc(sizeof(*copy));
    *copy = word;
    return (prpl_val_t){.tag = PV_WORD, .as.word = copy};
}

static prpl_val_t pv_word_failure(const char *message, int line) {
    prpl_fault(PRPL_CODE_F002, message, line);
    return pv_null();
}

static bool pv_word_fits(prpl_val_t value, unsigned width, bool sign) {
    if (!pv_integer_tag(value.tag))
        return false;
    if (width < 64) {
        int64_t hi = (INT64_C(1) << (width - (unsigned)sign)) - 1;
        int64_t lo = sign ? -hi - 1 : 0;
        return value.tag == PV_INT && lo <= value.as.i && value.as.i <= hi;
    }
    if (value.tag == PV_INT)
        return sign || value.as.i >= 0;
    prpl_word number = pv_word_read(value);
    return word_compare(number, word_resize(number, width, sign)) == 0;
}

static prpl_val_t pv_word_bind(prpl_val_t value, unsigned width, bool sign, int line) {
    if (pv_word_fits(value, width, sign))
        return value;
    prpl_fault(PRPL_CODE_F005, PRPL_MSG_INT_OUT_OF_RANGE, line);
    return pv_null();
}

static bool word_fit_magnitude(prpl_word mag, bool negative, unsigned width, bool sign,
                               prpl_word *out) {
    if (word_is_zero(mag)) {
        *out = word_zero(width, sign);
        return true;
    }
    if (negative) {
        if (!sign)
            return false;
        prpl_word negated = word_negate_bits(mag);
        negated.sign = true;
        if (!word_negative(negated))
            return false;
        prpl_word resized = word_resize(negated, width, true);
        if (word_compare(negated, resized) != 0)
            return false;
        *out = resized;
        return true;
    }
    prpl_word resized = word_resize(mag, width, sign);
    if (word_compare(mag, resized) != 0)
        return false;
    *out = resized;
    return true;
}

static prpl_val_t pv_word_wide_literal(uint64_t l0, uint64_t l1, uint64_t l2, uint64_t l3,
                                       uint64_t l4, uint64_t l5, uint64_t l6, uint64_t l7,
                                       bool negative, unsigned width, bool sign, int line) {
    prpl_word mag = word_from_u64x8(l0, l1, l2, l3, l4, l5, l6, l7, false);
    prpl_word resized;
    if (!word_fit_magnitude(mag, negative, width, sign, &resized)) {
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_INT_OUT_OF_RANGE, line);
        return pv_null();
    }
    return pv_word_value(resized);
}

static prpl_val_t pv_word_unary(prpl_val_t value, unsigned width, bool sign, bool invert,
                                int line) {
    if (!pv_integer_tag(value.tag))
        return pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
    prpl_word x = word_resize(pv_word_read(value), width, sign);
    if (invert)
        return pv_word_value(word_complement(x));
    prpl_word result;
    if (!word_add(word_zero(width, sign), x, true, &result))
        return pv_word_failure(PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    return pv_word_value(result);
}

static inline bool pv_word_mask_same_width(prpl_val_t a, prpl_val_t b, unsigned count, bool sign,
                                           enum prpl_bit_op op, prpl_val_t *out_val) {
    if (a.tag != PV_WORD || b.tag != PV_WORD || a.as.word->count != count ||
        b.as.word->count != count)
        return false;
    prpl_word out = {.count = count, .sign = sign};
    for (unsigned i = 0; i < count; ++i) {
        uint32_t x = a.as.word->limb[i], y = b.as.word->limb[i];
        out.limb[i] = op == PRPL_AND ? (x & y) : (op == PRPL_OR ? (x | y) : (x ^ y));
    }
    *out_val = pv_word_value(out);
    return true;
}

PRPL_INLINE prpl_val_t pv_word_bits(prpl_val_t a, prpl_val_t b, unsigned width, bool sign,
                                    enum prpl_bit_op op, int line) {
    if (!pv_integer_tag(a.tag) || !pv_integer_tag(b.tag))
        return pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
    if (op == PRPL_AND || op == PRPL_OR || op == PRPL_XOR) {
        prpl_val_t fast;
        if (pv_word_mask_same_width(a, b, width / 32u, sign, op, &fast))
            return fast;
        return pv_word_value(
            word_mask(word_resize(pv_word_read(a), width, sign), pv_word_read(b), op));
    }
    prpl_word result;
    if (!word_shift(word_resize(pv_word_read(a), width, sign), pv_word_read(b), op, &result))
        return pv_word_failure(prpl_shift_message((int)width - 1), line);
    return pv_word_value(result);
}

PRPL_INLINE bool pv_word_and_nonzero(prpl_val_t a, prpl_val_t b, unsigned width, bool sign,
                                     int line) {
    if (!pv_integer_tag(a.tag) || !pv_integer_tag(b.tag)) {
        (void)pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
        return false;
    }
    unsigned count = width / 32u;
    if (a.tag == PV_WORD && b.tag == PV_WORD && a.as.word->count == count &&
        b.as.word->count == count) {
        uint32_t acc = 0;
        for (unsigned i = 0; i < count; ++i)
            acc |= a.as.word->limb[i] & b.as.word->limb[i];
        return acc != 0;
    }
    prpl_word x = word_resize(pv_word_read(a), width, sign);
    prpl_word y = pv_word_read(b);
    uint32_t acc = 0;
    for (unsigned i = 0; i < x.count; ++i)
        acc |= x.limb[i] & word_part(y, i);
    return acc != 0;
}

static inline bool pv_word_shift_index(prpl_val_t shift, unsigned width, unsigned *out_bit) {
    if (shift.tag == PV_INT) {
        if (shift.as.i < 0 || (uint64_t)shift.as.i >= (uint64_t)width)
            return false;
        *out_bit = (unsigned)shift.as.i;
        return true;
    }
    if (shift.tag == PV_UINT) {
        if (shift.as.u >= (uint64_t)width)
            return false;
        *out_bit = (unsigned)shift.as.u;
        return true;
    }
    prpl_word s = pv_word_read(shift);
    if (word_negative(s) || word_compare(s, word_from_u64(width, false)) >= 0)
        return false;
    *out_bit = s.limb[0];
    return true;
}

PRPL_INLINE bool pv_word_test_bit(prpl_val_t a, prpl_val_t shift, unsigned width, bool sign,
                                  int line) {
    if (!pv_integer_tag(a.tag) || !pv_integer_tag(shift.tag)) {
        (void)pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
        return false;
    }
    unsigned bit = 0;
    if (!pv_word_shift_index(shift, width, &bit)) {
        (void)pv_word_failure(prpl_shift_message((int)width - 1), line);
        return false;
    }
    if (a.tag == PV_WORD) {
        unsigned limb_i = bit >> 5;
        uint32_t w = limb_i < a.as.word->count ? a.as.word->limb[limb_i]
                                               : (word_negative(*a.as.word) ? UINT32_MAX : 0u);
        return ((w >> (bit & 31u)) & 1u) != 0u;
    }
    if (a.tag == PV_INT)
        return bit < 64u ? ((((uint64_t)a.as.i >> bit) & 1u) != 0u) : (sign && a.as.i < 0);
    return bit < 64u && ((a.as.u >> bit) & 1u) != 0u;
}

PRPL_INLINE bool pv_word_and_shl_nonzero(prpl_val_t mask, prpl_val_t base, prpl_val_t shift,
                                         unsigned width, bool sign, int line) {
    if ((base.tag == PV_INT && base.as.i == 1) || (base.tag == PV_UINT && base.as.u == 1))
        return pv_word_test_bit(mask, shift, width, sign, line);
    if (!pv_integer_tag(mask.tag) || !pv_integer_tag(base.tag) || !pv_integer_tag(shift.tag)) {
        (void)pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
        return false;
    }
    prpl_word shifted;
    if (!word_shift(word_resize(pv_word_read(base), width, sign), pv_word_read(shift), PRPL_SHL,
                    &shifted)) {
        (void)pv_word_failure(prpl_shift_message((int)width - 1), line);
        return false;
    }
    prpl_word m = word_resize(pv_word_read(mask), width, sign);
    uint32_t acc = 0;
    for (unsigned i = 0; i < m.count; ++i)
        acc |= m.limb[i] & shifted.limb[i];
    return acc != 0;
}

enum prpl_word_op {
    PRPL_WORD_ADD,
    PRPL_WORD_SUB,
    PRPL_WORD_MUL,
    PRPL_WORD_DIV,
    PRPL_WORD_REM,
    PRPL_WORD_POW
};

static bool pv_word_calculate(prpl_word x, prpl_word y, enum prpl_word_op op, prpl_word *result) {
    switch (op) {
    case PRPL_WORD_ADD:
    case PRPL_WORD_SUB:
        return word_add(x, y, op == PRPL_WORD_SUB, result);
    case PRPL_WORD_MUL:
        return word_multiply(x, y, result);
    case PRPL_WORD_DIV:
    case PRPL_WORD_REM:
        return word_divide(x, y, op == PRPL_WORD_REM, result);
    case PRPL_WORD_POW:
        return word_power(x, y, result);
    }
    return false;
}

static prpl_val_t pv_word_math(prpl_val_t a, prpl_val_t b, unsigned width, bool sign,
                               enum prpl_word_op op, int line) {
    if (!pv_integer_tag(a.tag) || !pv_integer_tag(b.tag))
        return pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
    prpl_word left = pv_word_read(a), right = pv_word_read(b);
    prpl_word x = word_resize(left, width, sign);
    prpl_word y = op == PRPL_WORD_POW ? right : word_resize(right, width, sign);
    if ((op == PRPL_WORD_DIV || op == PRPL_WORD_REM) && word_is_zero(right)) {
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return pv_null();
    }
    if (op == PRPL_WORD_POW && word_negative(right))
        return pv_word_failure(PRPL_MSG_NEGATIVE_INTEGER_EXPONENT, line);
    prpl_word result;
    if (word_compare(left, x) != 0 || word_compare(right, y) != 0 ||
        !pv_word_calculate(x, y, op, &result))
        return pv_word_failure(PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    return pv_word_value(result);
}

static prpl_val_t pv_word_dynamic(prpl_val_t a, prpl_val_t b, enum prpl_word_op op, int line) {
    prpl_word x = pv_word_read(a);
    return pv_word_math(a, b, x.count * 32u, x.sign, op, line);
}
