/* Freestanding C11 scalar math extensions for --profile embedded (zero libc calls). */
#ifndef NAN
#define NAN (0.0 / 0.0)
#endif

static int prpl_emb_signbit(double x) {
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    return (bits >> 63u) != 0u;
}
static double prpl_emb_copysign(double x, double y) {
    uint64_t bx = 0u, by = 0u;
    memcpy(&bx, &x, sizeof(bx));
    memcpy(&by, &y, sizeof(by));
    bx = (bx & UINT64_C(0x7FFFFFFFFFFFFFFF)) | (by & UINT64_C(0x8000000000000000));
    double out = 0.0;
    memcpy(&out, &bx, sizeof(out));
    return out;
}
static double prpl_emb_trunc(double x) {
    if (prpl_emb_isnan(x) || prpl_emb_isinf(x) || prpl_emb_fabs(x) >= 4503599627370496.0)
        return x;
    return x < 0.0 ? prpl_emb_ceil(x) : prpl_emb_floor(x);
}
static double prpl_emb_ldexp(double x, int exp) {
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x) || exp == 0)
        return x;
    while (exp > 1023) {
        x *= 0x1p+1023;
        exp -= 1023;
        if (prpl_emb_isinf(x))
            return x;
    }
    while (exp < -1022) {
        x *= 0x1p-1022;
        exp += 1022;
        if (x == 0.0)
            return x;
    }
    uint64_t bits = (uint64_t)(exp + 1023) << 52u;
    double scale = 0.0;
    memcpy(&scale, &bits, sizeof(scale));
    return x * scale;
}
static double prpl_emb_frexp(double x, int *exp) {
    if (!exp)
        return x;
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x)) {
        *exp = 0;
        return x;
    }
    int shift = 0;
    double ax = prpl_emb_fabs(x);
    if (ax < 0x1p-1022) {
        x *= 0x1p+54;
        shift = -54;
    }
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    int e = (int)((bits >> 52u) & 0x7FFu) - 1022;
    *exp = e + shift;
    bits = (bits & UINT64_C(0x800FFFFFFFFFFFFF)) | (UINT64_C(1022) << 52u);
    double out = 0.0;
    memcpy(&out, &bits, sizeof(out));
    return out;
}
static double prpl_emb_nextafter(double x, double y) {
    if (prpl_emb_isnan(x) || prpl_emb_isnan(y))
        return x + y;
    if (x == y)
        return y;
    uint64_t bx = 0u;
    memcpy(&bx, &x, sizeof(bx));
    if (x == 0.0) {
        bx = (y < 0.0 ? UINT64_C(0x8000000000000001) : UINT64_C(1));
    } else if ((x > 0.0) == (y > x)) {
        bx += 1u;
    } else {
        bx -= 1u;
    }
    double out = 0.0;
    memcpy(&out, &bx, sizeof(out));
    return out;
}
static double prpl_emb_cbrt(double x) {
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x))
        return x;
    double ax = prpl_emb_fabs(x);
    double g = prpl_emb_exp(prpl_emb_ln(ax) / 3.0);
    for (int i = 0; i < 6; ++i)
        g = (2.0 * g + ax / (g * g)) / 3.0;
    return x < 0.0 ? -g : g;
}
static double prpl_emb_hypot(double x, double y) {
    double ax = prpl_emb_fabs(x), ay = prpl_emb_fabs(y);
    if (prpl_emb_isinf(ax) || prpl_emb_isinf(ay))
        return 1.0 / 0.0;
    if (ax < ay) {
        double t = ax;
        ax = ay;
        ay = t;
    }
    if (ax == 0.0)
        return 0.0;
    double r = ay / ax;
    return ax * prpl_emb_sqrt(1.0 + r * r);
}
static double prpl_emb_fma(double x, double y, double z) { return x * y + z; }
static double prpl_emb_expm1(double x) {
    if (prpl_emb_fabs(x) < 1e-4)
        return x * (1.0 + x * (0.5 + x * (1.0 / 6.0 + x / 24.0)));
    return prpl_emb_exp(x) - 1.0;
}
static double prpl_emb_exp2(double x) { return prpl_emb_exp(x * 0.69314718055994530942); }
static double prpl_emb_log1p(double x) {
    if (prpl_emb_fabs(x) < 1e-4)
        return x * (1.0 - x * (0.5 - x * (1.0 / 3.0 - x * 0.25)));
    return prpl_emb_ln(1.0 + x);
}
static double prpl_emb_log2(double x) { return prpl_emb_ln(x) * 1.44269504088896340736; }
static double prpl_emb_log10(double x) { return prpl_emb_ln(x) * 0.43429448190325182765; }
static double prpl_emb_tan(double x) { return prpl_emb_sin(x) / prpl_emb_cos(x); }
static double prpl_emb_atan(double x) {
    if (prpl_emb_isnan(x))
        return x;
    int neg = x < 0.0;
    if (neg)
        x = -x;
    int inv = x > 1.0;
    if (inv)
        x = 1.0 / x;
    double y = x / (1.0 + prpl_emb_sqrt(1.0 + x * x));
    double y2 = y * y, term = y, sum = y;
    for (int i = 1; i < 16; ++i) {
        term *= -y2;
        sum += term / (double)(2 * i + 1);
    }
    double r = 2.0 * sum;
    if (inv)
        r = 1.57079632679489661923 - r;
    return neg ? -r : r;
}
static double prpl_emb_atan2(double y, double x) {
    const double pi = 3.14159265358979323846;
    if (prpl_emb_isnan(x) || prpl_emb_isnan(y))
        return NAN;
    if (x > 0.0)
        return prpl_emb_atan(y / x);
    if (x < 0.0)
        return y >= 0.0 ? prpl_emb_atan(y / x) + pi : prpl_emb_atan(y / x) - pi;
    if (y > 0.0)
        return pi * 0.5;
    if (y < 0.0)
        return -pi * 0.5;
    return 0.0;
}
static double prpl_emb_asin(double x) {
    if (x < -1.0 || x > 1.0 || prpl_emb_isnan(x))
        return NAN;
    return prpl_emb_atan2(x, prpl_emb_sqrt(1.0 - x * x));
}
static double prpl_emb_acos(double x) {
    if (x < -1.0 || x > 1.0 || prpl_emb_isnan(x))
        return NAN;
    return prpl_emb_atan2(prpl_emb_sqrt(1.0 - x * x), x);
}
static double prpl_emb_sinh(double x) { return 0.5 * (prpl_emb_exp(x) - prpl_emb_exp(-x)); }
static double prpl_emb_cosh(double x) { return 0.5 * (prpl_emb_exp(x) + prpl_emb_exp(-x)); }
static double prpl_emb_tanh(double x) {
    if (x > 20.0)
        return 1.0;
    if (x < -20.0)
        return -1.0;
    double e2 = prpl_emb_exp(2.0 * x);
    return (e2 - 1.0) / (e2 + 1.0);
}
static double prpl_emb_asinh(double x) {
    double ax = prpl_emb_fabs(x);
    double r = prpl_emb_ln(ax + prpl_emb_sqrt(ax * ax + 1.0));
    return x < 0.0 ? -r : r;
}
static double prpl_emb_acosh(double x) {
    if (x < 1.0)
        return NAN;
    return prpl_emb_ln(x + prpl_emb_sqrt(x * x - 1.0));
}
static double prpl_emb_atanh(double x) {
    if (x <= -1.0 || x >= 1.0)
        return x == 1.0 ? (1.0 / 0.0) : (x == -1.0 ? (-1.0 / 0.0) : NAN);
    return 0.5 * prpl_emb_ln((1.0 + x) / (1.0 - x));
}
static double prpl_emb_erf(double x) {
    double ax = prpl_emb_fabs(x);
    double t = 1.0 / (1.0 + 0.3275911 * ax);
    double poly =
        t * (0.254829592 +
             t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    double r = 1.0 - poly * prpl_emb_exp(-ax * ax);
    return x < 0.0 ? -r : r;
}
static double prpl_emb_erfc(double x) { return 1.0 - prpl_emb_erf(x); }
static double prpl_emb_lgamma(double x) {
    static const double c[7] = {0.99999999999980993, 676.5203681218851,   -1259.1392167224028,
                                771.32342877765313,  -176.61502916214059, 12.507343278686905,
                                -0.13857109526572012};
    if (x <= 0.0 && x == prpl_emb_floor(x))
        return 1.0 / 0.0;
    double z = x - 1.0;
    double acc = c[0];
    for (int i = 1; i < 7; ++i)
        acc += c[i] / (z + (double)i);
    double t = z + 5.5;
    return 0.91893853320467274 + (z + 0.5) * prpl_emb_ln(t) - t + prpl_emb_ln(acc);
}
static double prpl_emb_tgamma(double x) {
    if (x < 0.5) {
        const double pi = 3.14159265358979323846;
        return pi / (prpl_emb_sin(pi * x) * prpl_emb_exp(prpl_emb_lgamma(1.0 - x)));
    }
    return prpl_emb_exp(prpl_emb_lgamma(x));
}

static float prpl_emb_copysignf(float x, float y) { return (float)prpl_emb_copysign(x, y); }
static float prpl_emb_floorf(float x) { return (float)prpl_emb_floor(x); }
static float prpl_emb_ceilf(float x) { return (float)prpl_emb_ceil(x); }
static float prpl_emb_truncf(float x) { return (float)prpl_emb_trunc(x); }
static float prpl_emb_sqrtf(float x) { return (float)prpl_emb_sqrt(x); }
static float prpl_emb_cbrtf(float x) { return (float)prpl_emb_cbrt(x); }
static float prpl_emb_hypotf(float x, float y) { return (float)prpl_emb_hypot(x, y); }
static float prpl_emb_fmaf(float x, float y, float z) { return x * y + z; }
static float prpl_emb_powf(float a, float b) { return (float)prpl_emb_pow(a, b); }
static float prpl_emb_expf(float x) { return (float)prpl_emb_exp(x); }
static float prpl_emb_expm1f(float x) { return (float)prpl_emb_expm1(x); }
static float prpl_emb_exp2f(float x) { return (float)prpl_emb_exp2(x); }
static float prpl_emb_logf(float x) { return (float)prpl_emb_ln(x); }
static float prpl_emb_log1pf(float x) { return (float)prpl_emb_log1p(x); }
static float prpl_emb_log2f(float x) { return (float)prpl_emb_log2(x); }
static float prpl_emb_log10f(float x) { return (float)prpl_emb_log10(x); }
static float prpl_emb_sinf(float x) { return (float)prpl_emb_sin(x); }
static float prpl_emb_cosf(float x) { return (float)prpl_emb_cos(x); }
static float prpl_emb_tanf(float x) { return (float)prpl_emb_tan(x); }
static float prpl_emb_asinf(float x) { return (float)prpl_emb_asin(x); }
static float prpl_emb_acosf(float x) { return (float)prpl_emb_acos(x); }
static float prpl_emb_atanf(float x) { return (float)prpl_emb_atan(x); }
static float prpl_emb_atan2f(float y, float x) { return (float)prpl_emb_atan2(y, x); }
static float prpl_emb_sinhf(float x) { return (float)prpl_emb_sinh(x); }
static float prpl_emb_coshf(float x) { return (float)prpl_emb_cosh(x); }
static float prpl_emb_tanhf(float x) { return (float)prpl_emb_tanh(x); }
static float prpl_emb_asinhf(float x) { return (float)prpl_emb_asinh(x); }
static float prpl_emb_acoshf(float x) { return (float)prpl_emb_acosh(x); }
static float prpl_emb_atanhf(float x) { return (float)prpl_emb_atanh(x); }
static float prpl_emb_erff(float x) { return (float)prpl_emb_erf(x); }
static float prpl_emb_erfcf(float x) { return (float)prpl_emb_erfc(x); }
static float prpl_emb_tgammaf(float x) { return (float)prpl_emb_tgamma(x); }
static float prpl_emb_lgammaf(float x) { return (float)prpl_emb_lgamma(x); }
static float prpl_emb_nextafterf(float x, float y) { return (float)prpl_emb_nextafter(x, y); }
static float prpl_emb_ldexpf(float x, int e) { return (float)prpl_emb_ldexp(x, e); }
static float prpl_emb_frexpf(float x, int *e) { return (float)prpl_emb_frexp(x, e); }

#define signbit prpl_emb_signbit
#define copysign prpl_emb_copysign
#define trunc prpl_emb_trunc
#define ldexp prpl_emb_ldexp
#define frexp prpl_emb_frexp
#define nextafter prpl_emb_nextafter
#define cbrt prpl_emb_cbrt
#define hypot prpl_emb_hypot
#define fma prpl_emb_fma
#define exp prpl_emb_exp
#define expm1 prpl_emb_expm1
#define exp2 prpl_emb_exp2
#define log prpl_emb_ln
#define log1p prpl_emb_log1p
#define log2 prpl_emb_log2
#define log10 prpl_emb_log10
#define tan prpl_emb_tan
#define asin prpl_emb_asin
#define acos prpl_emb_acos
#define atan prpl_emb_atan
#define atan2 prpl_emb_atan2
#define sinh prpl_emb_sinh
#define cosh prpl_emb_cosh
#define tanh prpl_emb_tanh
#define asinh prpl_emb_asinh
#define acosh prpl_emb_acosh
#define atanh prpl_emb_atanh
#define erf prpl_emb_erf
#define erfc prpl_emb_erfc
#define tgamma prpl_emb_tgamma
#define lgamma prpl_emb_lgamma
#define copysignf prpl_emb_copysignf
#define floorf prpl_emb_floorf
#define ceilf prpl_emb_ceilf
#define truncf prpl_emb_truncf
#define sqrtf prpl_emb_sqrtf
#define cbrtf prpl_emb_cbrtf
#define hypotf prpl_emb_hypotf
#define fmaf prpl_emb_fmaf
#define powf prpl_emb_powf
#define expf prpl_emb_expf
#define expm1f prpl_emb_expm1f
#define exp2f prpl_emb_exp2f
#define logf prpl_emb_logf
#define log1pf prpl_emb_log1pf
#define log2f prpl_emb_log2f
#define log10f prpl_emb_log10f
#define sinf prpl_emb_sinf
#define cosf prpl_emb_cosf
#define tanf prpl_emb_tanf
#define asinf prpl_emb_asinf
#define acosf prpl_emb_acosf
#define atanf prpl_emb_atanf
#define atan2f prpl_emb_atan2f
#define sinhf prpl_emb_sinhf
#define coshf prpl_emb_coshf
#define tanhf prpl_emb_tanhf
#define asinhf prpl_emb_asinhf
#define acoshf prpl_emb_acoshf
#define atanhf prpl_emb_atanhf
#define erff prpl_emb_erff
#define erfcf prpl_emb_erfcf
#define tgammaf prpl_emb_tgammaf
#define lgammaf prpl_emb_lgammaf
#define nextafterf prpl_emb_nextafterf
#define ldexpf prpl_emb_ldexpf
#define frexpf prpl_emb_frexpf
