#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
#include <float.h>
#define PV_CELL(a, i, j) ((a).values[(i) * (a).cols + (j)])

typedef struct {
    double cosine, sine, tangent;
} pv_rotation;

static pv_rotation pv_dense_rotation(double delta, double cross) {
    double sign = delta < 0.0 ? -1.0 : 1.0;
    double t = sign * cross / (fabs(delta) + sqrt(delta * delta + cross * cross));
    double c = 1.0 / sqrt(1.0 + t * t);
    return (pv_rotation){c, c * t, t};
}

static pv_dense pv_dense_transpose(pv_dense a) {
    pv_dense out = pv_dense_new(a.cols, a.rows, a.line);
    for (int64_t i = 0; i < a.rows; ++i)
        for (int64_t j = 0; j < a.cols; ++j)
            PV_CELL(out, j, i) = PV_CELL(a, i, j);
    return out;
}

static pv_dense pv_dense_identity(int64_t n, int line) {
    pv_dense out = pv_dense_new(n, n, line);
    for (int64_t j = 0; j < n; ++j)
        PV_CELL(out, j, j) = 1.0;
    return out;
}

static double pv_dense_scale(pv_dense a) {
    double scale = 0.0;
    for (int64_t i = 0; i < a.rows * a.cols; ++i)
        scale = fmax(scale, fabs(a.values[i]));
    if (scale > 0.0)
        for (int64_t i = 0; i < a.rows * a.cols; ++i)
            a.values[i] /= scale;
    return scale;
}

static double pv_dense_dot(pv_dense a, int64_t p, int64_t q) {
    double sum = 0.0;
    for (int64_t i = 0; i < a.rows; ++i)
        sum += PV_CELL(a, i, p) * PV_CELL(a, i, q);
    return sum;
}

static void pv_dense_swap_cols(pv_dense a, int64_t p, int64_t q) {
    for (int64_t i = 0; i < a.rows; ++i) {
        double temp = PV_CELL(a, i, p);
        PV_CELL(a, i, p) = PV_CELL(a, i, q);
        PV_CELL(a, i, q) = temp;
    }
}

static void pv_dense_rotate(pv_dense a, int64_t p, int64_t q, pv_rotation r) {
    for (int64_t i = 0; i < a.rows; ++i) {
        double x = PV_CELL(a, i, p), y = PV_CELL(a, i, q);
        PV_CELL(a, i, p) = r.cosine * x - r.sine * y;
        PV_CELL(a, i, q) = r.sine * x + r.cosine * y;
    }
}

static bool pv_dense_jacobi_pair(pv_dense a, pv_dense right, int64_t p, int64_t q) {
    double x = pv_dense_dot(a, p, p), y = pv_dense_dot(a, q, q);
    double cross = pv_dense_dot(a, p, q);
    if (fmin(x, y) <= DBL_EPSILON * DBL_EPSILON || fabs(cross) <= 4.0 * DBL_EPSILON * sqrt(x * y))
        return false;
    pv_rotation r = pv_dense_rotation((y - x) * 0.5, cross);
    pv_dense_rotate(a, p, q, r);
    pv_dense_rotate(right, p, q, r);
    return true;
}

static bool pv_dense_symmetric_pair(pv_dense a, pv_dense right, int64_t p, int64_t q) {
    double cross = PV_CELL(a, p, q);
    if (fabs(cross) <= DBL_EPSILON)
        return false;
    pv_rotation r = pv_dense_rotation((PV_CELL(a, q, q) - PV_CELL(a, p, p)) * 0.5, cross);
    PV_CELL(a, p, p) -= r.tangent * cross;
    PV_CELL(a, q, q) += r.tangent * cross;
    PV_CELL(a, p, q) = PV_CELL(a, q, p) = 0.0;
    for (int64_t i = 0; i < a.rows; ++i) {
        if (i == p || i == q)
            continue;
        double x = PV_CELL(a, i, p), y = PV_CELL(a, i, q);
        PV_CELL(a, p, i) = PV_CELL(a, i, p) = r.cosine * x - r.sine * y;
        PV_CELL(a, q, i) = PV_CELL(a, i, q) = r.sine * x + r.cosine * y;
    }
    pv_dense_rotate(right, p, q, r);
    return true;
}

static int64_t pv_dense_sweeps(pv_dense a, pv_dense right, bool symmetric, int limit) {
    for (int step = 1; step <= limit; ++step) {
        bool changed = false;
        for (int64_t p = 0; p < a.cols; ++p) {
            for (int64_t q = p + 1; q < a.cols; ++q)
                changed |= symmetric ? pv_dense_symmetric_pair(a, right, p, q)
                                     : pv_dense_jacobi_pair(a, right, p, q);
        }
        if (!changed)
            return step;
    }
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_CONVERGENCE, a.line);
    return 0;
}

static void pv_dense_complete(pv_dense a, int64_t j) {
    int64_t axis = 0;
    double best = INFINITY;
    for (int64_t i = 0; i < a.rows; ++i) {
        double weight = 0.0;
        for (int64_t k = 0; k < j; ++k)
            weight += PV_CELL(a, i, k) * PV_CELL(a, i, k);
        if (weight < best) {
            axis = i;
            best = weight;
        }
        PV_CELL(a, i, j) = 0.0;
    }
    PV_CELL(a, axis, j) = 1.0;
    for (int pass = 0; pass < 2; ++pass) {
        for (int64_t k = 0; k < j; ++k) {
            double proj = pv_dense_dot(a, k, j);
            for (int64_t i = 0; i < a.rows; ++i)
                PV_CELL(a, i, j) -= proj * PV_CELL(a, i, k);
        }
    }
    double length = sqrt(pv_dense_dot(a, j, j));
    if (length == 0.0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_CONVERGENCE, a.line);
    for (int64_t i = 0; i < a.rows; ++i)
        PV_CELL(a, i, j) /= length;
}

static int64_t pv_dense_singular_columns(pv_dense a, pv_dense right, double *s, double scale) {
    double peak = 0.0;
    for (int64_t j = 0; j < a.cols; ++j) {
        s[j] = sqrt(pv_dense_dot(a, j, j));
        peak = fmax(peak, s[j]);
    }
    double cutoff = peak * (double)a.rows * DBL_EPSILON;
    int64_t rank = 0;
    for (int64_t j = 0; j < a.cols; ++j) {
        int64_t best = j;
        for (int64_t k = j + 1; k < a.cols; ++k)
            if (s[k] > s[best])
                best = k;
        double tmp = s[best];
        s[best] = s[j];
        s[j] = tmp;
        pv_dense_swap_cols(a, best, j);
        pv_dense_swap_cols(right, best, j);
        if (s[j] > cutoff) {
            for (int64_t i = 0; i < a.rows; ++i)
                PV_CELL(a, i, j) /= s[j];
            s[j] = pv_dense_finite(s[j] * scale, a.line);
            ++rank;
        } else {
            pv_dense_complete(a, j);
            s[j] = 0.0;
        }
    }
    return rank;
}
typedef struct {
    pv_dense u, vt;
    double *s;
    int64_t rank, sweeps;
} pv_spectrum;

static pv_spectrum pv_dense_decompose(pv_dense a, double *s) {
    bool wide = a.rows < a.cols;
    if (wide)
        a = pv_dense_transpose(a);
    double scale = pv_dense_scale(a);
    pv_dense right = pv_dense_identity(a.cols, a.line);
    int64_t sweeps = pv_dense_sweeps(a, right, false, 64);
    int64_t rank = pv_dense_singular_columns(a, right, s, scale);
    pv_dense u = wide ? right : a;
    pv_dense vt = pv_dense_transpose(wide ? a : right);
    return (pv_spectrum){u, vt, s, rank, sweeps};
}

static prpl_val_t pv_dense_svd(prpl_val_t input, int64_t n, int64_t m, int line) {
    int64_t size = n < m ? n : m;
    prpl_val_t u = pv_dense_output(n, size, line), vt = pv_dense_output(size, m, line);
    prpl_val_t s = pv_num_alloc(PV_FLOAT, size, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_spectrum d = pv_dense_decompose(pv_dense_read(input, n, m, line), s.as.list->numbers);
    pv_dense_write(u, d.u);
    pv_dense_write(vt, d.vt);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "u", u);
    pv_rec_set_mut(result.as.rec, "s", s);
    pv_rec_set_mut(result.as.rec, "vt", vt);
    pv_rec_set_mut(result.as.rec, "rank", pv_int(d.rank));
    pv_rec_set_mut(result.as.rec, "sweeps", pv_int(d.sweeps));
    return result;
}

static void pv_dense_fit(pv_spectrum d, const double *b, double *x) {
    memset(x, 0, (size_t)d.vt.cols * sizeof(double));
    for (int64_t j = 0; j < d.rank; ++j) {
        double projection = 0.0;
        for (int64_t i = 0; i < d.u.rows; ++i)
            projection += b[i] * PV_CELL(d.u, i, j);
        double weight = pv_dense_finite(projection / d.s[j], d.u.line);
        for (int64_t i = 0; i < d.vt.cols; ++i)
            x[i] = pv_dense_finite(x[i] + weight * PV_CELL(d.vt, j, i), d.u.line);
    }
}

static double pv_dense_residual(prpl_val_t input, double *b, const double *x, int64_t n, int64_t m,
                                int line) {
    // All entries were checked before the SVD overwrote its private copy.
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t row = pv_at(input.as.list, i);
        double fitted = 0.0;
        for (int64_t j = 0; j < m; ++j)
            fitted += pv_at(row.as.list, j).as.f * x[j];
        b[i] = pv_dense_finite(fitted - b[i], line);
    }
    return pv_dense_norm(b, n, 1, line);
}

static prpl_val_t pv_dense_lstsq(const prpl_val_t *args, int64_t n, int64_t m, int line) {
    prpl_val_t x = pv_num_alloc(PV_FLOAT, m, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    double *b = pv_signal_input(args[1], n);
    if (!b) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    }
    double *s = prpl_rt_alloc_raw((size_t)(n < m ? n : m) * sizeof(double));
    pv_spectrum d = pv_dense_decompose(pv_dense_read(args[0], n, m, line), s);
    pv_dense_fit(d, b, x.as.list->numbers);
    double residual = pv_dense_residual(args[0], b, x.as.list->numbers, n, m, line);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "solution", x);
    pv_rec_set_mut(result.as.rec, "residual", pv_float(residual));
    pv_rec_set_mut(result.as.rec, "rank", pv_int(d.rank));
    pv_rec_set_mut(result.as.rec, "sweeps", pv_int(d.sweeps));
    return result;
}

static void pv_dense_eigen_order(pv_dense a, pv_dense vectors, double *values, double scale) {
    for (int64_t j = 0; j < a.rows; ++j)
        values[j] = PV_CELL(a, j, j);
    for (int64_t j = 0; j < a.rows; ++j) {
        int64_t best = j;
        for (int64_t k = j + 1; k < a.rows; ++k)
            if (values[k] < values[best])
                best = k;
        pv_dense_swap_cols(vectors, j, best);
        double tmp = values[best];
        values[best] = values[j];
        values[j] = pv_dense_finite(tmp * scale, a.line);
    }
}

static prpl_val_t pv_dense_eigh(prpl_val_t input, int64_t n, int line) {
    prpl_val_t vectors = pv_dense_output(n, n, line), values = pv_num_alloc(PV_FLOAT, n, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_dense a = pv_dense_read(input, n, n, line);
    for (int64_t i = 0; i < n; ++i)
        for (int64_t j = 0; j < i; ++j)
            if (PV_CELL(a, i, j) != PV_CELL(a, j, i))
                prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_SYMMETRY, line);
    double scale = pv_dense_scale(a);
    pv_dense right = pv_dense_identity(n, line);
    int64_t sweeps = pv_dense_sweeps(a, right, true, 64);
    pv_dense_eigen_order(a, right, values.as.list->numbers, scale);
    pv_dense_write(vectors, right);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "values", values);
    pv_rec_set_mut(result.as.rec, "vectors", vectors);
    pv_rec_set_mut(result.as.rec, "sweeps", pv_int(sweeps));
    return result;
}
#undef PV_CELL
#endif
