// The standard library masks counts, including rotations by zero.
static prpl_val_t pv_bit_count(const char *method, uint64_t bits) {
    int64_t count = 0;
    if (strcmp(method, "popcount") == 0) {
        while (bits != 0) {
            bits &= bits - 1;
            ++count;
        }
    } else {
        bool leading = strcmp(method, "clz") == 0;
        uint64_t mask = leading ? ((uint64_t)1 << 63) : 1;
        while (mask != 0 && (bits & mask) == 0) {
            mask = leading ? mask >> 1 : mask << 1;
            ++count;
        }
    }
    return pv_int(count);
}

static prpl_val_t pv_carry_result(bool add, uint64_t a, uint64_t b, int argc,
                                  const prpl_val_t *argv) {
    uint64_t value = add ? a + b : a - b;
    bool flag = add ? value < a : a < b;
    prpl_val_t out = pv_rec_new();
    if (add && argc >= 3) {
        // Preserve the existing three-input limb operation.
        uint64_t sum = value + (uint64_t)argv[2].as.i;
        pv_rec_set_mut(out.as.rec, "sum", pv_int(prpl_pattern(sum)));
        pv_rec_set_mut(out.as.rec, "carry", pv_int(flag + (sum < value)));
    } else {
        pv_rec_set_mut(out.as.rec, "value", pv_int(prpl_pattern(value)));
        pv_rec_set_mut(out.as.rec, add ? "carry" : "borrow", pv_bool(flag));
    }
    return out;
}

static prpl_val_t pv_bit_binary(const char *method, uint64_t a, uint64_t b) {
    uint64_t n = b & 63U, other = (64U - n) & 63U;
    if (strcmp(method, "and") == 0)
        return pv_int(prpl_pattern(a & b));
    if (strcmp(method, "or") == 0)
        return pv_int(prpl_pattern(a | b));
    if (strcmp(method, "xor") == 0)
        return pv_int(prpl_pattern(a ^ b));
    if (strcmp(method, "shl") == 0)
        return pv_int(prpl_pattern(a << n));
    if (strcmp(method, "shr") == 0)
        return pv_int(prpl_pattern(a >> n));
    if (strcmp(method, "rotl") == 0)
        return pv_int(prpl_pattern((a << n) | (a >> other)));
    if (strcmp(method, "rotr") == 0)
        return pv_int(prpl_pattern((a >> n) | (a << other)));
    if (strcmp(method, "wrap_add") == 0)
        return pv_int(prpl_pattern(a + b));
    if (strcmp(method, "wrap_sub") == 0)
        return pv_int(prpl_pattern(a - b));
    if (strcmp(method, "wrap_mul") == 0)
        return pv_int(prpl_pattern(a * b));
    return pv_null();
}

static prpl_val_t pv_std_bits(const char *method, int argc, const prpl_val_t *argv) {
    if (argc < 1)
        return pv_null();
    uint64_t a = (uint64_t)argv[0].as.i;
    if (strcmp(method, "not") == 0)
        return pv_int(prpl_pattern(~a));
    if (strcmp(method, "popcount") == 0 || strcmp(method, "clz") == 0 || strcmp(method, "ctz") == 0)
        return pv_bit_count(method, a);
    if (argc < 2)
        return pv_null();
    uint64_t b = (uint64_t)argv[1].as.i;
    if (strcmp(method, "add_carry") == 0 || strcmp(method, "sub_borrow") == 0)
        return pv_carry_result(strcmp(method, "add_carry") == 0, a, b, argc, argv);
    return pv_bit_binary(method, a, b);
}
