#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    const double *x, *y;
    double *slopes;
    int64_t n;
    int line;
} pv_curve;

static double pv_curve_finite(double value, int line) {
    if (!isfinite(value))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_CURVE_RANGE, line);
    return value;
}

static bool pv_curve_same(double a, double b) {
    return a != 0.0 && b != 0.0 && !!signbit(a) == !!signbit(b);
}

static double pv_curve_interior(double before, double after, double left, double right) {
    if (!pv_curve_same(left, right))
        return 0.0;
    double largest = fmax(before, after);
    double first = 2.0 * (after / largest) + before / largest;
    double second = after / largest + 2.0 * (before / largest);
    double scale = fmin(fabs(left), fabs(right));
    return scale * ((first + second) / (first * (scale / left) + second * (scale / right)));
}

static double pv_curve_edge(double before, double after, double left, double right) {
    double largest = fmax(before, after);
    double fraction = (before / largest) / (before / largest + after / largest);
    double slope = left + (fraction * left - fraction * right);
    if (!pv_curve_same(slope, left))
        return 0.0;
    if (!pv_curve_same(left, right) && fabs(slope) > 3.0 * fabs(left))
        return 3.0 * left;
    return slope;
}

static void pv_curve_slopes(pv_curve *p) {
    p->slopes = prpl_rt_alloc_raw((size_t)p->n * sizeof(double));
    double width = pv_curve_finite(p->x[1] - p->x[0], p->line);
    double delta = pv_curve_finite((p->y[1] - p->y[0]) / width, p->line);
    for (int64_t j = 2; j < p->n; ++j) {
        double next = pv_curve_finite(p->x[j] - p->x[j - 1], p->line);
        double change = pv_curve_finite((p->y[j] - p->y[j - 1]) / next, p->line);
        if (j == 2)
            p->slopes[0] = pv_curve_finite(pv_curve_edge(width, next, delta, change), p->line);
        p->slopes[j - 1] = pv_curve_finite(pv_curve_interior(width, next, delta, change), p->line);
        if (j == p->n - 1)
            p->slopes[j] = pv_curve_finite(pv_curve_edge(next, width, change, delta), p->line);
        width = next;
        delta = change;
    }
}

static double pv_curve_blend(double left, double right, double t) {
    if (pv_curve_same(left, right))
        return left + t * (right - left);
    return (1.0 - t) * left + t * right;
}

static double pv_curve_at(const pv_curve *p, double query) {
    if (query < p->x[0] || query > p->x[p->n - 1]) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_CURVE_DOMAIN, p->line);
        return 0.0;
    }
    int64_t lo = 0, hi = p->n - 1;
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        if (p->x[mid] < query)
            lo = mid + 1;
        else
            hi = mid;
    }
    if (query == p->x[lo])
        return p->y[lo];
    double before = p->x[lo - 1], after = p->x[lo];
    double width = after - before;
    double t = isfinite(width) ? (query - before) / width
                               : (query * 0.5 - before * 0.5) / (after * 0.5 - before * 0.5);
    double left = p->y[lo - 1], right = p->y[lo], result;
    if (!p->slopes)
        result = pv_curve_blend(left, right, t);
    else {
        double u = 1.0 - t;
        double smooth = t * t * (3.0 - 2.0 * t);
        result = pv_curve_blend(left, right, smooth) +
                 (width * (u * t)) * (u * p->slopes[lo - 1] - t * p->slopes[lo]);
    }
    return fmin(fmax(left, right), fmax(fmin(left, right), pv_curve_finite(result, p->line)));
}

static bool pv_curve_read(pv_curve *p, const prpl_val_t *args) {
    p->x = pv_signal_input(args[0], p->n);
    p->y = pv_signal_input(args[1], p->n);
    if (!p->x || !p->y)
        return false;
    for (int64_t j = 1; j < p->n; ++j)
        if (p->x[j] <= p->x[j - 1])
            return false;
    return true;
}

static prpl_val_t pv_std_interpolate(const char *method, int argc, const prpl_val_t *args,
                                     int line) {
    if (argc != 3)
        return pv_signal_error(PRPL_MSG_CURVE_INPUT, line);
    pv_curve p = {.n = pv_signal_size(args[0]), .line = line};
    bool scalar = args[2].tag == PV_FLOAT;
    int64_t count = scalar ? 1 : pv_signal_size(args[2]);
    if (p.n < 2 || pv_signal_size(args[1]) != p.n || count < 0)
        return pv_signal_error(PRPL_MSG_CURVE_INPUT, line);
    prpl_val_t result = scalar ? args[2] : pv_num_alloc(PV_FLOAT, count, line);
    if (scalar ? !isfinite(args[2].as.f) : !pv_signal_copy(args[2], result.as.list->numbers, count))
        return pv_signal_error(PRPL_MSG_CURVE_INPUT, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    if (!pv_curve_read(&p, args)) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_CURVE_INPUT, line);
    }
    if (p.n > 2 && !strcmp(method, "pchip"))
        pv_curve_slopes(&p);
    double *values = scalar ? &result.as.f : result.as.list->numbers;
    for (int64_t i = 0; i < count; ++i)
        values[i] = pv_curve_at(&p, values[i]);
    prpl_arena_rewind(mark);
    return result;
}
#endif
