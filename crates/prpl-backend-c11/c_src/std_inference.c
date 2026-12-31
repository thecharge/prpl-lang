#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
#include <float.h>
typedef struct {
    double *data, mean, squares, n;
    int exponent;
} pv_sample;

typedef struct {
    double statistic, df, probability, slope, intercept, stderr_slope, stderr_intercept;
    int iterations;
} pv_estimate;

static double pv_sample_finite(double x, int line) {
    if (!isfinite(x))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SAMPLE_RANGE, line);
    return x;
}

static double pv_sample_denominator(double x) { return fabs(x) < 1e-290 ? copysign(1e-290, x) : x; }

static double pv_sample_fraction(double a, double b, double x, int *iterations, int line) {
    double upper = 1.0, lower = 1.0 / pv_sample_denominator(1.0 - (a + b) * x / (a + 1.0));
    double value = lower;
    for (int step = 1; step <= 256; ++step) {
        double index = (double)step, twice = 2.0 * index;
        double terms[2] = {index * (b - index) * x / ((a + twice - 1.0) * (a + twice)),
                           -(a + index) * (a + b + index) * x / ((a + twice) * (a + twice + 1.0))};
        double delta = 0.0;
        for (int i = 0; i < 2; ++i) {
            lower = 1.0 / pv_sample_denominator(1.0 + terms[i] * lower);
            upper = pv_sample_denominator(1.0 + terms[i] / upper);
            delta = upper * lower;
            value *= delta;
        }
        if (fabs(delta - 1.0) <= 8.0 * DBL_EPSILON) {
            *iterations = step;
            return value;
        }
    }
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_SAMPLE_CONVERGENCE, line);
    return 0.0;
}

static double pv_sample_log_ratio(double a) {
    double shift = 0.0;
    while (a < 64.0) {
        shift += log1p(-0.5 / (a + 0.5));
        a += 1.0;
    }
    double inverse = 1.0 / a, square = inverse * inverse;
    return shift + 0.5 * log(a) +
           inverse * (-0.125 +
                      square * (1.0 / 192.0 + square * (-1.0 / 640.0 + square * 17.0 / 14336.0)));
}

static double pv_sample_probability(double df, double x, double complement, int *iterations,
                                    int line) {
    if (x <= 0.0)
        return 0.0;
    if (complement <= 0.0)
        return 1.0;
    double shape = df * 0.5;
    double log_x = x < 0.5 ? log(x) : log1p(-complement);
    double scale = exp(pv_sample_log_ratio(shape) - 0.5 * log(0x1.921fb54442d18p1) + shape * log_x +
                       0.5 * log(complement));
    double probability;
    if (x < (shape + 1.0) / (shape + 2.5))
        probability = scale * pv_sample_fraction(shape, 0.5, x, iterations, line) / shape;
    else
        probability =
            1.0 - scale * pv_sample_fraction(0.5, shape, complement, iterations, line) / 0.5;
    return fmin(1.0, fmax(0.0, pv_sample_finite(probability, line)));
}

static double pv_sample_sum(const double *x, const double *y, double origin, int64_t n) {
    double total = 0.0, correction = 0.0;
    for (int64_t i = 0; i < n; ++i) {
        double value = y ? x[i] * y[i] : x[i] - origin;
        double next = total + value;
        correction += fabs(total) >= fabs(value) ? (total - next) + value : (value - next) + total;
        total = next;
    }
    return total + correction;
}

static pv_sample pv_sample_center(double *x, int64_t n) {
    double largest = 0.0;
    for (int64_t i = 0; i < n; ++i)
        largest = fmax(largest, fabs(x[i]));
    int exponent = -1074;
    if (largest > 0.0)
        frexp(largest, &exponent);
    for (int64_t i = 0; i < n; ++i)
        x[i] = ldexp(x[i], -exponent);
    double origin = x[0], offset = pv_sample_sum(x, NULL, origin, n) / (double)n;
    double mean = pv_sample_sum(x, NULL, 0.0, n) / (double)n;
    for (int64_t i = 0; i < n; ++i)
        x[i] = (x[i] - origin) - offset;
    return (pv_sample){x, mean, pv_sample_sum(x, x, 0.0, n), (double)n, exponent};
}

static prpl_val_t pv_sample_zscore(prpl_val_t input, int64_t n, int line) {
    prpl_val_t out = pv_num_alloc(PV_FLOAT, n, line);
    double *x = out.as.list->numbers;
    if (!pv_signal_copy(input, x, n))
        return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
    pv_sample sample = pv_sample_center(x, n);
    if (sample.squares == 0.0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SAMPLE_CONSTANT, line);
    double spread = sqrt(sample.squares / sample.n);
    for (int64_t i = 0; i < n; ++i)
        x[i] /= spread;
    return out;
}

static pv_estimate pv_sample_welch(pv_sample a, pv_sample b, int line) {
    int exponent = a.exponent > b.exponent ? a.exponent : b.exponent;
    double sa = ldexp(1.0, a.exponent - exponent), sb = ldexp(1.0, b.exponent - exponent);
    double first = sa * sa * a.squares / (a.n * (a.n - 1.0));
    double second = sb * sb * b.squares / (b.n * (b.n - 1.0));
    double total = first + second;
    if (total == 0.0)
        prpl_fault(PRPL_CODE_F002,
                   a.squares + b.squares == 0.0 ? PRPL_MSG_SAMPLE_CONSTANT : PRPL_MSG_SAMPLE_RANGE,
                   line);
    double p = first / total, q = second / total;
    pv_estimate fit = {0};
    fit.df = 1.0 / (p * p / (a.n - 1.0) + q * q / (b.n - 1.0));
    fit.statistic = pv_sample_finite((a.mean * sa - b.mean * sb) / sqrt(total), line);
    double ratio = fit.statistic / sqrt(fit.df), denom = 1.0 + ratio * ratio;
    double complement = fabs(ratio) > 1.0 ? 1.0 - 1.0 / denom : ratio * ratio / denom;
    fit.probability = pv_sample_probability(fit.df, 1.0 / denom, complement, &fit.iterations, line);
    return fit;
}
static pv_estimate pv_sample_paired(pv_sample a, pv_sample b, bool regression, int line) {
    if (a.squares == 0.0 || (!regression && b.squares == 0.0))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SAMPLE_CONSTANT, line);
    double cross = pv_sample_sum(a.data, b.data, 0.0, (int64_t)a.n);
    pv_estimate fit = {0};
    if (b.squares > 0.0)
        fit.statistic = a.n == 2.0 ? copysign(1.0, cross)
                                   : fmin(1.0, fmax(-1.0, cross / sqrt(a.squares * b.squares)));
    double unexplained = (1.0 - fit.statistic) * (1.0 + fit.statistic);
    if (a.n > 2.0) {
        double guard = regression ? 1e-20 : 0.0;
        double denominator = (1.0 - fit.statistic + guard) * (1.0 + fit.statistic + guard);
        double squared = fit.statistic * fit.statistic, total = denominator + squared;
        fit.probability = pv_sample_probability(a.n - 2.0, denominator / total, squared / total,
                                                &fit.iterations, line);
    } else
        fit.probability = (!regression || b.squares == 0.0) ? 1.0 : 0.0;
    if (!regression)
        return fit;
    double gradient = cross / a.squares;
    double uncertainty =
        a.n > 2.0 ? sqrt(unexplained * b.squares / (a.squares * (a.n - 2.0))) : 0.0;
    int difference = b.exponent - a.exponent;
    fit.slope = pv_sample_finite(ldexp(gradient, difference), line);
    fit.intercept = pv_sample_finite(ldexp(b.mean - gradient * a.mean, b.exponent), line);
    fit.stderr_slope = pv_sample_finite(ldexp(uncertainty, difference), line);
    fit.stderr_intercept = pv_sample_finite(
        ldexp(uncertainty * sqrt(a.squares / a.n + a.mean * a.mean), b.exponent), line);
    return fit;
}

static prpl_val_t pv_sample_record(pv_estimate fit, bool regression, bool welch) {
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, regression ? "rvalue" : "statistic", pv_float(fit.statistic));
    pv_rec_set_mut(result.as.rec, "pvalue", pv_float(fit.probability));
    pv_rec_set_mut(result.as.rec, "iterations", pv_int(fit.iterations));
    if (welch)
        pv_rec_set_mut(result.as.rec, "df", pv_float(fit.df));
    if (regression) {
        pv_rec_set_mut(result.as.rec, "slope", pv_float(fit.slope));
        pv_rec_set_mut(result.as.rec, "intercept", pv_float(fit.intercept));
        pv_rec_set_mut(result.as.rec, "stderr", pv_float(fit.stderr_slope));
        pv_rec_set_mut(result.as.rec, "intercept_stderr", pv_float(fit.stderr_intercept));
    }
    return result;
}

static prpl_val_t pv_sample_compare(const char *method, const prpl_val_t *args, int64_t n,
                                    int line) {
    bool regression = !strcmp(method, "linregress"), welch = !strcmp(method, "ttest_ind");
    int64_t m = pv_signal_size(args[1]);
    if (m < 2 || (!welch && m != n))
        return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    double *x = pv_signal_input(args[0], n), *y = pv_signal_input(args[1], m);
    if (!x || !y) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
    }
    pv_sample a = pv_sample_center(x, n), b = pv_sample_center(y, m);
    pv_estimate fit =
        welch ? pv_sample_welch(a, b, line) : pv_sample_paired(a, b, regression, line);
    prpl_arena_rewind(mark);
    return pv_sample_record(fit, regression, welch);
}

static prpl_val_t pv_stats_welford(prpl_val_t list_val) {
    prpl_val_t rec = pv_rec_new();
    int64_t n = 0;
    double mean = 0.0, m2 = 0.0;
    if (list_val.tag == PV_LIST && list_val.as.list) {
        const prpl_vlist_t *xs = list_val.as.list;
        for (int64_t i = 0; i < xs->len; ++i) {
            double x = pv_as_quantity(pv_at(xs, i)).val;
            n += 1;
            double delta = x - mean;
            mean += delta / (double)n;
            double delta2 = x - mean;
            m2 += delta * delta2;
        }
    }
    double var = n > 0 ? (m2 / (double)n) : 0.0;
    pv_rec_set_mut(rec.as.rec, "count", pv_int(n));
    pv_rec_set_mut(rec.as.rec, "mean", pv_float(mean));
    pv_rec_set_mut(rec.as.rec, "variance", pv_float(var));
    pv_rec_set_mut(rec.as.rec, "stddev", pv_float(sqrt(var > 0.0 ? var : 0.0)));
    return rec;
}

static prpl_val_t pv_stats_mahalanobis_diag(prpl_val_t xv, prpl_val_t mv, prpl_val_t vv) {
    if (xv.tag != PV_LIST || mv.tag != PV_LIST || vv.tag != PV_LIST || !xv.as.list || !mv.as.list ||
        !vv.as.list)
        return pv_float(0.0);
    int64_t n = xv.as.list->len;
    if (mv.as.list->len < n)
        n = mv.as.list->len;
    if (vv.as.list->len < n)
        n = vv.as.list->len;
    double acc = 0.0;
    for (int64_t i = 0; i < n; ++i) {
        double d =
            pv_as_quantity(pv_at(xv.as.list, i)).val - pv_as_quantity(pv_at(mv.as.list, i)).val;
        double v = pv_as_quantity(pv_at(vv.as.list, i)).val;
        if (!(v > 1e-12))
            v = 1e-12;
        acc += (d * d) / v;
    }
    return pv_float(sqrt(acc));
}

static prpl_val_t pv_stats_centered_cos_i8(prpl_val_t av, prpl_val_t bv, prpl_val_t mv) {
    if (av.tag != PV_LIST || bv.tag != PV_LIST || mv.tag != PV_LIST || !av.as.list || !bv.as.list ||
        !mv.as.list)
        return pv_float(0.0);
    int64_t n = av.as.list->len;
    if (bv.as.list->len < n)
        n = bv.as.list->len;
    if (mv.as.list->len < n)
        n = mv.as.list->len;
    double dot = 0.0, na = 0.0, nb = 0.0;
    for (int64_t i = 0; i < n; ++i) {
        double m = (double)pv_at(mv.as.list, i).as.i;
        double ca = (double)pv_at(av.as.list, i).as.i - m;
        double cb = (double)pv_at(bv.as.list, i).as.i - m;
        dot += ca * cb;
        na += ca * ca;
        nb += cb * cb;
    }
    if (na == 0.0 || nb == 0.0)
        return pv_float(0.0);
    return pv_float(dot / sqrt(na * nb));
}

static prpl_val_t pv_std_inference(const char *method, int argc, const prpl_val_t *args, int line) {
    if (!strcmp(method, "welford") && argc == 1)
        return pv_stats_welford(args[0]);
    if (!strcmp(method, "mahalanobis_diag") && argc == 3)
        return pv_stats_mahalanobis_diag(args[0], args[1], args[2]);
    if (!strcmp(method, "centered_cos_i8") && argc == 3)
        return pv_stats_centered_cos_i8(args[0], args[1], args[2]);
    bool normal = !strcmp(method, "normal_cdf"), standardize = !strcmp(method, "zscore");
    if (argc != (normal || standardize ? 1 : 2))
        return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
    if (normal) {
        if (args[0].tag != PV_FLOAT || !isfinite(args[0].as.f))
            return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
        return pv_float(0.5 * erfc(-args[0].as.f * 0x1.6a09e667f3bcdp-1));
    }
    int64_t n = pv_signal_size(args[0]);
    if (n < 2)
        return pv_signal_error(PRPL_MSG_SAMPLE_INPUT, line);
    if (standardize)
        return pv_sample_zscore(args[0], n, line);
    return pv_sample_compare(method, args, n, line);
}
#endif
