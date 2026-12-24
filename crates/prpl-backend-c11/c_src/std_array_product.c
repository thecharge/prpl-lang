/* Matrix products use zero-stride batch views and the existing sum tree. */
#if !defined(PRPL_EMBEDDED_NO_STD)
static const char *pv_product_batch(pv_num_t *input, const pv_num_t *out) {
    int64_t dims[PV_NUM_RANK] = {0};
    for (int i = 0; i < out->rank - 2; i++)
        dims[i] = out->shape[i];
    dims[out->rank - 2] = input->shape[input->rank - 2];
    dims[out->rank - 1] = input->shape[input->rank - 1];
    const char *err = pv_num_broadcast(input, pv_num_vector(dims, out->rank));
    if (err)
        return err;
    return pv_num_bounds(input) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static bool pv_product_vectors(const pv_num_t *a, const pv_num_t *b) {
    return a->rank == 1 && b->rank == 1 && a->shape[0] == b->shape[0];
}

static const char *pv_product_plan(pv_num_pair *p, bool dot, int line) {
    pv_num_t *a = &p->a, *b = &p->b, *out = &p->out;
    if (a->kind != b->kind || a->packing != b->packing)
        return PRPL_MSG_ARRAY_RANGE;
    out->kind = a->kind;
    if (dot) {
        if (!pv_product_vectors(a, b))
            return PRPL_MSG_SHAPE_MISMATCH;
        return pv_num_dense(out, line);
    }
    if (a->rank < 2 || b->rank < 2 || a->shape[a->rank - 1] != b->shape[b->rank - 2])
        return PRPL_MSG_SHAPE_MISMATCH;
    pv_num_t x = *a, y = *b;
    x.rank -= 2;
    y.rank -= 2;
    out->rank = x.rank > y.rank ? x.rank : y.rank;
    for (int i = 0; i < out->rank; i++)
        out->shape[i] = 1;
    if (!pv_num_aligned(out, &x) || !pv_num_aligned(out, &y))
        return PRPL_MSG_SHAPE_MISMATCH;
    out->shape[out->rank++] = a->shape[a->rank - 2];
    out->shape[out->rank++] = b->shape[b->rank - 1];
    const char *err = pv_product_batch(a, out);
    if (!err)
        err = pv_product_batch(b, out);
    if (!err)
        err = pv_num_dense(out, line);
    return err;
}

static prpl_val_t pv_product_dot(const pv_lane *lane) {
    if (lane->a->kind == PV_FLOAT)
        return pv_float(pv_lane_total(lane, false, 0.0));
    int64_t total = 0;
    for (int64_t j = 0; j < lane->n; j++) {
        int64_t x = pv_lane_at(lane, j).as.i;
        int64_t y = pv_num_item(lane->rhs, lane->column + j * lane->stride).as.i;
        total = prpl_add_i64(total, prpl_mul_i64(x, y, lane->line), lane->line);
    }
    return pv_int(total);
}

// Accept only a physically packed unit-stride row and column. The signed dot cannot overflow here.
static bool pv_product_bytes(const pv_num_t *a, int64_t n) {
    if (a->rank != 1 || a->shape[0] != n || a->step[0] != 1 || a->offset < 0)
        return false;
    if (a->packing != PRPL_PACK_I8 || !pv_num_list(a->data))
        return false;
    const prpl_vlist_t *list = a->data.as.list;
    return list->packing == PRPL_PACK_I8 && list->packed && list->len >= n &&
           a->offset <= list->len - n;
}

static bool pv_packed_vector_dot(const pv_num_pair *p) {
    const pv_num_t *a = &p->a, *b = &p->b;
    int64_t n = a->shape[0];
    if (n < 16 || n > INT64_MAX / 16384)
        return false;
    if (!pv_product_bytes(a, n) || !pv_product_bytes(b, n))
        return false;
    const int8_t *x = a->data.as.list->packed, *y = b->data.as.list->packed;
    int64_t value = pv_signed_product(x + a->offset, y + b->offset, n);
    pv_num_put(p->out.data.as.list, 0, pv_int(value));
    return true;
}

// A 32 by 16 panel keeps adjacent columns together without changing dot order.
static bool pv_product_flat(const pv_num_t *a) {
    return a->rank == 2 && a->kind == PV_FLOAT && !a->packing && a->count > 0 &&
           !a->data.as.list->packing && a->data.as.list->numbers && pv_num_contiguous(a);
}

#if defined(PRPL_ENABLE_BLIS) && defined(__linux__) && defined(__x86_64__) && !defined(__wasm__)
#include <blis.h>
#include <fenv.h>
/* BLIS may regroup products. With these bounds even the sum of absolute
 * products fits in 52 bits, independent of the order or use of FMA. */
static bool pv_blis_exact(const pv_num_t *a) {
    if (!pv_product_flat(a) || a->shape[0] > 4096 || a->shape[1] > 4096)
        return false;
    const double *data = a->data.as.list->numbers + a->offset / 8;
    for (int64_t i = 0; i < a->count; ++i) {
        double x = data[i];
        if (!(fabs(x) <= 1048576.0) || trunc(x) != x)
            return false;
    }
    return true;
}

/* The pool controls the team size. Never change the library's global configuration. */
static void pv_blis_rows(void *context, size_t index) {
    const pv_num_pair *p = context;
    int64_t first = (int64_t)index * 32;
    int64_t rows = p->a.shape[0] - first;
    int64_t inner = p->a.shape[1], cols = p->b.shape[1];
    if (rows > 32)
        rows = 32;
    double *a = p->a.data.as.list->numbers + p->a.offset / 8 + first * inner;
    double *b = p->b.data.as.list->numbers + p->b.offset / 8;
    double *out = p->out.data.as.list->numbers + first * cols;
    rntm_t team = BLIS_RNTM_INITIALIZER;
    bli_rntm_set_num_threads(1, &team);
    double alpha = 1.0, beta = 0.0;
    bli_dgemm_ex(BLIS_NO_TRANSPOSE, BLIS_NO_TRANSPOSE, rows, cols, inner, &alpha, a, inner, 1, b,
                 cols, 1, &beta, out, cols, 1, NULL, &team);
    for (int64_t i = 0; i < rows * cols; ++i)
        if (out[i] == 0.0)
            out[i] = 0.0;
}

static bool pv_product_blis(pv_num_pair *p) {
    if (prpl_credit || g_prpl_mem || g_prpl_global_budget >= 0 || fegetround() != FE_TONEAREST)
        return false;
    if (!pv_blis_exact(&p->a) || !pv_blis_exact(&p->b))
        return false;
    size_t count = ((size_t)p->a.shape[0] + 31) / 32;
    if (count > 1 && prpl_run_lanes)
        prpl_run_lanes(count, pv_blis_rows, p);
    else
        for (size_t i = 0; i < count; ++i)
            pv_blis_rows(p, i);
    return true;
}
#endif

typedef struct {
    _Alignas(64) double values[32][16];
} pv_matrix_panel;

static void pv_product_pack(const pv_num_pair *p, int64_t first, int64_t start,
                            pv_matrix_panel *panel) {
    const int64_t cols = p->b.shape[1], inner = p->a.shape[1];
    const double *right = p->b.data.as.list->numbers + p->b.offset / 8;
    const int64_t width = cols - first < 16 ? cols - first : 16;
    const int64_t depth = inner - start < 32 ? inner - start : 32;
    for (int64_t k = 0; k < depth; ++k)
        memcpy(panel->values[k], right + (start + k) * cols + first,
               (size_t)width * sizeof(double));
}

static void pv_product_rows(const pv_num_pair *p, int64_t first, int64_t start,
                            const pv_matrix_panel *panel) {
    const int64_t rows = p->a.shape[0], cols = p->b.shape[1], inner = p->a.shape[1];
    const double *left = p->a.data.as.list->numbers + p->a.offset / 8;
    double *out = p->out.data.as.list->numbers;
    const int64_t width = cols - first < 16 ? cols - first : 16;
    const int64_t depth = inner - start < 32 ? inner - start : 32;
    for (int64_t i = 0; i < rows; ++i) {
        double *dst = out + i * cols + first;
        for (int64_t k = 0; k < depth; ++k) {
            double x = left[i * inner + start + k];
            for (int64_t j = 0; j < width; ++j) {
                volatile double term = x * panel->values[k][j];
                dst[j] += term;
            }
        }
    }
}

static bool pv_product_blocked(const pv_num_pair *p) {
    if (!pv_product_flat(&p->a) || !pv_product_flat(&p->b) || p->a.shape[1] > 4096)
        return false;
    memset(p->out.data.as.list->numbers, 0, (size_t)p->out.count * sizeof(double));
    pv_matrix_panel panel;
    for (int64_t j = 0; j < p->b.shape[1]; j += 16)
        for (int64_t k = 0; k < p->a.shape[1]; k += 32) {
            pv_product_pack(p, j, k, &panel);
            pv_product_rows(p, j, k, &panel);
        }
    return true;
}

static bool pv_product_measured(const pv_num_pair *p) {
    const int64_t rows = p->a.shape[0], cols = p->b.shape[1], inner = p->a.shape[1];
    return rows >= 16 && rows <= 128 && cols >= 16 && cols <= 128 && inner >= 16 && inner <= 128;
}

typedef enum { PV_MATMUL_SCALAR, PV_MATMUL_PANEL, PV_MATMUL_AUTO } pv_product_mode;

static bool pv_product_use_panel(const pv_num_pair *p, pv_product_mode mode) {
    return mode == PV_MATMUL_PANEL || (mode == PV_MATMUL_AUTO && pv_product_measured(p));
}

static bool pv_product_matrix(pv_num_pair *p, pv_product_mode mode) {
#if defined(PRPL_ENABLE_BLIS) && defined(__linux__) && defined(__x86_64__) && !defined(__wasm__)
    if (mode == PV_MATMUL_AUTO && pv_product_blis(p))
        return true;
#endif
    return pv_product_use_panel(p, mode) && pv_product_blocked(p);
}

static prpl_val_t pv_product_run(bool dot, const prpl_val_t *args, int line, pv_product_mode mode) {
    pv_num_pair p = {0};
    const char *err = pv_num_read(&p.a, args[0]);
    if (!err)
        err = pv_num_read(&p.b, args[1]);
    if (!err)
        err = pv_product_plan(&p, dot, line);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    if (dot && pv_packed_vector_dot(&p))
        return pv_num_record(&p.out, true);
    if (!dot && pv_product_matrix(&p, mode))
        return pv_num_record(&p.out, true);
    int64_t rows = dot ? 1 : p.out.shape[p.out.rank - 2];
    int64_t cols = dot ? 1 : p.out.shape[p.out.rank - 1];
    pv_lane lane = {.a = &p.a,
                    .rhs = &p.b,
                    .n = p.a.shape[p.a.rank - 1],
                    .step = 1,
                    .stride = cols,
                    .line = line};
    for (int64_t k = 0; k < p.out.count; k++) {
        int64_t row = k / cols;
        lane.base = row * lane.n;
        lane.column = (row / rows) * lane.n * cols + k % cols;
        pv_num_put(p.out.data.as.list, k, pv_product_dot(&lane));
    }
    return pv_num_record(&p.out, true);
}
static prpl_val_t pv_num_product(bool dot, const prpl_val_t *args, int line) {
#if defined(__linux__) && defined(__x86_64__) && defined(PRPL_MEM_ENGINE_TREE)
    return pv_product_run(dot, args, line, PV_MATMUL_AUTO);
#else
    return pv_product_run(dot, args, line, PV_MATMUL_SCALAR);
#endif
}
#endif
