#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
// Contiguous private storage. No input aliases any output or scratch row.
typedef struct {
    int64_t rows, cols;
    double *values;
    int line;
} pv_dense;
#define PV_CELL(a, i, j) ((a).values[(i) * (a).cols + (j)])

static double pv_dense_finite(double x, int line) {
    if (!isfinite(x))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_RANGE, line);
    return x;
}

static double pv_scaled_norm(const double *x, int64_t n, int64_t stride) {
    double scale = 0.0, sum = 1.0;
    for (int64_t i = 0; i < n; ++i) {
        double value = fabs(x[i * stride]);
        if (value > scale) {
            double ratio = scale / value;
            sum = 1.0 + sum * ratio * ratio;
            scale = value;
        } else if (value > 0.0) {
            double ratio = value / scale;
            sum += ratio * ratio;
        }
    }
    return scale * sqrt(sum);
}

static double pv_dense_norm(const double *x, int64_t n, int64_t stride, int line) {
    return pv_dense_finite(pv_scaled_norm(x, n, stride), line);
}

static prpl_val_t pv_dense_vector_norm(prpl_val_t v, int line) {
    int64_t n = pv_signal_size(v);
    if (n < 0)
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    const double *x = pv_signal_input(v, n);
    if (!x) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    }
    double result = pv_dense_norm(x, n, 1, line);
    prpl_arena_rewind(mark);
    return pv_float(result);
}

static pv_dense pv_dense_new(int64_t rows, int64_t cols, int line) {
    size_t bytes = (size_t)(rows * cols) * sizeof(double);
    double *data = prpl_rt_alloc_raw(bytes);
    memset(data, 0, bytes);
    return (pv_dense){rows, cols, data, line};
}

static pv_dense pv_dense_read(prpl_val_t input, int64_t n, int64_t m, int line) {
    pv_dense a = pv_dense_new(n, m, line);
    for (int64_t i = 0; i < n; ++i)
        if (!pv_signal_copy(pv_at(input.as.list, i), &PV_CELL(a, i, 0), m))
            prpl_fault(PRPL_CODE_F009, PRPL_MSG_LINEAR_INPUT, line);
    return a;
}

static prpl_val_t pv_dense_output(int64_t n, int64_t m, int line) {
    prpl_val_t result = {.tag = PV_LIST, .as.list = pv_list_alloc(n)};
    for (int64_t i = 0; i < n; ++i)
        result.as.list->items[result.as.list->len++] = pv_num_alloc(PV_FLOAT, m, line);
    return result;
}

static void pv_dense_write(prpl_val_t out, pv_dense a) {
    for (int64_t i = 0; i < out.as.list->len; ++i)
        memcpy(out.as.list->items[i].as.list->numbers, &PV_CELL(a, i, 0),
               (size_t)a.cols * sizeof(double));
}

static int64_t pv_dense_pivot(pv_dense a, int64_t k) {
    int64_t best = k;
    for (int64_t i = k + 1; i < a.rows; ++i)
        if (fabs(PV_CELL(a, i, k)) > fabs(PV_CELL(a, best, k)))
            best = i;
    if (best != k) {
        for (int64_t j = 0; j < a.cols; ++j) {
            double save = PV_CELL(a, k, j);
            PV_CELL(a, k, j) = PV_CELL(a, best, j);
            PV_CELL(a, best, j) = save;
        }
    }
    return best;
}

static void pv_dense_eliminate(pv_dense a, int64_t k, double *b) {
    for (int64_t i = k + 1; i < a.rows; ++i) {
        double factor = PV_CELL(a, i, k) / PV_CELL(a, k, k);
        PV_CELL(a, i, k) = factor;
        for (int64_t j = k + 1; j < a.cols; ++j)
            PV_CELL(a, i, j) =
                pv_dense_finite(PV_CELL(a, i, j) - factor * PV_CELL(a, k, j), a.line);
        if (b)
            b[i] = pv_dense_finite(b[i] - factor * b[k], a.line);
    }
}

static void pv_dense_solve(pv_dense a, double *b) {
    for (int64_t k = 0; k < a.rows; ++k) {
        int64_t best = pv_dense_pivot(a, k);
        double temp = b[k];
        b[k] = b[best];
        b[best] = temp;
        if (PV_CELL(a, k, k) == 0.0)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_SINGULAR, a.line);
        pv_dense_eliminate(a, k, b);
    }
    for (int64_t i = a.rows - 1; i >= 0; --i) {
        double value = b[i];
        for (int64_t j = i + 1; j < a.cols; ++j)
            value -= PV_CELL(a, i, j) * b[j];
        b[i] = pv_dense_finite(value / PV_CELL(a, i, i), a.line);
    }
}

static double pv_dense_det(pv_dense a) {
    double product = 1.0;
    int exponent = 0;
    for (int64_t k = 0; k < a.cols; ++k) {
        if (pv_dense_pivot(a, k) != k)
            product = -product;
        if (PV_CELL(a, k, k) == 0.0)
            return 0.0;
        int shift, adjust;
        double part = frexp(PV_CELL(a, k, k), &shift);
        product = frexp(product * part, &adjust);
        exponent += shift + adjust;
        pv_dense_eliminate(a, k, NULL);
    }
    return pv_dense_finite(ldexp(product, exponent), a.line);
}

static void pv_dense_cholesky(pv_dense a) {
    for (int64_t i = 0; i < a.rows; ++i) {
        for (int64_t j = 0; j <= i; ++j) {
            double value = PV_CELL(a, i, j);
            if (value != PV_CELL(a, j, i))
                prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_POSITIVE, a.line);
            for (int64_t k = 0; k < j; ++k)
                value -= PV_CELL(a, i, k) * PV_CELL(a, j, k);
            if (i == j) {
                if (pv_dense_finite(value, a.line) <= 0.0)
                    prpl_fault(PRPL_CODE_F002, PRPL_MSG_LINEAR_POSITIVE, a.line);
                PV_CELL(a, i, j) = sqrt(value);
            } else {
                PV_CELL(a, j, i) = 0.0;
                PV_CELL(a, i, j) = pv_dense_finite(value / PV_CELL(a, j, j), a.line);
            }
        }
    }
}
static void pv_dense_reflect(pv_dense a, const double *vector, double tau, int64_t k,
                             int64_t first) {
    if (tau == 0.0)
        return;
    for (int64_t j = first; j < a.cols; ++j) {
        double dot = PV_CELL(a, k, j);
        for (int64_t i = k + 1; i < a.rows; ++i)
            dot += vector[i] * PV_CELL(a, i, j);
        dot = pv_dense_finite(dot * tau, a.line);
        PV_CELL(a, k, j) = pv_dense_finite(PV_CELL(a, k, j) - dot, a.line);
        for (int64_t i = k + 1; i < a.rows; ++i)
            PV_CELL(a, i, j) = pv_dense_finite(PV_CELL(a, i, j) - vector[i] * dot, a.line);
    }
}

static double pv_dense_reflector(pv_dense a, int64_t k, double *v) {
    double length = pv_dense_norm(&PV_CELL(a, k, k), a.rows - k, a.cols, a.line);
    if (length == 0.0)
        return 0.0;
    double sign = PV_CELL(a, k, k) < 0.0 ? -1.0 : 1.0, alpha = PV_CELL(a, k, k) / length;
    for (int64_t i = k + 1; i < a.rows; ++i) {
        v[i] = (PV_CELL(a, i, k) / length) / (alpha + sign);
        PV_CELL(a, i, k) = v[i];
    }
    PV_CELL(a, k, k) = -sign * length;
    double tau = 1.0 + fabs(alpha);
    pv_dense_reflect(a, v, tau, k, k + 1);
    return tau;
}

static prpl_val_t pv_dense_qr(prpl_val_t input, int64_t n, int64_t m, int line) {
    int64_t size = n < m ? n : m;
    prpl_val_t left = pv_dense_output(n, size, line), right = pv_dense_output(size, m, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_dense a = pv_dense_read(input, n, m, line);
    double *v = prpl_rt_alloc_raw((size_t)n * sizeof(double));
    double *tau = prpl_rt_alloc_raw((size_t)size * sizeof(double));
    for (int64_t k = 0; k < size; ++k)
        tau[k] = pv_dense_reflector(a, k, v);
    pv_dense q = pv_dense_new(n, size, line);
    for (int64_t k = size - 1; k >= 0; --k) {
        PV_CELL(q, k, k) = 1.0;
        for (int64_t i = k + 1; i < n; ++i) {
            v[i] = PV_CELL(a, i, k);
            PV_CELL(a, i, k) = 0.0;
        }
        pv_dense_reflect(q, v, tau[k], k, k);
    }
    pv_dense_write(left, q);
    pv_dense_write(right, a);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "q", left);
    pv_rec_set_mut(result.as.rec, "r", right);
    return result;
}

static prpl_val_t pv_dense_square(const char *op, const prpl_val_t *args, int64_t n, int line) {
    prpl_val_t out = pv_null();
    if (!strcmp(op, "solve")) {
        out = pv_num_alloc(PV_FLOAT, n, line);
        if (!pv_signal_copy(args[1], out.as.list->numbers, n))
            return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    } else if (!strcmp(op, "cholesky"))
        out = pv_dense_output(n, n, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_dense a = pv_dense_read(args[0], n, n, line);
    if (!strcmp(op, "solve"))
        pv_dense_solve(a, out.as.list->numbers);
    else if (!strcmp(op, "cholesky")) {
        pv_dense_cholesky(a);
        pv_dense_write(out, a);
    } else
        out = pv_float(pv_dense_det(a));
    prpl_arena_rewind(mark);
    return out;
}

static prpl_val_t pv_dense_eigh(prpl_val_t, int64_t, int);
static prpl_val_t pv_dense_svd(prpl_val_t, int64_t, int64_t, int);
static prpl_val_t pv_dense_lstsq(const prpl_val_t *, int64_t, int64_t, int);

static bool pv_dense_allowed(int64_t n, int64_t m) {
    return m >= 1 && m <= 1024 && n * m * (n < m ? n : m) <= 67108864;
}

static prpl_val_t pv_std_linalg(const char *op, int argc, const prpl_val_t *args, int line) {
    if (argc != (!strcmp(op, "solve") || !strcmp(op, "lstsq") ? 2 : 1))
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    if (!strcmp(op, "norm"))
        return pv_dense_vector_norm(args[0], line);
    int64_t n = pv_signal_size(args[0]);
    if (n < 1 || n > 1024)
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    int64_t m = pv_signal_size(pv_at(args[0].as.list, 0));
    if (!pv_dense_allowed(n, m))
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    if (!strcmp(op, "qr"))
        return pv_dense_qr(args[0], n, m, line);
    if (!strcmp(op, "svd"))
        return pv_dense_svd(args[0], n, m, line);
    if (!strcmp(op, "lstsq"))
        return pv_dense_lstsq(args, n, m, line);
    if (n != m)
        return pv_signal_error(PRPL_MSG_LINEAR_INPUT, line);
    if (!strcmp(op, "eigh"))
        return pv_dense_eigh(args[0], n, line);
    return pv_dense_square(op, args, n, line);
}
#undef PV_CELL
#endif
