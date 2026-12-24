/* Sort indices instead of copying strided values. Original positions break equal-key ties. */
#if !defined(PRPL_EMBEDDED_NO_STD)
static int pv_num_key_order(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_INT)
        return (a.as.i > b.as.i) - (a.as.i < b.as.i);
    if (isnan(a.as.f) || isnan(b.as.f))
        return !!isnan(a.as.f) - !!isnan(b.as.f);
    return (a.as.f > b.as.f) - (a.as.f < b.as.f);
}

static bool pv_earlier(const pv_lane *lane, int64_t i, int64_t j) {
    int order = pv_num_key_order(pv_lane_at(lane, i), pv_lane_at(lane, j));
    return order ? order < 0 : i < j;
}

/* Index heap with no recursion, global comparator state or additional allocations. */
static void pv_sift(const pv_lane *lane, int64_t *order, int64_t root, int64_t n) {
    int64_t key = order[root];
    while (root < n / 2) {
        int64_t child = root * 2 + 1;
        if (child + 1 < n && pv_earlier(lane, order[child], order[child + 1]))
            child++;
        if (!pv_earlier(lane, key, order[child]))
            break;
        order[root] = order[child];
        root = child;
    }
    order[root] = key;
}

/* For a long integer lane, use the two halves of each existing slot as
 * independent index arrays. Stable byte passes keep original tie order.
 * The sign bit is biased only for the most significant digit. */
static uint8_t pv_order_digit(const pv_lane *lane, uint32_t i, unsigned shift) {
    uint64_t bits = (uint64_t)pv_lane_at(lane, i).as.i ^ (UINT64_C(1) << 63);
    return (uint8_t)(bits >> shift);
}

static void pv_radix_step(const pv_lane *lane, uint64_t *pairs, unsigned source, unsigned shift) {
    uint32_t offsets[256] = {0};
    for (uint32_t i = 0; i < (uint32_t)lane->n; i++)
        offsets[pv_order_digit(lane, i, shift)]++;
    uint32_t next = 0;
    for (size_t digit = 0; digit < 256; digit++) {
        uint32_t count = offsets[digit];
        offsets[digit] = next;
        next += count;
    }
    unsigned dest = 32 - source;
    uint64_t preserve = (uint64_t)UINT32_MAX << source;
    for (uint32_t i = 0; i < (uint32_t)lane->n; i++) {
        uint32_t index = (uint32_t)(pairs[i] >> source);
        uint32_t slot = offsets[pv_order_digit(lane, index, shift)]++;
        pairs[slot] = (pairs[slot] & preserve) | ((uint64_t)index << dest);
    }
}

static void pv_radix_indices(const pv_lane *lane, uint64_t *pairs) {
    uint64_t first = (uint64_t)pv_lane_at(lane, 0).as.i;
    uint64_t changed = 0;
    for (uint32_t i = 0; i < (uint32_t)lane->n; i++) {
        pairs[i] = i;
        changed |= first ^ (uint64_t)pv_lane_at(lane, i).as.i;
    }
    unsigned source = 0;
    for (unsigned shift = 0; shift < 64; shift += 8) {
        if (!((changed >> shift) & 255))
            continue;
        pv_radix_step(lane, pairs, source, shift);
        source = 32 - source;
    }
    for (uint32_t i = 0; i < (uint32_t)lane->n; i++)
        pairs[i] = (uint32_t)(pairs[i] >> source);
}

static void pv_permutation(const pv_lane *lane, int64_t *order) {
    if (lane->a->kind == PV_INT && lane->n >= 128 && lane->n <= INT32_MAX) {
        pv_radix_indices(lane, (uint64_t *)order);
        return;
    }
    for (int64_t i = 0; i < lane->n; i++)
        order[i] = i;
    for (int64_t i = lane->n / 2; i > 0; i--)
        pv_sift(lane, order, i - 1, lane->n);
    for (int64_t i = lane->n - 1; i > 0; i--) {
        int64_t top = order[0];
        order[0] = order[i];
        order[i] = top;
        pv_sift(lane, order, 0, i);
    }
}

static int64_t *pv_permutation_space(int64_t n, int line) {
    if (!n)
        return NULL;
    if ((uint64_t)n > SIZE_MAX / sizeof(int64_t) || (uint64_t)n > INT64_MAX / sizeof(int64_t)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
        return NULL;
    }
    return prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
}

static int64_t pv_runs(const pv_lane *lane, const int64_t *order, prpl_vlist_t *values,
                       prpl_vlist_t *counts) {
    int64_t runs = 0;
    for (int64_t i = 0; i < lane->n;) {
        prpl_val_t val = pv_lane_at(lane, order[i]);
        int64_t end = i + 1;
        while (end < lane->n && !pv_num_key_order(val, pv_lane_at(lane, order[end])))
            end++;
        if (values) {
            pv_num_put(values, runs, val);
            pv_num_put(counts, runs, pv_int(end - i));
        }
        runs++;
        i = end;
    }
    return runs;
}

static prpl_val_t pv_num_groups(const pv_num_t *a, int line) {
    pv_lane lane = {.a = a, .step = 1, .n = a->count, .line = line};
    int64_t *order = pv_permutation_space(lane.n, line);
    pv_permutation(&lane, order);
    pv_num_t keys = {.rank = 1, .kind = a->kind, .packing = a->packing},
             counts = {.rank = 1, .kind = PV_INT};
    keys.shape[0] = counts.shape[0] = pv_runs(&lane, order, NULL, NULL);
    const char *err = pv_num_dense(&keys, line);
    if (!err)
        err = pv_num_dense(&counts, line);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    pv_runs(&lane, order, keys.data.as.list, counts.data.as.list);
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "values", pv_num_record(&keys, true));
    pv_rec_set_mut(result.as.rec, "counts", pv_num_record(&counts, true));
    return result;
}

static double pv_quantile(const pv_lane *lane, const int64_t *order, double q) {
    prpl_val_t last = pv_lane_at(lane, order[lane->n - 1]);
    if (last.tag == PV_FLOAT && isnan(last.as.f))
        return last.as.f;
    double end, x, y;
    if (!pv_num_exact(pv_int(lane->n - 1), &end))
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, lane->line);
    double pos = q * end;
    int64_t lo = (int64_t)pos;
    double t = pos - (double)lo;
    if (!pv_num_exact(pv_lane_at(lane, order[lo]), &x))
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, lane->line);
    if (!t)
        return x;
    if (!pv_num_exact(pv_lane_at(lane, order[lo + 1]), &y))
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, lane->line);
    if (x == y)
        return x;
    if (!isfinite(x) || !isfinite(y) || !!signbit(x) != !!signbit(y)) {
        volatile double first = x * (1.0 - t);
        volatile double second = y * t;
        return first + second;
    }
    volatile double increment = (y - x) * t;
    return x + increment;
}

typedef struct {
    pv_lane lane;
    pv_num_t out;
    bool quantile, positions;
    double q;
} pv_order_plan;

static const char *pv_order_setup(pv_order_plan *p, const prpl_val_t *args) {
    pv_lane *lane = &p->lane;
    pv_num_t *out = &p->out;
    *out = *lane->a;
    out->offset = 0;
    prpl_val_t axis = args[p->quantile ? 2 : 1];
    if (axis.tag != PV_INT || axis.as.i < 0 || axis.as.i >= out->rank)
        return PRPL_MSG_ARRAY_BOUNDS;
    int dim = (int)axis.as.i;
    lane->n = out->shape[dim];
    if (lane->a->count) {
        lane->step = 1;
        for (int i = dim + 1; i < out->rank; i++)
            lane->step *= out->shape[i];
    }
    if (p->quantile) {
        if (!lane->n)
            return PRPL_MSG_ARRAY_EMPTY;
        if (args[1].tag != PV_FLOAT || !(args[1].as.f >= 0.0 && args[1].as.f <= 1.0))
            return PRPL_MSG_ARRAY_PROBABILITY;
        p->q = args[1].as.f;
        out->rank--;
        for (int i = dim; i < out->rank; i++)
            out->shape[i] = out->shape[i + 1];
        out->kind = PV_FLOAT;
        out->packing = PRPL_WIDE;
    } else if (p->positions) {
        out->kind = PV_INT;
        out->packing = PRPL_WIDE;
    }
    return pv_num_dense(out, lane->line);
}

static void pv_order_run(pv_order_plan *p) {
    if (!p->out.count)
        return;
    pv_lane *lane = &p->lane;
    int64_t *order = pv_permutation_space(lane->n, lane->line);
    prpl_vlist_t *values = p->out.data.as.list;
    for (int64_t k = 0; k < lane->a->count / lane->n; k++) {
        lane->base = k / lane->step * lane->n * lane->step + k % lane->step;
        pv_permutation(lane, order);
        if (p->quantile) {
            pv_num_put(values, k, pv_float(pv_quantile(lane, order, p->q)));
            continue;
        }
        for (int64_t j = 0; j < lane->n; j++) {
            prpl_val_t val = p->positions ? pv_int(order[j]) : pv_lane_at(lane, order[j]);
            pv_num_put(values, lane->base + j * lane->step, val);
        }
    }
}

static bool pv_product_method(const char *op, int argc) {
    return argc == 2 && (!strcmp(op, "dot") || !strcmp(op, "matmul"));
}

static prpl_val_t pv_num_product(bool, const prpl_val_t *, int);
static prpl_val_t pv_num_npy(const char *, int, const prpl_val_t *, int);
static prpl_val_t pv_num_order(const char *op, int argc, const prpl_val_t *args, int line) {
    if (pv_product_method(op, argc))
        return pv_num_product(!strcmp(op, "dot"), args, line);
    bool groups = argc == 1 && !strcmp(op, "unique");
    pv_num_t a = {0};
    pv_order_plan p = {.lane = {.a = &a, .line = line},
                       .positions = argc == 2 && !strcmp(op, "argsort"),
                       .quantile = argc == 3 && !strcmp(op, "quantile")};
    if (!p.positions && !p.quantile && !groups && !(argc == 2 && !strcmp(op, "sort")))
        return pv_num_npy(op, argc, args, line);
    const char *err = pv_num_read(&a, args[0]);
    if (!err && groups)
        return pv_num_groups(&a, line);
    if (!err)
        err = pv_order_setup(&p, args);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    pv_order_run(&p);
    return pv_num_record(&p.out, true);
}
#endif
