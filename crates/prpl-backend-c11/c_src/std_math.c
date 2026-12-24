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

#if !defined(PRPL_EMBEDDED_NO_STD)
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
