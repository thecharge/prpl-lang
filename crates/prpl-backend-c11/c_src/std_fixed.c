/* Deterministic Q16.16 fixed-point arithmetic and relu_norm_q16 (std/fixed). */

#define PRPL_Q16_ONE INT64_C(65536)

static int64_t prpl_fixed_from_int(int64_t n) {
    int64_t out = 0;
    if (__builtin_mul_overflow(n, PRPL_Q16_ONE, &out))
        return n < 0 ? INT64_MIN : INT64_MAX;
    return out;
}

static int64_t prpl_fixed_from_float(double x) {
    if (isnan(x))
        return 0;
    double scaled = round(x * 65536.0);
    if (scaled >= (double)INT64_MAX)
        return INT64_MAX;
    if (scaled <= (double)INT64_MIN)
        return INT64_MIN;
    return (int64_t)scaled;
}

static int64_t prpl_fixed_to_int(int64_t q) {
    int64_t div = q / PRPL_Q16_ONE;
    int64_t rem = q % PRPL_Q16_ONE;
    return (rem < 0) ? (div - 1) : div;
}

static int64_t prpl_fixed_add(int64_t a, int64_t b) {
    int64_t out = 0;
    if (__builtin_add_overflow(a, b, &out))
        return b > 0 ? INT64_MAX : INT64_MIN;
    return out;
}

static int64_t prpl_fixed_sub(int64_t a, int64_t b) {
    int64_t out = 0;
    if (__builtin_sub_overflow(a, b, &out))
        return b < 0 ? INT64_MAX : INT64_MIN;
    return out;
}

/* Portable 64x64 -> 128 unsigned multiply without __int128. */
static void prpl_u64_mul_wide(uint64_t a, uint64_t b, uint64_t *hi, uint64_t *lo) {
    uint64_t a0 = (uint32_t)a, a1 = a >> 32;
    uint64_t b0 = (uint32_t)b, b1 = b >> 32;
    uint64_t p00 = a0 * b0, p01 = a0 * b1, p10 = a1 * b0, p11 = a1 * b1;
    uint64_t mid = (p00 >> 32) + (uint32_t)p01 + (uint32_t)p10;
    *hi = p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32);
    *lo = (mid << 32) | (uint32_t)p00;
}

static int64_t prpl_fixed_mul(int64_t a, int64_t b) {
    bool neg = (a < 0) != (b < 0);
    uint64_t ua = a < 0 ? (uint64_t)(-(a + 1)) + 1ULL : (uint64_t)a;
    uint64_t ub = b < 0 ? (uint64_t)(-(b + 1)) + 1ULL : (uint64_t)b;
    uint64_t hi = 0, lo = 0;
    prpl_u64_mul_wide(ua, ub, &hi, &lo);
    if (neg) {
        lo = ~lo + 1ULL;
        hi = ~hi + (lo == 0ULL ? 1ULL : 0ULL);
    }
    int64_t shi = (int64_t)hi;
    if (shi > INT64_C(0x7fff))
        return INT64_MAX;
    if (shi < -INT64_C(0x8000))
        return INT64_MIN;
    return (int64_t)((hi << 48) | (lo >> 16));
}

static int64_t prpl_fixed_div(int64_t a, int64_t b) {
    if (b == 0)
        return 0;
    if (a == 0)
        return 0;
    int64_t num = 0;
    if (!__builtin_mul_overflow(a, PRPL_Q16_ONE, &num)) {
        if (num == INT64_MIN && b == -1)
            return INT64_MAX;
        return num / b;
    }
    double q = ((double)a * 65536.0) / (double)b;
    if (q >= (double)INT64_MAX)
        return INT64_MAX;
    if (q <= (double)INT64_MIN)
        return INT64_MIN;
    return (int64_t)q;
}

static prpl_val_t prpl_fixed_relu_norm_q16(prpl_val_t list_val) {
    prpl_val_t out = pv_list_new();
    if (list_val.tag != PV_LIST || !list_val.as.list)
        return out;
    const prpl_vlist_t *xs = list_val.as.list;
    uint64_t sum = 0;
    for (int64_t i = 0; i < xs->len; ++i) {
        prpl_val_t v = pv_at(xs, i);
        int64_t x = v.tag == PV_INT ? v.as.i : (int64_t)pv_as_quantity(v).val;
        if (x > 0)
            sum += (uint64_t)x;
    }
    for (int64_t i = 0; i < xs->len; ++i) {
        prpl_val_t v = pv_at(xs, i);
        int64_t x = v.tag == PV_INT ? v.as.i : (int64_t)pv_as_quantity(v).val;
        if (sum == 0 || x <= 0) {
            pv_list_push_mut(out.as.list, pv_int(0));
        } else {
            uint64_t ux = (uint64_t)x;
            uint64_t scaled = (ux <= UINT64_MAX / 65536ULL)
                                  ? ((ux * 65536ULL) / sum)
                                  : (uint64_t)(((double)ux * 65536.0) / (double)sum);
            pv_list_push_mut(out.as.list,
                             pv_int(scaled > (uint64_t)INT64_MAX ? INT64_MAX : (int64_t)scaled));
        }
    }
    return out;
}

static prpl_val_t pv_std_fixed_arith(const char *method, int64_t a, int64_t b, int64_t c,
                                     bool *handled) {
    *handled = true;
    if (strcmp(method, "add") == 0)
        return pv_int(prpl_fixed_add(a, b));
    if (strcmp(method, "sub") == 0)
        return pv_int(prpl_fixed_sub(a, b));
    if (strcmp(method, "mul") == 0)
        return pv_int(prpl_fixed_mul(a, b));
    if (strcmp(method, "div") == 0)
        return pv_int(prpl_fixed_div(a, b));
    if (strcmp(method, "clamp") == 0)
        return pv_int(a < b ? b : (a > c ? c : a));
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_fixed(const char *method, int argc, const prpl_val_t *argv) {
    int64_t a = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    int64_t b = (argc >= 2 && argv[1].tag == PV_INT) ? argv[1].as.i : 0;
    int64_t c = (argc >= 3 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
    bool handled = false;
    prpl_val_t ar = pv_std_fixed_arith(method, a, b, c, &handled);
    if (handled)
        return ar;
    if (strcmp(method, "from_int") == 0)
        return pv_int(prpl_fixed_from_int(a));
    if (strcmp(method, "from_float") == 0)
        return pv_int(prpl_fixed_from_float(argc >= 1 ? pv_as_quantity(argv[0]).val : 0.0));
    if (strcmp(method, "to_int") == 0)
        return pv_int(prpl_fixed_to_int(a));
    if (strcmp(method, "to_float") == 0)
        return pv_float((double)a / 65536.0);
    if (strcmp(method, "relu_norm_q16") == 0 && argc >= 1)
        return prpl_fixed_relu_norm_q16(argv[0]);
    return pv_null();
}
