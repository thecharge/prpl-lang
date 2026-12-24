#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef enum { PV_REFLECT, PV_MIRROR, PV_NEAREST, PV_WRAP, PV_CONSTANT, PV_INVALID_EDGE } pv_edge;
typedef struct {
    pv_edge edge;
    int64_t radius;
    double *weights;
} pv_gaussian;

static pv_edge pv_edge_mode(const char *mode) {
    if (!strcmp(mode, "reflect"))
        return PV_REFLECT;
    if (!strcmp(mode, "mirror"))
        return PV_MIRROR;
    if (!strcmp(mode, "nearest"))
        return PV_NEAREST;
    if (!strcmp(mode, "wrap"))
        return PV_WRAP;
    if (!strcmp(mode, "constant"))
        return PV_CONSTANT;
    return PV_INVALID_EDGE;
}

static int64_t pv_edge_pixel(pv_edge edge, int64_t i, int64_t n) {
    if (i >= 0 && i < n)
        return i;
    if (edge == PV_CONSTANT)
        return -1;
    if (edge == PV_NEAREST || n == 1)
        return i < 0 ? 0 : n - 1;
    int64_t period = edge == PV_WRAP ? n : 2 * n - (edge == PV_MIRROR ? 2 : 0);
    int64_t k = i % period;
    if (k < 0)
        k += period;
    if (k < n)
        return k;
    return period - k - (edge == PV_REFLECT ? 1 : 0);
}

static bool pv_filter_kernel(pv_gaussian *g, int64_t cells, prpl_val_t sigma, prpl_val_t mode) {
    if (mode.tag != PV_TEXT || sigma.tag != PV_FLOAT || !isfinite(sigma.as.f) || sigma.as.f < 0.0 ||
        sigma.as.f > 64.0)
        return false;
    g->edge = pv_edge_mode(mode.as.s);
    g->radius = (int64_t)(4.0 * sigma.as.f + 0.5);
    int64_t size = 2 * g->radius + 1;
    if (g->edge == PV_INVALID_EDGE || 2 * cells * size > PV_SIGNAL_WORK)
        return false;
    if (!g->radius)
        return true;
    g->weights = prpl_rt_alloc_raw((size_t)size * sizeof(double));
    double sum = 0.0;
    for (int64_t i = 0; i < size; ++i) {
        double t = (double)(i - g->radius) / sigma.as.f;
        g->weights[i] = exp(-0.5 * t * t);
        sum += g->weights[i];
    }
    for (int64_t i = 0; i < size; ++i)
        g->weights[i] /= sum;
    return true;
}

static void pv_filter_pass(pv_dense src, double *dest, int64_t n, int64_t stride, pv_gaussian g) {
    for (int64_t i = 0; i < src.rows * src.cols; ++i) {
        int64_t pos = (i / stride) % n, base = i - pos * stride;
        double total = 0.0;
        for (int64_t j = -g.radius; j <= g.radius; ++j) {
            int64_t k = pv_edge_pixel(g.edge, pos + j, n);
            if (k < 0)
                continue;
            volatile double term = src.values[base + k * stride] * g.weights[j + g.radius];
            total += term;
        }
        if (!isfinite(total))
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_IMAGE_RANGE, src.line);
        dest[i] = total;
    }
}

static void pv_label_visit(pv_dense a, int64_t *labels, int64_t *queue, int64_t *tail, int64_t p,
                           bool diagonal) {
    int64_t row = p / a.cols, col = p % a.cols;
    for (int64_t y = row ? row - 1 : 0; y < a.rows && y <= row + 1; ++y) {
        for (int64_t x = col ? col - 1 : 0; x < a.cols && x <= col + 1; ++x) {
            if (!diagonal && y != row && x != col)
                continue;
            int64_t i = y * a.cols + x;
            if (!labels[i] && a.values[i] != 0.0) {
                labels[i] = labels[p];
                queue[(*tail)++] = i;
            }
        }
    }
}

static int64_t pv_label_fill(pv_dense a, prpl_val_t out, bool diagonal) {
    size_t bytes = (size_t)(a.rows * a.cols) * sizeof(int64_t);
    int64_t *labels = prpl_rt_alloc_raw(bytes), *queue = prpl_rt_alloc_raw(bytes);
    memset(labels, 0, bytes);
    int64_t count = 0;
    for (int64_t i = 0; i < a.rows * a.cols; ++i) {
        if (!a.values[i] || labels[i])
            continue;
        labels[i] = ++count;
        queue[0] = i;
        int64_t tail = 1;
        for (int64_t head = 0; head < tail; ++head)
            pv_label_visit(a, labels, queue, &tail, queue[head], diagonal);
    }
    for (int64_t y = 0; y < a.rows; ++y)
        memcpy(out.as.list->items[y].as.list->integers->values, labels + y * a.cols,
               (size_t)a.cols * sizeof(int64_t));
    return count;
}

static prpl_val_t pv_image_labels(pv_dense a, const prpl_val_t *args) {
    if (args[1].tag != PV_INT || (args[1].as.i != 4 && args[1].as.i != 8))
        return pv_signal_error(PRPL_MSG_IMAGE_CONNECTIVITY, a.line);
    prpl_val_t out = {.tag = PV_LIST, .as.list = pv_list_alloc(a.rows)};
    for (int64_t y = 0; y < a.rows; ++y)
        out.as.list->items[out.as.list->len++] = pv_num_alloc(PV_INT, a.cols, a.line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_grid_read(&a, args[0]);
    int64_t count = pv_label_fill(a, out, args[1].as.i == 8);
    prpl_arena_rewind(mark);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "labels", out);
    pv_rec_set_mut(result.as.rec, "count", pv_int(count));
    return result;
}

static prpl_val_t pv_std_ndimage(const char *method, int argc, const prpl_val_t *args, int line) {
    pv_dense a = {.line = line};
    bool label = !strcmp(method, "label");
    if (argc != (label ? 2 : 3) || !pv_grid_shape(&a, args[0]))
        return pv_signal_error(PRPL_MSG_GRID_INPUT, line);
    if (label)
        return pv_image_labels(a, args);
    prpl_val_t out = pv_dense_output(a.rows, a.cols, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_grid_read(&a, args[0]);
    pv_gaussian g = {0};
    if (!pv_filter_kernel(&g, a.rows * a.cols, args[1], args[2])) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_IMAGE_MODE, line);
    }
    if (g.radius) {
        pv_dense tmp = pv_dense_new(a.rows, a.cols, line);
        pv_filter_pass(a, tmp.values, a.rows, a.cols, g);
        pv_filter_pass(tmp, a.values, a.cols, 1, g);
    }
    pv_dense_write(out, a);
    prpl_arena_rewind(mark);
    return out;
}
#endif
