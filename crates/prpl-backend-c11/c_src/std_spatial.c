#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    double coordinate;
    int64_t index;
} pv_kd_node;

static int pv_kd_order(const void *lhs, const void *rhs) {
    const pv_kd_node *a = lhs, *b = rhs;
    if (a->coordinate != b->coordinate)
        return a->coordinate < b->coordinate ? -1 : 1;
    return (a->index > b->index) - (a->index < b->index);
}

static void pv_kd_build(pv_dense points, pv_kd_node *order, int64_t n, int64_t axis) {
    if (n <= 1)
        return;
    for (int64_t i = 0; i < n; ++i)
        order[i].coordinate = points.values[order[i].index * points.cols + axis];
    qsort(order, (size_t)n, sizeof(*order), pv_kd_order);
    int64_t mid = n / 2, next = (axis + 1) % points.cols;
    pv_kd_build(points, order, mid, next);
    pv_kd_build(points, order + mid + 1, n - mid - 1, next);
}

static double pv_grid_distance(const double *x, const double *y, int64_t d) {
    double delta[256];
    for (int64_t i = 0; i < d; ++i) {
        delta[i] = x[i] - y[i];
        if (!isfinite(delta[i]))
            return INFINITY;
    }
    return pv_scaled_norm(delta, d, 1);
}

static void pv_kd_search(pv_dense points, const pv_kd_node *order, int64_t n, int64_t axis,
                         const double *q, pv_kd_node *best) {
    if (!n)
        return;
    int64_t mid = n / 2, next = (axis + 1) % points.cols;
    int64_t i = order[mid].index;
    const double *point = points.values + i * points.cols;
    double d = pv_grid_distance(point, q, points.cols);
    if (d < best->coordinate || (d == best->coordinate && i < best->index))
        *best = (pv_kd_node){d, i};
    double gap = q[axis] - point[axis];
    const pv_kd_node *right = order + mid + 1;
    int64_t count = n - mid - 1;
    if (gap < 0.0) {
        pv_kd_search(points, order, mid, next, q, best);
        if (-gap <= best->coordinate)
            pv_kd_search(points, right, count, next, q, best);
    } else {
        pv_kd_search(points, right, count, next, q, best);
        if (gap <= best->coordinate)
            pv_kd_search(points, order, mid, next, q, best);
    }
}

static void pv_kd_queries(pv_dense a, pv_dense b, int64_t *indices, double *distances) {
    pv_kd_node *order = prpl_rt_alloc_raw((size_t)a.rows * sizeof(*order));
    for (int64_t i = 0; i < a.rows; ++i)
        order[i].index = i;
    pv_kd_build(a, order, a.rows, 0);
    for (int64_t j = 0; j < b.rows; ++j) {
        pv_kd_node best = {INFINITY, INT64_MAX};
        pv_kd_search(a, order, a.rows, 0, b.values + j * b.cols, &best);
        if (!isfinite(best.coordinate))
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPATIAL_RANGE, a.line);
        indices[j] = best.index;
        distances[j] = best.coordinate;
    }
}

static void pv_block_distances(pv_dense a, pv_dense b, prpl_val_t out) {
    for (int64_t start = 0; start < a.rows; start += 16) {
        int64_t end = start + 16 < a.rows ? start + 16 : a.rows;
        for (int64_t block = 0; block < b.rows; block += 16) {
            int64_t stop = block + 16 < b.rows ? block + 16 : b.rows;
            for (int64_t i = start; i < end; ++i) {
                double *row = out.as.list->items[i].as.list->numbers;
                for (int64_t j = block; j < stop; ++j) {
                    row[j] = pv_grid_distance(a.values + i * a.cols, b.values + j * b.cols, a.cols);
                    if (!isfinite(row[j]))
                        prpl_fault(PRPL_CODE_F002, PRPL_MSG_SPATIAL_RANGE, a.line);
                }
            }
        }
    }
}

static prpl_val_t pv_std_spatial(const char *method, int argc, const prpl_val_t *args, int line) {
    pv_dense a = {.line = line}, b = {.line = line};
    if (argc != 2 || !pv_grid_shape(&a, args[0]) || !pv_grid_shape(&b, args[1]))
        return pv_signal_error(PRPL_MSG_GRID_INPUT, line);
    bool tree = strcmp(method, "kdtree") == 0;
    if (a.cols != b.cols || a.cols > 256 || a.rows * b.rows * a.cols > PV_SIGNAL_WORK ||
        (!tree && a.rows * b.rows > PV_SIGNAL_LIMIT))
        return pv_signal_error(PRPL_MSG_SPATIAL_SIZE, line);
    prpl_val_t out =
        tree ? pv_num_alloc(PV_FLOAT, b.rows, line) : pv_dense_output(a.rows, b.rows, line);
    prpl_val_t indices = tree ? pv_num_alloc(PV_INT, b.rows, line) : pv_null();
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_grid_read(&a, args[0]);
    pv_grid_read(&b, args[1]);
    if (tree)
        pv_kd_queries(a, b, indices.as.list->integers->values, out.as.list->numbers);
    else
        pv_block_distances(a, b, out);
    prpl_arena_rewind(mark);
    if (!tree)
        return out;
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "indices", indices);
    pv_rec_set_mut(result.as.rec, "distances", out);
    return result;
}
#endif
