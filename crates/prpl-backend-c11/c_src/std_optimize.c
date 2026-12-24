#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
enum { PV_OPT_N = 32, PV_OPT_M = 256, PV_OPT_PAIRS = 5 };
typedef struct {
    const prpl_val_t *args;
    double tol;
    int64_t limit, calls, n;
    int line;
} pv_opt;

static double pv_opt_finite(pv_opt *s, double x) {
    if (!isfinite(x))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_OPTIMIZE_VALUE, s->line);
    return x;
}
static void pv_opt_limit(pv_opt *s) {
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_OPTIMIZE_LIMIT, s->line);
}

static prpl_val_t pv_opt_vector(pv_opt *s, const double *x, int64_t n) {
    prpl_val_t v = pv_num_alloc(PV_FLOAT, n, s->line);
    memcpy(v.as.list->numbers, x, (size_t)n * sizeof(double));
    return v;
}

static double pv_opt_scalar(pv_opt *s, int argc, const prpl_val_t *args) {
    ++s->calls;
    prpl_val_t v = pv_call_val(s->args[0], argc, args);
    if (v.tag != PV_FLOAT)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_OPTIMIZE_VALUE, s->line);
    return pv_opt_finite(s, v.as.f);
}

static double pv_opt_dot(const double *x, const double *y, int64_t n) {
    double total = 0.0;
    for (int64_t i = 0; i < n; ++i) {
        volatile double term = x[i] * y[i];
        total += term;
    }
    return total;
}

static void pv_opt_matvec(pv_opt *s, const double *a, const double *x, double *out) {
    for (int64_t i = 0; i < s->n; ++i)
        out[i] = pv_opt_dot(a + i * s->n, x, s->n);
}

// Positive definite system in private storage. Reject a lost pivot without publishing a partial
// step.
static bool pv_opt_solve(double *a, double *rhs, int64_t n) {
    for (int64_t k = 0; k < n; ++k) {
        double pivot = a[k * n + k];
        if (!(pivot > 0.0) || !isfinite(pivot))
            return false;
        for (int64_t i = k + 1; i < n; ++i) {
            double ratio = a[i * n + k] / pivot;
            for (int64_t j = k + 1; j < n; ++j)
                a[i * n + j] -= ratio * a[k * n + j];
            rhs[i] -= ratio * rhs[k];
        }
    }
    for (int64_t i = n - 1; i >= 0; --i) {
        for (int64_t j = i + 1; j < n; ++j)
            rhs[i] -= a[i * n + j] * rhs[j];
        rhs[i] /= a[i * n + i];
        if (!isfinite(rhs[i]))
            return false;
    }
    return true;
}

static prpl_val_t pv_opt_result(pv_opt *s, int64_t iterations) {
    prpl_val_t r = pv_rec_new();
    pv_rec_set_mut(r.as.rec, "iterations", pv_int(iterations));
    pv_rec_set_mut(r.as.rec, "evaluations", pv_int(s->calls));
    return r;
}

typedef struct {
    double x, y;
} pv_opt_point;
typedef struct {
    pv_opt_point left, best, previous;
    double older;
    bool bisected;
} pv_bracket;

static pv_opt_point pv_brent_sample(pv_opt *s, double x) {
    prpl_val_t v = pv_float(x);
    return (pv_opt_point){x, pv_opt_scalar(s, 1, &v)};
}

static void pv_brent_order(pv_bracket *q) {
    if (fabs(q->left.y) < fabs(q->best.y)) {
        pv_opt_point tmp = q->best;
        q->best = q->left;
        q->left = tmp;
    }
}

static double pv_brent_term(pv_opt_point p, pv_opt_point q, pv_opt_point r) {
    return p.x * (q.y / (q.y - p.y)) * (r.y / (r.y - p.y));
}

static double pv_brent_next(pv_bracket *br, double tol) {
    pv_opt_point a = br->left, b = br->best, c = br->previous;
    double x;
    if (a.y == c.y || b.y == c.y)
        x = b.x - b.y * (b.x - a.x) / (b.y - a.y);
    else
        x = pv_brent_term(a, b, c) + pv_brent_term(b, a, c) + pv_brent_term(c, a, b);
    double mid = pv_stats_midpoint(a.x, b.x), edge = pv_stats_midpoint(mid, a.x);
    double last = br->bisected ? b.x - c.x : c.x - br->older;
    br->bisected = !(x > fmin(edge, b.x) && x < fmax(edge, b.x) &&
                     fabs(x - b.x) < 0.5 * fabs(last) && fabs(last) > tol);
    return br->bisected ? mid : x;
}

static prpl_val_t pv_brent_result(pv_opt *s, pv_opt_point p, int64_t k) {
    prpl_val_t r = pv_opt_result(s, k);
    pv_rec_set_mut(r.as.rec, "root", pv_float(p.x));
    pv_rec_set_mut(r.as.rec, "value", pv_float(p.y));
    return r;
}

static bool pv_opt_number(prpl_val_t v) { return v.tag == PV_FLOAT && isfinite(v.as.f); }

static prpl_val_t pv_opt_brent(pv_opt *s) {
    const prpl_val_t *args = s->args;
    if (!pv_opt_number(args[1]) || !pv_opt_number(args[2]) || args[1].as.f >= args[2].as.f)
        return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, s->line);
    pv_opt_point a = pv_brent_sample(s, args[1].as.f);
    pv_opt_point b = pv_brent_sample(s, args[2].as.f);
    if (!a.y || !b.y)
        return pv_brent_result(s, !a.y ? a : b, 0);
    if (signbit(a.y) == signbit(b.y))
        return pv_signal_error(PRPL_MSG_OPTIMIZE_BRACKET, s->line);
    pv_bracket br = {a, b, a, a.x, true};
    pv_brent_order(&br);
    for (int64_t k = 0; k <= s->limit; ++k) {
        double tol = s->tol * fmax(1.0, fabs(br.best.x));
        if (!br.best.y || fabs(br.left.x - br.best.x) <= tol)
            return pv_brent_result(s, br.best, k);
        if (k == s->limit)
            break;
        pv_opt_point p = pv_brent_sample(s, pv_brent_next(&br, tol));
        br.older = br.previous.x;
        br.previous = br.best;
        if (signbit(br.left.y) == signbit(p.y))
            br.left = p;
        else
            br.best = p;
        pv_brent_order(&br);
    }
    pv_opt_limit(s);
    return pv_null();
}

// Reuse one bounded workspace across all trust-region trials.
typedef struct {
    double columns[PV_OPT_N][PV_OPT_M], normal[PV_OPT_N * PV_OPT_N], matrix[PV_OPT_N * PV_OPT_N];
    double x[PV_OPT_N], grad[PV_OPT_N], residuals[PV_OPT_M];
    double samples[PV_OPT_M], observed[PV_OPT_M];
    double cost, radius;
    bool curve, root;
    int64_t rows;
} pv_trust;

static void pv_opt_residuals(pv_opt *s, pv_trust *m, const double *x, double *out) {
    for (int64_t i = 0; i < s->n; ++i)
        pv_opt_finite(s, x[i]);
    if (m->curve) {
        for (int64_t j = 0; j < m->rows; ++j) {
            prpl_val_t args[] = {pv_float(m->samples[j]), pv_opt_vector(s, x, s->n)};
            out[j] = pv_opt_finite(s, pv_opt_scalar(s, 2, args) - m->observed[j]);
        }
        return;
    }
    ++s->calls;
    prpl_val_t arg = pv_opt_vector(s, x, s->n);
    prpl_val_t result = pv_call_val(s->args[0], 1, &arg);
    if (!m->rows)
        m->rows = pv_signal_size(result);
    if (m->rows < 1 || m->rows > PV_OPT_M || !pv_signal_copy(result, out, m->rows))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_OPTIMIZE_VALUE, s->line);
}

static void pv_opt_normal(pv_opt *s, pv_trust *m) {
    double p[PV_OPT_N], minus[PV_OPT_M];
    memcpy(p, m->x, (size_t)s->n * sizeof(double));
    for (int64_t i = 0; i < s->n; ++i) {
        double h = fmax(1.0, fabs(m->x[i])) / 131072.0;
        p[i] = m->x[i] + h;
        pv_opt_residuals(s, m, p, m->columns[i]);
        p[i] = m->x[i] - h;
        pv_opt_residuals(s, m, p, minus);
        p[i] = m->x[i];
        for (int64_t j = 0; j < m->rows; ++j)
            m->columns[i][j] = pv_opt_finite(s, (m->columns[i][j] - minus[j]) / (2.0 * h));
    }
    for (int64_t i = 0; i < s->n; ++i) {
        m->grad[i] = pv_opt_finite(s, pv_opt_dot(m->columns[i], m->residuals, m->rows));
        for (int64_t j = 0; j < s->n; ++j)
            m->normal[i * s->n + j] =
                pv_opt_finite(s, pv_opt_dot(m->columns[i], m->columns[j], m->rows));
    }
}

static double pv_opt_max(const double *x, int64_t n) {
    double peak = 0.0;
    for (int64_t i = 0; i < n; ++i)
        peak = fmax(peak, fabs(x[i]));
    return peak;
}

static double pv_opt_norm(pv_opt *s, const double *x) {
    return pv_opt_finite(s, pv_scaled_norm(x, s->n, 1));
}

static void pv_opt_step(pv_opt *s, pv_trust *m, double *step) {
    double damping = 0.0, scale = fmax(DBL_MIN, pv_opt_max(m->normal, s->n * s->n));
    for (int k = 0; k < 64; ++k) {
        memcpy(m->matrix, m->normal, (size_t)(s->n * s->n) * sizeof(double));
        for (int64_t i = 0; i < s->n; ++i) {
            m->matrix[i * s->n + i] += damping;
            step[i] = -m->grad[i];
        }
        if (pv_opt_solve(m->matrix, step, s->n) && pv_opt_norm(s, step) <= m->radius)
            return;
        damping = damping ? damping * 4.0 : fmax(scale * 1e-12, DBL_MIN);
    }
    pv_opt_limit(s);
}

static bool pv_opt_trial(pv_opt *s, pv_trust *m) {
    double step[PV_OPT_N], product[PV_OPT_N], x[PV_OPT_N], r[PV_OPT_M];
    pv_opt_step(s, m, step);
    pv_opt_matvec(s, m->normal, step, product);
    double predicted =
        pv_opt_finite(s, -pv_opt_dot(step, m->grad, s->n) - 0.5 * pv_opt_dot(step, product, s->n));
    if (predicted <= 0.0)
        pv_opt_limit(s);
    for (int64_t i = 0; i < s->n; ++i)
        x[i] = m->x[i] + step[i];
    pv_opt_residuals(s, m, x, r);
    double cost = pv_opt_finite(s, 0.5 * pv_opt_dot(r, r, m->rows));
    double ratio = pv_opt_finite(s, (m->cost - cost) / predicted);
    if (ratio < 0.25)
        m->radius *= 0.25;
    else if (ratio > 0.75 && pv_opt_norm(s, step) >= 0.5 * m->radius)
        m->radius *= 2.0;
    if (ratio <= 1e-4)
        return false;
    memcpy(m->x, x, (size_t)s->n * sizeof(double));
    memcpy(m->residuals, r, (size_t)m->rows * sizeof(double));
    m->cost = cost;
    return true;
}

static prpl_val_t pv_opt_fit(pv_opt *s, pv_trust *m, double optimality, int64_t k) {
    prpl_val_t result = pv_opt_result(s, k);
    pv_rec_set_mut(result.as.rec, "solution", pv_opt_vector(s, m->x, s->n));
    pv_rec_set_mut(result.as.rec, "residuals", pv_opt_vector(s, m->residuals, m->rows));
    pv_rec_set_mut(result.as.rec, "cost", pv_float(m->cost));
    pv_rec_set_mut(result.as.rec, "optimality", pv_float(optimality));
    return result;
}

static prpl_val_t pv_opt_trust(pv_opt *s, const char *op, const double *initial) {
    pv_trust *m = prpl_rt_alloc_raw(sizeof(*m));
    m->root = !strcmp(op, "root");
    m->curve = !strcmp(op, "curve_fit");
    m->rows = m->root ? s->n : 0;
    if (m->curve) {
        m->rows = pv_signal_size(s->args[1]);
        if (m->rows < 1 || m->rows > PV_OPT_M || !pv_signal_copy(s->args[1], m->samples, m->rows) ||
            !pv_signal_copy(s->args[2], m->observed, m->rows))
            return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, s->line);
    }
    memcpy(m->x, initial, (size_t)s->n * sizeof(double));
    pv_opt_residuals(s, m, m->x, m->residuals);
    m->cost = pv_opt_finite(s, 0.5 * pv_opt_dot(m->residuals, m->residuals, m->rows));
    m->radius = 1.0;
    int64_t k = 0;
    for (;;) {
        pv_opt_normal(s, m);
        double optimality = m->root ? pv_opt_max(m->residuals, m->rows) : pv_opt_max(m->grad, s->n);
        if (optimality <= s->tol)
            return pv_opt_fit(s, m, optimality, k);
        do {
            if (k == s->limit)
                pv_opt_limit(s);
            ++k;
        } while (!pv_opt_trial(s, m));
    }
}

typedef struct {
    double step[PV_OPT_N], change[PV_OPT_N], curvature;
} pv_bfgs_pair;
typedef struct {
    double x[PV_OPT_N], grad[PV_OPT_N], value;
} pv_bfgs_point;
typedef struct {
    double low[PV_OPT_N], high[PV_OPT_N], hessian[PV_OPT_N * PV_OPT_N],
        reduced[PV_OPT_N * PV_OPT_N];
    pv_bfgs_pair pairs[PV_OPT_PAIRS];
    int64_t count;
} pv_bfgs;

static double pv_bound(pv_bfgs *m, int64_t i, double x) {
    return fmax(m->low[i], fmin(m->high[i], x));
}

static double pv_bfgs_optimality(pv_opt *s, pv_bfgs *m, const pv_bfgs_point *p) {
    double peak = 0.0;
    for (int64_t i = 0; i < s->n; ++i)
        peak = fmax(peak, fabs(p->x[i] - pv_bound(m, i, p->x[i] - p->grad[i])));
    return peak;
}

static void pv_bfgs_eval(pv_opt *s, pv_bfgs_point *p) {
    prpl_val_t arg = pv_opt_vector(s, p->x, s->n);
    p->value = pv_opt_scalar(s, 1, &arg);
    arg = pv_opt_vector(s, p->x, s->n);
    ++s->calls;
    prpl_val_t grad = pv_call_val(s->args[1], 1, &arg);
    if (!pv_signal_copy(grad, p->grad, s->n))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_OPTIMIZE_VALUE, s->line);
}

static void pv_bfgs_update(pv_opt *s, pv_bfgs *m, const pv_bfgs_point *old,
                           const pv_bfgs_point *next) {
    pv_bfgs_pair p = {0};
    for (int64_t i = 0; i < s->n; ++i) {
        p.step[i] = next->x[i] - old->x[i];
        p.change[i] = next->grad[i] - old->grad[i];
    }
    p.curvature = pv_opt_finite(s, pv_opt_dot(p.step, p.change, s->n));
    if (p.curvature <= 1e-12 * pv_opt_norm(s, p.step) * pv_opt_norm(s, p.change))
        return;
    if (m->count == PV_OPT_PAIRS) {
        memmove(m->pairs, m->pairs + 1, (PV_OPT_PAIRS - 1) * sizeof(p));
        --m->count;
    }
    m->pairs[m->count++] = p;
}

static void pv_bfgs_hessian(pv_opt *s, pv_bfgs *m) {
    int64_t n = s->n;
    double scale = 1.0, projected[PV_OPT_N];
    if (m->count) {
        pv_bfgs_pair *last = &m->pairs[m->count - 1];
        scale = pv_opt_finite(s, pv_opt_dot(last->change, last->change, n) / last->curvature);
    }
    memset(m->hessian, 0, (size_t)(n * n) * sizeof(double));
    for (int64_t i = 0; i < n; ++i)
        m->hessian[i * n + i] = scale;
    for (int64_t k = 0; k < m->count; ++k) {
        pv_bfgs_pair *p = &m->pairs[k];
        pv_opt_matvec(s, m->hessian, p->step, projected);
        double denom = pv_opt_finite(s, pv_opt_dot(projected, p->step, n));
        if (denom <= 0.0)
            pv_opt_limit(s);
        for (int64_t i = 0; i < n; ++i) {
            for (int64_t j = 0; j < n; ++j) {
                double delta = p->change[i] * p->change[j] / p->curvature -
                               projected[i] * projected[j] / denom;
                m->hessian[i * n + j] = pv_opt_finite(s, m->hessian[i * n + j] + delta);
            }
        }
    }
}

static void pv_bfgs_path(pv_opt *s, pv_bfgs *m, const pv_bfgs_point *p, double *d, double *times) {
    for (int64_t i = 0; i < s->n; ++i) {
        d[i] = -p->grad[i];
        times[i] = INFINITY;
        if (!d[i])
            continue;
        double edge = d[i] < 0.0 ? m->low[i] : m->high[i];
        times[i] = (edge - p->x[i]) / d[i];
        if (times[i] <= 0.0)
            d[i] = 0.0;
    }
}

static void pv_bfgs_cauchy(pv_opt *s, pv_bfgs *m, const pv_bfgs_point *p, double *x) {
    double d[PV_OPT_N], times[PV_OPT_N], bd[PV_OPT_N], offset[PV_OPT_N];
    pv_bfgs_path(s, m, p, d, times);
    memcpy(x, p->x, (size_t)s->n * sizeof(double));
    double time = 0.0;
    for (int64_t k = 0; k <= s->n; ++k) {
        double next = INFINITY;
        for (int64_t i = 0; i < s->n; ++i) {
            if (times[i] > time)
                next = fmin(next, times[i]);
            offset[i] = x[i] - p->x[i];
        }
        pv_opt_matvec(s, m->hessian, d, bd);
        double slope =
            pv_opt_finite(s, pv_opt_dot(p->grad, d, s->n) + pv_opt_dot(offset, bd, s->n));
        double bend = pv_opt_finite(s, pv_opt_dot(d, bd, s->n));
        if (slope >= 0.0 || bend <= 0.0)
            break;
        double delta = fmin(pv_opt_finite(s, -slope / bend), next - time);
        for (int64_t i = 0; i < s->n; ++i) {
            x[i] = pv_bound(m, i, x[i] + delta * d[i]);
            if (times[i] <= next && delta >= next - time && d[i] != 0.0) {
                x[i] = d[i] < 0.0 ? m->low[i] : m->high[i];
                d[i] = 0.0;
            }
        }
        if (delta < next - time)
            break;
        time = next;
    }
}

static void pv_bfgs_direction(pv_opt *s, pv_bfgs *m, const pv_bfgs_point *p, double *d) {
    double x[PV_OPT_N], shift[PV_OPT_N], rhs[PV_OPT_N], candidate[PV_OPT_N];
    int64_t indices[PV_OPT_N], count = 0;
    pv_bfgs_cauchy(s, m, p, x);
    for (int64_t i = 0; i < s->n; ++i) {
        d[i] = candidate[i] = x[i] - p->x[i];
        if (x[i] > m->low[i] && x[i] < m->high[i])
            indices[count++] = i;
    }
    if (!count)
        return;
    pv_opt_matvec(s, m->hessian, d, shift);
    for (int64_t i = 0; i < count; ++i) {
        int64_t row = indices[i];
        rhs[i] = -p->grad[row] - shift[row];
        for (int64_t j = 0; j < count; ++j)
            m->reduced[i * count + j] = m->hessian[row * s->n + indices[j]];
    }
    if (!pv_opt_solve(m->reduced, rhs, count))
        return;
    for (int64_t k = 0; k < count; ++k) {
        int64_t i = indices[k];
        candidate[i] = pv_bound(m, i, x[i] + rhs[k]) - p->x[i];
    }
    if (pv_opt_dot(candidate, p->grad, s->n) < 0.0)
        memcpy(d, candidate, (size_t)s->n * sizeof(double));
}

static void pv_bfgs_search(pv_opt *s, pv_bfgs *m, pv_bfgs_point *p) {
    double d[PV_OPT_N];
    pv_bfgs_direction(s, m, p, d);
    double slope = pv_opt_finite(s, pv_opt_dot(p->grad, d, s->n));
    if (slope >= 0.0)
        pv_opt_limit(s);
    double factor = 1.0;
    for (int j = 0; j < 48; ++j) {
        pv_bfgs_point next = {0};
        for (int64_t i = 0; i < s->n; ++i)
            next.x[i] = pv_bound(m, i, p->x[i] + factor * d[i]);
        pv_bfgs_eval(s, &next);
        if (next.value <= p->value + 1e-4 * factor * slope) {
            pv_bfgs_update(s, m, p, &next);
            *p = next;
            return;
        }
        factor *= 0.5;
    }
    pv_opt_limit(s);
}

static prpl_val_t pv_opt_minimum(pv_opt *s, const double *initial) {
    pv_bfgs *m = prpl_rt_alloc_raw(sizeof(*m));
    m->count = 0;
    if (s->args[1].tag != PV_FN || !pv_signal_copy(s->args[3], m->low, s->n) ||
        !pv_signal_copy(s->args[4], m->high, s->n))
        return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, s->line);
    pv_bfgs_point p = {0};
    for (int64_t i = 0; i < s->n; ++i) {
        if (m->low[i] > m->high[i])
            return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, s->line);
        p.x[i] = pv_bound(m, i, initial[i]);
    }
    pv_bfgs_eval(s, &p);
    for (int64_t k = 0; k <= s->limit; ++k) {
        double optimality = pv_bfgs_optimality(s, m, &p);
        if (optimality <= s->tol) {
            prpl_val_t r = pv_opt_result(s, k);
            pv_rec_set_mut(r.as.rec, "solution", pv_opt_vector(s, p.x, s->n));
            pv_rec_set_mut(r.as.rec, "value", pv_float(p.value));
            pv_rec_set_mut(r.as.rec, "gradient", pv_opt_vector(s, p.grad, s->n));
            pv_rec_set_mut(r.as.rec, "optimality", pv_float(optimality));
            return r;
        }
        if (k == s->limit)
            break;
        pv_bfgs_hessian(s, m);
        pv_bfgs_search(s, m, &p);
    }
    pv_opt_limit(s);
    return pv_null();
}

static bool pv_opt_args(int argc, const prpl_val_t *args) {
    if (args[0].tag != PV_FN || args[argc - 1].tag != PV_INT || !pv_opt_number(args[argc - 2]))
        return false;
    return args[argc - 2].as.f >= 1e-12 && args[argc - 2].as.f <= 0.1 && args[argc - 1].as.i >= 1 &&
           args[argc - 1].as.i <= 1024;
}

static prpl_val_t pv_std_optimize(const char *method, int argc, const prpl_val_t *args, int line) {
    bool bracket = !strcmp(method, "brentq"), minimum = !strcmp(method, "minimize"),
         curve = !strcmp(method, "curve_fit");
    int expected = bracket ? 5 : minimum ? 7 : curve ? 6 : 4;
    if (argc != expected || !pv_opt_args(argc, args))
        return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, line);
    pv_opt s = {
        .args = args, .tol = args[argc - 2].as.f, .limit = args[argc - 1].as.i, .line = line};
    if (bracket)
        return pv_opt_brent(&s);
    prpl_val_t start = args[minimum ? 2 : curve ? 3 : 1];
    double initial[PV_OPT_N];
    s.n = pv_signal_size(start);
    if (s.n < 1 || s.n > PV_OPT_N || !pv_signal_copy(start, initial, s.n))
        return pv_signal_error(PRPL_MSG_OPTIMIZE_INPUT, line);
    if (minimum)
        return pv_opt_minimum(&s, initial);
    return pv_opt_trust(&s, method, initial);
}
#endif
