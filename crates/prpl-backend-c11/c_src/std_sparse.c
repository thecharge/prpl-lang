#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    int64_t rows, cols, n;
    int64_t *pointers, *indices;
    double *values;
    int line;
} pv_csr;

typedef struct {
    int64_t row, col, order;
    double value;
} pv_coordinate;

static double pv_csr_finite(double x, int line) {
    if (!isfinite(x))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_RANGE, line);
    return x;
}

static int64_t pv_csr_index(prpl_val_t item) {
    return item.tag == PV_INT && item.as.i >= 0 ? item.as.i : -1;
}

static bool pv_csr_shape(pv_csr *a, prpl_val_t rows, prpl_val_t cols, prpl_val_t data) {
    a->rows = pv_csr_index(rows);
    a->cols = pv_csr_index(cols);
    a->n = pv_signal_size(data);
    return a->rows >= 1 && a->rows <= 1048576 && a->cols >= 1 && a->cols <= 1048576 && a->n >= 0;
}

static int pv_csr_order(const void *lhs, const void *rhs) {
    const pv_coordinate *a = lhs, *b = rhs;
    if (a->row != b->row)
        return a->row < b->row ? -1 : 1;
    if (a->col != b->col)
        return a->col < b->col ? -1 : 1;
    return (a->order > b->order) - (a->order < b->order);
}

static bool pv_csr_coordinates(pv_csr a, const prpl_val_t *args, pv_coordinate *items) {
    for (int64_t i = 0; i < a.n; ++i) {
        int64_t row = pv_csr_index(pv_at(args[2].as.list, i));
        int64_t col = pv_csr_index(pv_at(args[3].as.list, i));
        prpl_val_t value = pv_at(args[4].as.list, i);
        if (row < 0 || row >= a.rows || col < 0 || col >= a.cols || value.tag != PV_FLOAT ||
            !isfinite(value.as.f))
            return false;
        items[i] = (pv_coordinate){row, col, i, value.as.f};
    }
    return true;
}

static int64_t pv_csr_merge(pv_csr a, pv_coordinate *items) {
    qsort(items, (size_t)a.n, sizeof(*items), pv_csr_order);
    int64_t count = 0;
    memset(a.pointers, 0, (size_t)(a.rows + 1) * sizeof(int64_t));
    for (int64_t i = 0; i < a.n; ++i) {
        pv_coordinate e = items[i];
        if (i > 0 && items[i - 1].row == e.row && items[i - 1].col == e.col)
            a.values[count - 1] = pv_csr_finite(a.values[count - 1] + e.value, a.line);
        else {
            ++a.pointers[e.row + 1];
            a.indices[count] = e.col;
            a.values[count++] = e.value;
        }
    }
    for (int64_t i = 0; i < a.rows; ++i)
        a.pointers[i + 1] += a.pointers[i];
    return count;
}

static prpl_val_t pv_csr_build(const prpl_val_t *args, int line) {
    pv_csr a = {.line = line};
    if (!pv_csr_shape(&a, args[0], args[1], args[4]) || pv_signal_size(args[2]) != a.n ||
        pv_signal_size(args[3]) != a.n)
        return pv_signal_error(PRPL_MSG_SPARSE_INPUT, line);
    prpl_val_t pointers = pv_num_alloc(PV_INT, a.rows + 1, line);
    prpl_val_t indices = pv_num_alloc(PV_INT, a.n, line);
    prpl_val_t data = pv_num_alloc(PV_FLOAT, a.n, line);
    a.pointers = pointers.as.list->integers->values;
    a.indices = a.n ? indices.as.list->integers->values : NULL;
    a.values = data.as.list->numbers;
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_coordinate *items = prpl_rt_alloc_raw((size_t)(a.n ? a.n : 1) * sizeof(*items));
    if (!pv_csr_coordinates(a, args, items)) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SPARSE_INPUT, line);
    }
    int64_t count = pv_csr_merge(a, items);
    prpl_arena_rewind(mark);
    indices.as.list->len = count;
    if (a.n)
        indices.as.list->integers->len = count;
    data.as.list->len = count;
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "rows", args[0]);
    pv_rec_set_mut(result.as.rec, "cols", args[1]);
    pv_rec_set_mut(result.as.rec, "indptr", pointers);
    pv_rec_set_mut(result.as.rec, "indices", indices);
    pv_rec_set_mut(result.as.rec, "data", data);
    return result;
}

static bool pv_csr_offsets(pv_csr *a, prpl_val_t pointers) {
    if (!pv_num_list(pointers) || pointers.as.list->len != a->rows + 1)
        return false;
    a->pointers = prpl_rt_alloc_raw((size_t)(a->rows + 1) * sizeof(int64_t));
    int64_t previous = 0;
    for (int64_t i = 0; i <= a->rows; ++i) {
        int64_t value = pv_csr_index(pv_at(pointers.as.list, i));
        if (value < previous || value > a->n)
            return false;
        a->pointers[i] = value;
        previous = value;
    }
    return a->pointers[0] == 0 && previous == a->n;
}

static bool pv_csr_read(pv_csr *a, prpl_val_t input) {
    if (!pv_csr_offsets(a, pv_rec_get_field(input, "indptr")))
        return false;
    prpl_val_t cols = pv_rec_get_field(input, "indices");
    if (pv_signal_size(cols) != a->n)
        return false;
    a->indices = prpl_rt_alloc_raw((size_t)(a->n ? a->n : 1) * sizeof(int64_t));
    for (int64_t i = 0; i < a->rows; ++i) {
        int64_t last = -1;
        for (int64_t j = a->pointers[i]; j < a->pointers[i + 1]; ++j) {
            int64_t col = pv_csr_index(pv_at(cols.as.list, j));
            if (col <= last || col >= a->cols)
                return false;
            a->indices[j] = col;
            last = col;
        }
    }
    a->values = pv_signal_input(pv_rec_get_field(input, "data"), a->n);
    return a->values != NULL;
}

static void pv_csr_product(pv_csr a, const double *x, double *out) {
    for (int64_t i = 0; i < a.rows; ++i) {
        double total = 0.0;
        for (int64_t j = a.pointers[i]; j < a.pointers[i + 1]; ++j) {
            volatile double term = a.values[j] * x[a.indices[j]];
            total += term;
        }
        out[i] = pv_csr_finite(total, a.line);
    }
}

static double pv_csr_element(pv_csr a, int64_t row, int64_t col) {
    int64_t lo = a.pointers[row], hi = a.pointers[row + 1];
    while (lo < hi) {
        int64_t j = lo + (hi - lo) / 2;
        if (a.indices[j] < col)
            lo = j + 1;
        else
            hi = j;
    }
    return lo < a.pointers[row + 1] && a.indices[lo] == col ? a.values[lo] : 0.0;
}

static void pv_csr_diagonal(pv_csr a, double *diagonal) {
    for (int64_t i = 0; i < a.rows; ++i) {
        diagonal[i] = 0.0;
        for (int64_t j = a.pointers[i]; j < a.pointers[i + 1]; ++j) {
            int64_t col = a.indices[j];
            if (i == col)
                diagonal[i] = a.values[j];
            else if (pv_csr_element(a, col, i) != a.values[j])
                prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_BREAKDOWN, a.line);
        }
        if (diagonal[i] <= 0.0)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_BREAKDOWN, a.line);
    }
}

typedef struct {
    double *diagonal, *residual, *scaled, *direction, *product;
    double previous;
} pv_cg_state;

static double pv_csr_dot(pv_csr a, const double *x, const double *y) {
    double total = 0.0;
    for (int64_t i = 0; i < a.rows; ++i) {
        volatile double term = x[i] * y[i];
        total += term;
    }
    return pv_csr_finite(total, a.line);
}

static double pv_cg_direction(pv_csr a, pv_cg_state *s) {
    for (int64_t i = 0; i < a.rows; ++i)
        s->scaled[i] = pv_csr_finite(s->residual[i] / s->diagonal[i], a.line);
    double weight = pv_csr_dot(a, s->residual, s->scaled);
    if (weight <= 0.0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_BREAKDOWN, a.line);
    double beta = s->previous == 0.0 ? 0.0 : pv_csr_finite(weight / s->previous, a.line);
    for (int64_t i = 0; i < a.rows; ++i) {
        volatile double term = beta * s->direction[i];
        s->direction[i] = pv_csr_finite(s->scaled[i] + term, a.line);
    }
    s->previous = weight;
    return weight;
}

static void pv_cg_step(pv_csr a, pv_cg_state *s, double *x) {
    double weight = pv_cg_direction(a, s);
    pv_csr_product(a, s->direction, s->product);
    double curvature = pv_csr_dot(a, s->direction, s->product);
    if (curvature <= 0.0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_BREAKDOWN, a.line);
    double step = pv_csr_finite(weight / curvature, a.line);
    for (int64_t i = 0; i < a.rows; ++i) {
        volatile double dx = step * s->direction[i], dr = step * s->product[i];
        x[i] = pv_csr_finite(x[i] + dx, a.line);
        s->residual[i] = pv_csr_finite(s->residual[i] - dr, a.line);
    }
}

static int64_t pv_cg_solve(pv_csr a, const double *b, double rtol, int64_t limit, double *x,
                           double *actual) {
    size_t bytes = (size_t)a.rows * sizeof(double);
    pv_cg_state s = {.diagonal = prpl_rt_alloc_raw(bytes)};
    pv_csr_diagonal(a, s.diagonal);
    memset(x, 0, bytes);
    *actual = pv_csr_finite(pv_scaled_norm(b, a.rows, 1), a.line);
    if (*actual == 0.0)
        return 0;
    double target = *actual * rtol;
    s.residual = prpl_rt_alloc_raw(bytes);
    s.scaled = prpl_rt_alloc_raw(bytes);
    s.direction = prpl_rt_alloc_raw(bytes);
    s.product = prpl_rt_alloc_raw(bytes);
    memcpy(s.residual, b, bytes);
    memset(s.direction, 0, bytes);
    for (int64_t k = 1; k <= limit; ++k) {
        pv_cg_step(a, &s, x);
        if (pv_csr_finite(pv_scaled_norm(s.residual, a.rows, 1), a.line) > target)
            continue;
        pv_csr_product(a, x, s.product);
        for (int64_t i = 0; i < a.rows; ++i)
            s.residual[i] = pv_csr_finite(b[i] - s.product[i], a.line);
        *actual = pv_csr_finite(pv_scaled_norm(s.residual, a.rows, 1), a.line);
        if (*actual <= target)
            return k;
        s.previous = 0.0;
    }
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPARSE_CONVERGENCE, a.line);
    return 0;
}

static bool pv_csr_operands(pv_csr *a, const prpl_val_t *args, bool solve) {
    if (args[0].tag != PV_REC ||
        !pv_csr_shape(a, pv_rec_get_field(args[0], "rows"), pv_rec_get_field(args[0], "cols"),
                      pv_rec_get_field(args[0], "data")) ||
        pv_signal_size(args[1]) != a->cols)
        return false;
    return !solve || (a->rows == a->cols && args[2].tag == PV_FLOAT && isfinite(args[2].as.f));
}

static bool pv_csr_controls(pv_csr a, double rtol, int64_t limit) {
    return rtol > 0.0 && rtol < 1.0 && limit >= 1 && limit <= 65536 &&
           limit <= 67108864 / (a.rows + a.n);
}

static prpl_val_t pv_std_sparse(const char *method, int argc, const prpl_val_t *args, int line) {
    if (strcmp(method, "csr") == 0 && argc == 5)
        return pv_csr_build(args, line);
    bool solve = strcmp(method, "cg") == 0 && argc == 4;
    if (!solve && !(strcmp(method, "matvec") == 0 && argc == 2))
        return pv_signal_error(PRPL_MSG_SPARSE_INPUT, line);
    pv_csr a = {.line = line};
    if (!pv_csr_operands(&a, args, solve))
        return pv_signal_error(PRPL_MSG_SPARSE_INPUT, line);
    prpl_val_t out = pv_num_alloc(PV_FLOAT, a.rows, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    const double *b = pv_signal_input(args[1], a.cols);
    if (!b || !pv_csr_read(&a, args[0])) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SPARSE_INPUT, line);
    }
    if (!solve) {
        pv_csr_product(a, b, out.as.list->numbers);
        prpl_arena_rewind(mark);
        return out;
    }
    int64_t limit = pv_csr_index(args[3]);
    double rtol = args[2].as.f, actual;
    if (!pv_csr_controls(a, rtol, limit)) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SPARSE_CONTROL, line);
    }
    int64_t k = pv_cg_solve(a, b, rtol, limit, out.as.list->numbers, &actual);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "solution", out);
    pv_rec_set_mut(result.as.rec, "iterations", pv_int(k));
    pv_rec_set_mut(result.as.rec, "residual", pv_float(actual));
    return result;
}
#endif
