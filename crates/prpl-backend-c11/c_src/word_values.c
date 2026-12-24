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

static prpl_val_t pv_word_value(prpl_word word) {
    uint64_t bits = word_low(word);
    if (word_compare(word, word_from_u64(bits, true)) == 0)
        return pv_int(prpl_pattern(bits));
    if (word_compare(word, word_from_u64(bits, false)) == 0)
        return (prpl_val_t){.tag = PV_UINT, .as.u = bits};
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

static prpl_val_t pv_word_bits(prpl_val_t a, prpl_val_t b, unsigned width, bool sign,
                               enum prpl_bit_op op, int line) {
    if (!pv_integer_tag(a.tag) || !pv_integer_tag(b.tag))
        return pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
    prpl_word x = word_resize(pv_word_read(a), width, sign);
    prpl_word y = pv_word_read(b);
    if (op == PRPL_AND || op == PRPL_OR || op == PRPL_XOR)
        return pv_word_value(word_mask(x, y, op));
    prpl_word result;
    if (!word_shift(x, y, op, &result))
        return pv_word_failure(prpl_shift_message((int)width - 1), line);
    return pv_word_value(result);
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
