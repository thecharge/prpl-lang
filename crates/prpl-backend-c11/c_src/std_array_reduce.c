/* One logical axis per reduction. No temporary array per lane. */
#if !defined(PRPL_EMBEDDED_NO_STD)
typedef enum {
    PV_RED_NONE,
    PV_RED_SUM,
    PV_RED_MEAN,
    PV_RED_VAR,
    PV_RED_STD,
    PV_RED_MIN,
    PV_RED_MAX,
    PV_RED_ARGMIN,
    PV_RED_ARGMAX,
    PV_RED_CUMSUM
} pv_red_op;

typedef struct {
    const pv_num_t *a;
    const pv_num_t *rhs;
    int64_t base, step, n, correction, column, stride;
    int line;
    pv_red_op op;
} pv_lane;

static pv_red_op pv_red_lookup(const char *op, int argc) {
    static const struct {
        const char *name;
        int arity;
        pv_red_op op;
    } table[] = {
        {"sum", 2, PV_RED_SUM},       {"mean", 2, PV_RED_MEAN},     {"var", 3, PV_RED_VAR},
        {"std", 3, PV_RED_STD},       {"min", 2, PV_RED_MIN},       {"max", 2, PV_RED_MAX},
        {"argmin", 2, PV_RED_ARGMIN}, {"argmax", 2, PV_RED_ARGMAX}, {"cumsum", 2, PV_RED_CUMSUM},
    };
    for (size_t i = 0; i < sizeof(table) / sizeof(*table); i++)
        if (argc == table[i].arity && !strcmp(op, table[i].name))
            return table[i].op;
    return PV_RED_NONE;
}

static prpl_val_t pv_lane_at(const pv_lane *lane, int64_t i) {
    return pv_num_item(lane->a, lane->base + i * lane->step);
}

static bool pv_num_prefer(prpl_val_t x, prpl_val_t best, bool minimum, bool position) {
    if (x.tag == PV_INT)
        return minimum ? x.as.i < best.as.i : x.as.i > best.as.i;
    if (isnan(best.as.f))
        return false;
    if (isnan(x.as.f))
        return true;
    if (!position && x.as.f == 0.0 && best.as.f == 0.0)
        return !!signbit(x.as.f) == minimum;
    return minimum ? x.as.f < best.as.f : x.as.f > best.as.f;
}

static prpl_val_t pv_lane_extreme(const pv_lane *lane) {
    bool minimum = lane->op == PV_RED_MIN || lane->op == PV_RED_ARGMIN;
    bool position = lane->op == PV_RED_ARGMIN || lane->op == PV_RED_ARGMAX;
    prpl_val_t best = pv_lane_at(lane, 0);
    int64_t index = 0;
    for (int64_t i = 1; i < lane->n; i++) {
        prpl_val_t x = pv_lane_at(lane, i);
        if (pv_num_prefer(x, best, minimum, position)) {
            best = x;
            index = i;
        }
    }
    return position ? pv_int(index) : best;
}

static bool pv_sum_flat(const pv_num_t *a) {
    return a->kind == PV_FLOAT && !a->packing && a->data.tag == PV_LIST && pv_num_contiguous(a);
}

/* A contiguous logical lane can start inside a larger backing list. Check the
 * actual storage interval before using the unboxed pointer for this leaf. */
static const double *pv_sum_values(const pv_lane *lane, int64_t start, int64_t n) {
    const pv_num_t *a = lane->a;
    if (lane->step != 1 || !pv_sum_flat(a))
        return NULL;
    const prpl_vlist_t *list = a->data.as.list;
    if (!list->numbers || list->packing || a->offset < 0 || a->offset % 8 || lane->base < 0 ||
        start < 0 || n <= 0)
        return NULL;
    int64_t offset = a->offset / 8;
    if (offset > list->len || lane->base > list->len - offset)
        return NULL;
    offset += lane->base;
    if (start > list->len - offset || n > list->len - offset - start)
        return NULL;
    return list->numbers + offset + start;
}

/* Every full subtree ends on a 4096-element block boundary. */
static double pv_lane_sum(const pv_lane *lane, int64_t start, int64_t n, bool variance,
                          double center) {
    if (n > 4096) {
        int64_t left = 4096;
        while (left <= (n - 1) / 2)
            left *= 2;
        double first = pv_lane_sum(lane, start, left, variance, center);
        return first + pv_lane_sum(lane, start + left, n - left, variance, center);
    }
    double sum = 0.0;
    if (!variance && !lane->rhs) {
        const double *values = pv_sum_values(lane, start, n);
        if (values) {
            for (int64_t i = 0; i < n; ++i)
                sum += values[i];
            return sum;
        }
    }
    for (int64_t i = 0; i < n; ++i) {
        double x;
        if (!pv_num_exact(pv_lane_at(lane, start + i), &x))
            prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, lane->line);
        if (lane->rhs) {
            double y = pv_num_item(lane->rhs, lane->column + (start + i) * lane->stride).as.f;
            volatile double term = x * y;
            sum += term;
        } else if (variance) {
            double diff = x - center;
            /* Keep the same two rounding steps as the scalar reference. */
            volatile double term = diff * diff;
            sum += term;
        } else
            sum += x;
    }
    return sum;
}

#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__)
typedef struct {
    const pv_lane *lane;
    bool variance;
    double center;
    int64_t span;
    double partial[64];
} pv_sum_group;

static void pv_sum_part(void *context, size_t index) {
    pv_sum_group *group = context;
    int64_t start = (int64_t)index * group->span;
    int64_t remaining = group->lane->n - start;
    int64_t n = remaining > group->span ? group->span : remaining;
    group->partial[index] = pv_lane_sum(group->lane, start, n, group->variance, group->center);
}
#endif

/* Preserve the scalar tree. Each task evaluates a complete subtree or its final suffix.
 * The split points depend only on the axis length. Only the owners depend on the pool. */
static double pv_lane_total(const pv_lane *lane, bool variance, double center) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__)
    if (prpl_run_lanes && lane->a->kind == PV_FLOAT && lane->n >= 32768) {
        pv_sum_group group = {.lane = lane, .variance = variance, .center = center, .span = 4096};
        size_t limit = sizeof(group.partial) / sizeof(group.partial[0]);
        while ((lane->n - 1) / group.span >= (int64_t)limit)
            group.span *= 2;
        size_t count = 1u + (size_t)((lane->n - 1) / group.span);
        prpl_run_chunks(count, pv_sum_part, &group);
        for (size_t step = 1; step < count; step *= 2)
            for (size_t i = 0; i + step < count; i += 2 * step)
                group.partial[i] += group.partial[i + step];
        return group.partial[0];
    }
#endif
    return pv_lane_sum(lane, 0, lane->n, variance, center);
}

static prpl_val_t pv_lane_result(const pv_lane *lane) {
    pv_red_op op = lane->op;
    if (op == PV_RED_MIN || op == PV_RED_MAX || op == PV_RED_ARGMIN || op == PV_RED_ARGMAX)
        return pv_lane_extreme(lane);
    if (op == PV_RED_SUM && lane->a->kind == PV_INT) {
        int64_t total = 0;
        for (int64_t i = 0; i < lane->n; i++)
            total = prpl_add_i64(total, pv_lane_at(lane, i).as.i, lane->line);
        return pv_int(total);
    }
    double total = pv_lane_total(lane, false, 0.0);
    if (op == PV_RED_SUM)
        return pv_float(total);
    double mean = total / (double)lane->n;
    if (op == PV_RED_MEAN)
        return pv_float(mean);
    double variance = pv_lane_total(lane, true, mean) / (double)(lane->n - lane->correction);
    return pv_float(op == PV_RED_STD ? sqrt(variance) : variance);
}

static void pv_lane_prefix(const pv_lane *lane, prpl_vlist_t *values) {
    int64_t total = 0;
    double sum = 0.0;
    for (int64_t i = 0; i < lane->n; i++) {
        int64_t index = lane->base + i * lane->step;
        prpl_val_t v = pv_lane_at(lane, i);
        if (v.tag == PV_INT) {
            total = prpl_add_i64(total, v.as.i, lane->line);
            pv_num_put(values, index, pv_int(total));
        } else {
            sum += v.as.f;
            pv_num_put(values, index, pv_float(sum));
        }
    }
}

static void pv_lane_dtype(pv_num_t *out, pv_red_op op) {
    if (op == PV_RED_MIN || op == PV_RED_MAX)
        return;
    out->packing = PRPL_WIDE;
    if (op == PV_RED_ARGMIN || op == PV_RED_ARGMAX)
        out->kind = PV_INT;
    else if (op != PV_RED_SUM && op != PV_RED_CUMSUM)
        out->kind = PV_FLOAT;
}

static const char *pv_lane_plan(pv_lane *lane, pv_num_t *out, const prpl_val_t *args) {
    if (args[1].tag != PV_INT || args[1].as.i < 0 || args[1].as.i >= lane->a->rank)
        return PRPL_MSG_ARRAY_BOUNDS;
    int axis = (int)args[1].as.i;
    *out = *lane->a;
    out->offset = 0;
    pv_lane_dtype(out, lane->op);
    lane->n = out->shape[axis];
    if (!lane->n && lane->op != PV_RED_SUM && lane->op != PV_RED_CUMSUM)
        return PRPL_MSG_ARRAY_EMPTY;
    if (lane->op == PV_RED_STD || lane->op == PV_RED_VAR) {
        if (args[2].tag != PV_INT || args[2].as.i < 0 || args[2].as.i >= lane->n)
            return PRPL_MSG_ARRAY_CORRECTION;
        lane->correction = args[2].as.i;
    }
    if (lane->op != PV_RED_CUMSUM) {
        out->rank--;
        for (int i = axis; i < out->rank; i++)
            out->shape[i] = out->shape[i + 1];
    }
    return pv_num_dense(out, lane->line);
}

static void pv_lane_run(pv_lane *lane, pv_num_t *out, int axis) {
    if (!out->count)
        return;
    lane->step = 1;
    for (int i = axis + 1; i < lane->a->rank; i++)
        lane->step *= lane->a->shape[i];
    int64_t count = lane->op == PV_RED_CUMSUM ? out->count / lane->n : out->count;
    for (int64_t i = 0; i < count; i++) {
        lane->base = i / lane->step * lane->n * lane->step + i % lane->step;
        if (lane->op == PV_RED_CUMSUM)
            pv_lane_prefix(lane, out->data.as.list);
        else
            pv_num_put(out->data.as.list, i, pv_lane_result(lane));
    }
}

static prpl_val_t pv_num_order(const char *, int, const prpl_val_t *, int);
static prpl_val_t pv_num_reduce(const char *op, int argc, const prpl_val_t *args, int line) {
    pv_num_t a = {0}, out = {0};
    pv_lane lane = {.a = &a, .op = pv_red_lookup(op, argc), .line = line};
    if (lane.op == PV_RED_NONE)
        return pv_num_order(op, argc, args, line);
    const char *err = pv_num_read(&a, args[0]);
    if (!err)
        err = pv_lane_plan(&lane, &out, args);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    pv_lane_run(&lane, &out, (int)args[1].as.i);
    return pv_num_record(&out, true);
}
#endif
