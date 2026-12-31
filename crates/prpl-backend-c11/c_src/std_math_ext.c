/* Extended IEEE-754 std/math constants and scalar utilities (C11, Task 18.7). */
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)

#define PRPL_MATH_PI 3.14159265358979323846
#define PRPL_MATH_TAU 6.28318530717958647692
#define PRPL_MATH_E 2.71828182845904523536
#define PRPL_MATH_LN2 0.69314718055994530942
#define PRPL_MATH_LN10 2.30258509299404568402
#define PRPL_MATH_SQRT2 1.41421356237309504880
#define PRPL_MATH_EPSILON 2.22044604925031308085e-16

static double prpl_math_round(double x) { return round(x); }

static double prpl_math_fract(double x) {
    if (isnan(x)) {
        return NAN;
    }
    if (isinf(x)) {
        return copysign(0.0, x);
    }
    return x - trunc(x);
}

static double prpl_math_sign(double x) {
    if (isnan(x) || x == 0.0) {
        return x;
    }
    return x > 0.0 ? 1.0 : -1.0;
}

static double prpl_math_clamp(double x, double lo, double hi) {
    if (isnan(x) || isnan(lo) || isnan(hi) || lo > hi) {
        return NAN;
    }
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double prpl_math_lerp(double a, double b, double t) {
    if (isnan(a) || isnan(b) || isnan(t)) {
        return NAN;
    }
    if (t == 0.0) {
        return a;
    }
    if (t == 1.0) {
        return b;
    }
    return fma(t, b - a, a);
}

static double prpl_math_fmod(double x, double y) { return fmod(x, y); }

static uint64_t prpl_abs_u64(int64_t v) {
    return v < 0 ? (uint64_t)(-(v + 1)) + 1ULL : (uint64_t)v;
}

static int64_t prpl_math_gcd(int64_t a, int64_t b) {
    uint64_t x = prpl_abs_u64(a);
    uint64_t y = prpl_abs_u64(b);
    while (y != 0) {
        uint64_t r = x % y;
        x = y;
        y = r;
    }
    return x > (uint64_t)INT64_MAX ? INT64_MAX : (int64_t)x;
}

static int64_t prpl_math_lcm(int64_t a, int64_t b) {
    if (a == 0 || b == 0) {
        return 0;
    }
    uint64_t g = prpl_abs_u64(prpl_math_gcd(a, b));
    uint64_t ua = prpl_abs_u64(a) / g;
    uint64_t ub = prpl_abs_u64(b);
    if (ub != 0 && ua > (uint64_t)INT64_MAX / ub) {
        return INT64_MAX;
    }
    return (int64_t)(ua * ub);
}

static double prpl_math_to_radians(double deg) { return deg * (PRPL_MATH_PI / 180.0); }
static double prpl_math_to_degrees(double rad) { return rad * (180.0 / PRPL_MATH_PI); }
static bool prpl_math_is_nan(double x) { return isnan(x) != 0; }
static bool prpl_math_is_inf(double x) { return isinf(x) != 0; }
static bool prpl_math_is_finite(double x) { return isfinite(x) != 0; }

static double prpl_math_min(double a, double b) {
    if (isnan(a) || isnan(b)) {
        return NAN;
    }
    if (a == 0.0 && b == 0.0) {
        return signbit(a) ? a : b;
    }
    return a < b ? a : b;
}

static double prpl_math_max(double a, double b) {
    if (isnan(a) || isnan(b)) {
        return NAN;
    }
    if (a == 0.0 && b == 0.0) {
        return signbit(a) ? b : a;
    }
    return a > b ? a : b;
}

static double prpl_math_powi(double base, int64_t exp) {
    if (exp == 0) {
        return 1.0;
    }
    uint64_t e = prpl_abs_u64(exp);
    double acc = 1.0;
    double b = base;
    while (e > 0) {
        if ((e & 1ULL) != 0) {
            acc *= b;
        }
        e >>= 1;
        if (e > 0) {
            b *= b;
        }
    }
    return exp < 0 ? 1.0 / acc : acc;
}

static double pv_math_ext_f64(int argc, const prpl_val_t *argv, int idx) {
    if (idx >= argc) {
        return 0.0;
    }
    return pv_as_quantity(argv[idx]).val;
}

static int64_t pv_math_ext_i64(int argc, const prpl_val_t *argv, int idx) {
    if (idx >= argc) {
        return 0;
    }
    return argv[idx].tag == PV_INT ? argv[idx].as.i : (int64_t)pv_as_quantity(argv[idx]).val;
}

static prpl_val_t pv_std_math_ext_pred(const char *method, double a, int argc,
                                       const prpl_val_t *argv) {
    if (strcmp(method, "gcd") == 0) {
        return pv_int(
            prpl_math_gcd(pv_math_ext_i64(argc, argv, 0), pv_math_ext_i64(argc, argv, 1)));
    }
    if (strcmp(method, "lcm") == 0) {
        return pv_int(
            prpl_math_lcm(pv_math_ext_i64(argc, argv, 0), pv_math_ext_i64(argc, argv, 1)));
    }
    if (strcmp(method, "to_radians") == 0) {
        return pv_float(prpl_math_to_radians(a));
    }
    if (strcmp(method, "to_degrees") == 0) {
        return pv_float(prpl_math_to_degrees(a));
    }
    if (strcmp(method, "is_nan") == 0) {
        return pv_bool(prpl_math_is_nan(a));
    }
    if (strcmp(method, "is_inf") == 0) {
        return pv_bool(prpl_math_is_inf(a));
    }
    if (strcmp(method, "is_finite") == 0) {
        return pv_bool(prpl_math_is_finite(a));
    }
    return pv_null();
}

static prpl_val_t pv_std_math_ext(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "pi") == 0) {
        return pv_float(PRPL_MATH_PI);
    }
    if (strcmp(method, "tau") == 0) {
        return pv_float(PRPL_MATH_TAU);
    }
    if (strcmp(method, "e") == 0) {
        return pv_float(PRPL_MATH_E);
    }
    double a = pv_math_ext_f64(argc, argv, 0);
    double b = pv_math_ext_f64(argc, argv, 1);
    double c = pv_math_ext_f64(argc, argv, 2);
    if (strcmp(method, "round") == 0) {
        return pv_float(prpl_math_round(a));
    }
    if (strcmp(method, "fract") == 0) {
        return pv_float(prpl_math_fract(a));
    }
    if (strcmp(method, "sign") == 0) {
        return pv_float(prpl_math_sign(a));
    }
    if (strcmp(method, "clamp") == 0) {
        return pv_float(prpl_math_clamp(a, b, c));
    }
    if (strcmp(method, "lerp") == 0) {
        return pv_float(prpl_math_lerp(a, b, c));
    }
    if (strcmp(method, "fmod") == 0) {
        return pv_float(prpl_math_fmod(a, b));
    }
    if (strcmp(method, "min") == 0) {
        return pv_float(prpl_math_min(a, b));
    }
    if (strcmp(method, "max") == 0) {
        return pv_float(prpl_math_max(a, b));
    }
    if (strcmp(method, "ln") == 0) {
        return pv_float(log(a));
    }
    if (strcmp(method, "powi") == 0) {
        return pv_float(prpl_math_powi(a, pv_math_ext_i64(argc, argv, 1)));
    }
    return pv_std_math_ext_pred(method, a, argc, argv);
}
#endif
