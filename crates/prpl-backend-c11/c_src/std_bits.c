// The standard library masks counts, including rotations by zero.
static int64_t prpl_bits_popcount(uint64_t bits) {
#if (defined(__GNUC__) || defined(__clang__)) && !defined(PRPL_BITS_FORCE_SWAR)
    return (int64_t)__builtin_popcountll((unsigned long long)bits);
#else
    bits -= (bits >> 1) & UINT64_C(0x5555555555555555);
    bits = (bits & UINT64_C(0x3333333333333333)) + ((bits >> 2) & UINT64_C(0x3333333333333333));
    bits = (bits + (bits >> 4)) & UINT64_C(0x0f0f0f0f0f0f0f0f);
    return (int64_t)((bits * UINT64_C(0x0101010101010101)) >> 56);
#endif
}

static int64_t prpl_bits_clz(uint64_t bits) {
    if (bits == 0)
        return 64;
#if (defined(__GNUC__) || defined(__clang__)) && !defined(PRPL_BITS_FORCE_SWAR)
    return (int64_t)__builtin_clzll((unsigned long long)bits);
#else
    int64_t n = 0;
    if ((bits & UINT64_C(0xffffffff00000000)) == 0) {
        n += 32;
        bits <<= 32;
    }
    if ((bits & UINT64_C(0xffff000000000000)) == 0) {
        n += 16;
        bits <<= 16;
    }
    if ((bits & UINT64_C(0xff00000000000000)) == 0) {
        n += 8;
        bits <<= 8;
    }
    if ((bits & UINT64_C(0xf000000000000000)) == 0) {
        n += 4;
        bits <<= 4;
    }
    if ((bits & UINT64_C(0xc000000000000000)) == 0) {
        n += 2;
        bits <<= 2;
    }
    if ((bits & UINT64_C(0x8000000000000000)) == 0)
        n += 1;
    return n;
#endif
}

static int64_t prpl_bits_ctz(uint64_t bits) {
    if (bits == 0)
        return 64;
#if (defined(__GNUC__) || defined(__clang__)) && !defined(PRPL_BITS_FORCE_SWAR)
    return (int64_t)__builtin_ctzll((unsigned long long)bits);
#else
    int64_t n = 0;
    if ((bits & UINT64_C(0x00000000ffffffff)) == 0) {
        n += 32;
        bits >>= 32;
    }
    if ((bits & UINT64_C(0x000000000000ffff)) == 0) {
        n += 16;
        bits >>= 16;
    }
    if ((bits & UINT64_C(0x00000000000000ff)) == 0) {
        n += 8;
        bits >>= 8;
    }
    if ((bits & UINT64_C(0x000000000000000f)) == 0) {
        n += 4;
        bits >>= 4;
    }
    if ((bits & UINT64_C(0x0000000000000003)) == 0) {
        n += 2;
        bits >>= 2;
    }
    if ((bits & UINT64_C(0x0000000000000001)) == 0)
        n += 1;
    return n;
#endif
}

static prpl_val_t pv_bit_count(const char *method, uint64_t bits) {
    if (strcmp(method, "popcount") == 0)
        return pv_int(prpl_bits_popcount(bits));
    if (strcmp(method, "clz") == 0)
        return pv_int(prpl_bits_clz(bits));
    return pv_int(prpl_bits_ctz(bits));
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
