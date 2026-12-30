/* Helpers for the scalar calls that need more than a C math function. */
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
#include <float.h>

/* The Linux musl double approximation loses more than two ULP near the
 * first poles. Round once from extended precision on supported x86 hosts. */
static double pv_math_gamma(double x) {
#if defined(__linux__) && defined(__x86_64__) && LDBL_MANT_DIG > DBL_MANT_DIG
    return (double)tgammal((long double)x);
#else
    return tgamma(x);
#endif
}
#endif

static bool pv_math_operand(prpl_val_t item, bool angle) {
    if (item.tag == PV_INT || item.tag == PV_FLOAT)
        return true;
    if (item.tag != PV_QTY)
        return false;
    prpl_qty_t q = item.as.qty;
    return !q.m && !q.s && !q.kg && !q.a && (!q.rad || (angle && q.rad == 1));
}

static void pv_math_check(int argc, const prpl_val_t *args, int arity, bool scale, bool angle,
                          int line) {
    if (argc != arity)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_MATH_OPERAND, line);
    for (int i = 0; i < argc; i++) {
        bool valid = scale && i == 1 ? args[i].tag == PV_INT : pv_math_operand(args[i], angle);
        if (!valid)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_MATH_OPERAND, line);
    }
}

#if defined(PRPL_EMBEDDED_NO_STD)
static double prpl_chip_abs(double x) {
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    bits &= UINT64_C(0x7FFFFFFFFFFFFFFF);
    double out = 0.0;
    memcpy(&out, &bits, sizeof(out));
    return out;
}

static double prpl_chip_round(double x) {
    if (x == 0.0 || isnan(x) || isinf(x) || prpl_chip_abs(x) >= 4503599627370496.0)
        return x;
    return x > 0.0 ? floor(x + 0.5) : ceil(x - 0.5);
}

static double prpl_chip_sqrt(double x) {
    if (x <= 0.0)
        return x == 0.0 ? x : (0.0 / 0.0);
    if (isnan(x) || isinf(x))
        return x;
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    int exponent = (int)((bits >> 52u) & 0x7FFu) - 1023;
    int half = exponent >= 0 ? (exponent / 2) : ((exponent - 1) / 2);
    uint64_t guess_bits = ((uint64_t)(half + 1023) << 52u) | (bits & UINT64_C(0x000FFFFFFFFFFFFF));
    double g = 0.0;
    memcpy(&g, &guess_bits, sizeof(g));
    if (g <= 0.0)
        g = 1.0;
    for (int i = 0; i < 8; ++i)
        g = 0.5 * (g + x / g);
    return g;
}

static double prpl_chip_ldexp2(double y, int k) {
    if (k < -1022) {
        y *= 0x1p-512;
        k += 512;
    }
    if (k < -1022)
        return 0.0;
    if (k > 1023)
        return 1.0 / 0.0;
    uint64_t scale_bits = (uint64_t)(k + 1023) << 52u;
    double scale = 0.0;
    memcpy(&scale, &scale_bits, sizeof(scale));
    return y * scale;
}

static double prpl_chip_exp(double x) {
    if (isnan(x))
        return x;
    if (x > 709.782712893384)
        return 1.0 / 0.0;
    if (x < -745.1332191019412)
        return 0.0;
    const double inv_ln2 = 1.44269504088896340736;
    const double ln2_hi = 0.69314718036912381649;
    const double ln2_lo = 1.90821492927058770002e-10;
    double kf = prpl_chip_round(x * inv_ln2);
    int k = (int)kf;
    double r = (x - kf * ln2_hi) - kf * ln2_lo;
    static const double coeffs[13] = {1.0 / 6227020800.0,
                                      1.0 / 479001600.0,
                                      1.0 / 39916800.0,
                                      1.0 / 3628800.0,
                                      1.0 / 362880.0,
                                      1.0 / 40320.0,
                                      1.0 / 5040.0,
                                      1.0 / 720.0,
                                      1.0 / 120.0,
                                      1.0 / 24.0,
                                      1.0 / 6.0,
                                      0.5,
                                      1.0};
    double poly = coeffs[0];
    for (int i = 1; i < 13; ++i)
        poly = poly * r + coeffs[i];
    return prpl_chip_ldexp2(poly * r + 1.0, k);
}

#undef fabs
#define fabs prpl_chip_abs
#undef sqrt
#define sqrt prpl_chip_sqrt
#undef round
#define round prpl_chip_round
#undef exp
#define exp prpl_chip_exp

static prpl_val_t pv_std_math_ext(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "round") == 0) {
        double x = argc > 0 ? pv_as_quantity(argv[0]).val : 0.0;
        return pv_float(prpl_chip_round(x));
    }
    return pv_null();
}
#endif

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static double pv_math_even(double x) {
    if (!isfinite(x))
        return x;
    double integer = trunc(x), fraction = fabs(x - integer);
    if (fraction > 0.5 || (fraction == 0.5 && fmod(fabs(integer), 2.0) != 0.0))
        return integer + copysign(1.0, x);
    return integer;
}

static int pv_math_exponent(int64_t x) {
    if (x > INT32_MAX)
        return INT32_MAX;
    if (x < INT32_MIN)
        return INT32_MIN;
    return (int)x;
}

static prpl_val_t pv_math_split(double x, bool single) {
    int exponent = 0;
    double fraction = single ? (double)frexpf((float)x, &exponent) : frexp(x, &exponent);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "fraction", pv_float(fraction));
    pv_rec_set_mut(result.as.rec, "exponent", pv_int(isfinite(fraction) ? exponent : 0));
    return result;
}
#endif
