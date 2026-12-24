typedef struct {
    prpl_val_t fn;
    double start, end, tol;
    int64_t limit;
    int line;
} pv_integration;

typedef struct {
    double a, b, value, error;
} pv_interval;

static double pv_integral_finite(double value, int line) {
    if (!isfinite(value))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_RANGE, line);
    return value;
}

static double pv_integral_sample(pv_integration d, int argc, double x, double y) {
    prpl_val_t args[] = {pv_float(x), pv_float(y)};
    prpl_val_t v = pv_call_val(d.fn, argc, args);
    if (v.tag != PV_FLOAT)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_RANGE, d.line);
    return pv_integral_finite(v.as.f, d.line);
}

static pv_interval pv_integral_panel(pv_integration d, double a, double b) {
    double center = pv_stats_midpoint(a, b), half = pv_stats_midpoint(b, -a);
    if (center == a || center == b)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_LIMIT, d.line);
    double mid = pv_integral_sample(d, 1, center, 0.0);
    double low = mid * pv_integrate_gauss[3], high = mid * pv_integrate_kronrod[7],
           magnitude = fabs(high);
    for (int j = 0; j < 7; ++j) {
        volatile double offset = half * pv_integrate_nodes[j];
        double left = pv_integral_sample(d, 1, center - offset, 0.0);
        double right = pv_integral_sample(d, 1, center + offset, 0.0);
        double pair = left + right;
        if (j % 2 == 1) {
            volatile double term = pv_integrate_gauss[j / 2] * pair;
            low += term;
        }
        volatile double term = pv_integrate_kronrod[j] * pair;
        high += term;
        magnitude += pv_integrate_kronrod[j] * (fabs(left) + fabs(right));
    }
    double value = pv_integral_finite(high * half, d.line);
    double floor_error = pv_integral_finite(32.0 * DBL_EPSILON * magnitude * fabs(half), d.line);
    double error = fabs(pv_integral_finite((high - low) * half, d.line));
    return (pv_interval){a, b, value, fmax(error, floor_error)};
}

static prpl_val_t pv_integral_result(double value, double error, int64_t n) {
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "value", pv_float(value));
    pv_rec_set_mut(out.as.rec, "error", pv_float(error));
    pv_rec_set_mut(out.as.rec, "intervals", pv_int(n));
    pv_rec_set_mut(out.as.rec, "evaluations", pv_int(n ? 30 * n - 15 : 0));
    return out;
}

static prpl_val_t pv_integral_quad(pv_integration d) {
    if (d.start == d.end)
        return pv_integral_result(0.0, 0.0, 0);
    pv_interval *parts = prpl_rt_alloc_raw((size_t)d.limit * sizeof(*parts));
    parts[0] = pv_integral_panel(d, d.start, d.end);
    for (int64_t n = 1; n <= d.limit; ++n) {
        double value = 0.0, error = 0.0;
        int64_t worst = 0;
        for (int64_t i = 0; i < n; ++i) {
            value = pv_integral_finite(value + parts[i].value, d.line);
            error = pv_integral_finite(error + parts[i].error, d.line);
            if (parts[i].error > parts[worst].error)
                worst = i;
        }
        if (error <= d.tol * fmax(1.0, fabs(value)))
            return pv_integral_result(value, error, n);
        if (n == d.limit)
            break;
        double a = parts[worst].a, b = parts[worst].b, mid = pv_stats_midpoint(a, b);
        parts[worst] = pv_integral_panel(d, a, mid);
        parts[n] = pv_integral_panel(d, mid, b);
    }
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_LIMIT, d.line);
    return pv_null();
}

static double pv_ivp_trial(pv_integration d, double t, double end, double y, double *next) {
    double h = pv_integral_finite(end - t, d.line);
    if (h == 0.0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_LIMIT, d.line);
    double k[7], error = 0.0;
    int offset = 0;
    for (int i = 0; i < 7; ++i) {
        double slope = 0.0;
        for (int j = 0; j < i; ++j) {
            volatile double term = pv_integrate_stages[offset++] * k[j];
            slope += term;
        }
        volatile double dy = h * slope, dt = h * pv_integrate_times[i];
        *next = pv_integral_finite(y + dy, d.line);
        double time = i >= 5 ? end : pv_integral_finite(t + dt, d.line);
        k[i] = pv_integral_sample(d, 2, time, *next);
        volatile double term = pv_integrate_errors[i] * k[i];
        error += term;
    }
    return fabs(pv_integral_finite(h * error, d.line));
}

static prpl_val_t pv_ivp_result(prpl_val_t times, prpl_val_t values, int64_t steps,
                                int64_t attempts) {
    times.as.list->len = steps + 1;
    values.as.list->len = steps + 1;
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "times", times);
    pv_rec_set_mut(out.as.rec, "values", values);
    pv_rec_set_mut(out.as.rec, "steps", pv_int(steps));
    pv_rec_set_mut(out.as.rec, "attempts", pv_int(attempts));
    pv_rec_set_mut(out.as.rec, "evaluations", pv_int(7 * attempts));
    return out;
}

static prpl_val_t pv_integral_ivp(pv_integration d, double y) {
    prpl_val_t times = pv_num_alloc(PV_FLOAT, d.limit + 1, d.line);
    prpl_val_t values = pv_num_alloc(PV_FLOAT, d.limit + 1, d.line);
    int64_t attempts = 0, steps = 0;
    double t = d.start, h = pv_integral_finite(d.end - t, d.line);
    times.as.list->numbers[0] = t;
    values.as.list->numbers[0] = y;
    while (t != d.end) {
        if (attempts == d.limit)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_INTEGRATE_LIMIT, d.line);
        ++attempts;
        double end = fabs(h) >= fabs(d.end - t) ? d.end : t + h, next = y;
        double error = pv_ivp_trial(d, t, end, y, &next);
        double target = d.tol * fmax(1.0, fmax(fabs(y), fabs(next)));
        if (error > target) {
            h *= 0.5;
            continue;
        }
        ++steps;
        times.as.list->numbers[steps] = t = end;
        values.as.list->numbers[steps] = y = next;
        if (error < target / 32.0)
            h *= 2.0;
    }
    return pv_ivp_result(times, values, steps, attempts);
}

static bool pv_integral_arguments(int argc, const prpl_val_t *args) {
    if (args[0].tag != PV_FN || args[argc - 1].tag != PV_INT)
        return false;
    for (int i = 1; i < argc - 1; ++i)
        if (args[i].tag != PV_FLOAT || !isfinite(args[i].as.f))
            return false;
    return true;
}

static prpl_val_t pv_std_integrate(const char *method, int argc, const prpl_val_t *args, int line) {
    bool quad = !strcmp(method, "quad");
    if (argc != (quad ? 5 : 6) || !pv_integral_arguments(argc, args))
        return pv_signal_error(PRPL_MSG_INTEGRATE_INPUT, line);
    pv_integration d = {
        args[0], args[1].as.f, args[2].as.f, args[argc - 2].as.f, args[argc - 1].as.i, line};
    if (d.limit < 1 || d.limit > 4096 || d.tol < 1e-14 || d.tol >= 1.0)
        return pv_signal_error(PRPL_MSG_INTEGRATE_INPUT, line);
    return quad ? pv_integral_quad(d) : pv_integral_ivp(d, args[3].as.f);
}
