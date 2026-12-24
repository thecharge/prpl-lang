/* Binary and unary loops share the checked strided descriptor. */
#if !defined(PRPL_EMBEDDED_NO_STD)
typedef enum {
    NUM_NONE,
    NUM_WHERE,
    NUM_CONCATENATE,
    NUM_STACK,
    NUM_ADD,
    NUM_SUBTRACT,
    NUM_MULTIPLY,
    NUM_DIVIDE,
    NUM_POWER,
    NUM_ABS,
    NUM_SQRT,
    NUM_SIN,
    NUM_COS,
    NUM_EXP,
    NUM_LOG,
    NUM_CLIP,
    NUM_ISNAN,
    NUM_ISFINITE
} pv_num_op;

static pv_num_op pv_num_lookup(const char *op, int argc) {
    static const struct {
        const char *name;
        int arity;
        pv_num_op op;
    } table[] = {
        {"where", 3, NUM_WHERE},       {"concatenate", 3, NUM_CONCATENATE},
        {"stack", 3, NUM_STACK},       {"add", 2, NUM_ADD},
        {"subtract", 2, NUM_SUBTRACT}, {"multiply", 2, NUM_MULTIPLY},
        {"divide", 2, NUM_DIVIDE},     {"power", 2, NUM_POWER},
        {"abs", 1, NUM_ABS},           {"sqrt", 1, NUM_SQRT},
        {"sin", 1, NUM_SIN},           {"cos", 1, NUM_COS},
        {"exp", 1, NUM_EXP},           {"log", 1, NUM_LOG},
        {"clip", 3, NUM_CLIP},         {"isnan", 1, NUM_ISNAN},
        {"isfinite", 1, NUM_ISFINITE},
    };
    for (size_t i = 0; i < sizeof(table) / sizeof(*table); i++)
        if (argc == table[i].arity && !strcmp(op, table[i].name))
            return table[i].op;
    return NUM_NONE;
}

static prpl_val_t pv_num_item(const pv_num_t *a, int64_t index) {
    if (a->data.tag != PV_LIST)
        return a->data;
    return pv_at(a->data.as.list, pv_num_slot(a, index));
}

static const char *pv_num_arg(pv_num_t *a, prpl_val_t value) {
    if (value.tag == PV_FLOAT || value.tag == PV_INT) {
        a->data = value;
        a->kind = value.tag;
        a->count = 1;
        return NULL;
    }
    return pv_num_read(a, value);
}

static const char *pv_num_common(pv_num_t *out, const pv_num_t *a, const pv_num_t *b) {
    const pv_num_t *owner = a;
    if (a->kind != b->kind || a->packing != b->packing) {
        if (a->data.tag != PV_LIST && pv_num_fits(b, a->data))
            owner = b;
        else if (b->data.tag == PV_LIST || !pv_num_fits(a, b->data))
            return PRPL_MSG_ARRAY_RANGE;
    }
    out->kind = owner->kind;
    out->packing = owner->packing;
    return NULL;
}

static bool pv_num_exact(prpl_val_t v, double *out) {
    if (v.tag == PV_FLOAT) {
        *out = v.as.f;
        return true;
    }
    *out = (double)v.as.i;
    return *out < 0x1p63 && (int64_t)*out == v.as.i;
}

static double pv_num_binary_fp(pv_num_op op, double a, double b, bool single) {
    switch (op) {
    case NUM_ADD:
        return single ? (double)((float)a + (float)b) : a + b;
    case NUM_SUBTRACT:
        return single ? (double)((float)a - (float)b) : a - b;
    case NUM_MULTIPLY:
        return single ? (double)((float)a * (float)b) : a * b;
    default:
        return single ? (double)powf((float)a, (float)b) : pow(a, b);
    }
}

static int64_t pv_num_binary_int(pv_num_op op, int64_t a, int64_t b, int line) {
    switch (op) {
    case NUM_ADD:
        return prpl_add_i64(a, b, line);
    case NUM_SUBTRACT:
        return prpl_sub_i64(a, b, line);
    case NUM_MULTIPLY:
        return prpl_mul_i64(a, b, line);
    default:
        return prpl_pow_i64(a, b, line);
    }
}

static prpl_val_t pv_num_divide(prpl_val_t a, prpl_val_t b, int line) {
    double x, y;
    if (!pv_num_exact(a, &x) || !pv_num_exact(b, &y)) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, line);
        return pv_null();
    }
    if (y == 0.0) {
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return pv_null();
    }
    return pv_float(x / y);
}

typedef struct {
    pv_num_t a, b, out;
    prpl_vlist_t *flags;
    pv_num_op op;
} pv_num_pair;

static bool pv_num_aligned(pv_num_t *out, const pv_num_t *a) {
    for (int i = 0; i < a->rank; i++) {
        int pos = out->rank - a->rank + i;
        int64_t n = a->shape[i];
        if (out->shape[pos] == 1)
            out->shape[pos] = n;
        else if (n != 1 && n != out->shape[pos])
            return false;
    }
    return true;
}

static const char *pv_num_align_pair(pv_num_pair *p) {
    pv_num_t *a = &p->a, *b = &p->b, *out = &p->out;
    out->rank = a->rank > b->rank ? a->rank : b->rank;
    if (p->flags && !out->rank)
        out->rank = 1;
    for (int i = 0; i < out->rank; i++)
        out->shape[i] = 1;
    if (p->flags)
        out->shape[out->rank - 1] = p->flags->len;
    if (!pv_num_aligned(out, a) || !pv_num_aligned(out, b))
        return PRPL_MSG_SHAPE_MISMATCH;
    prpl_val_t shape = pv_num_vector(out->shape, out->rank);
    const char *err = pv_num_broadcast(a, shape);
    if (!err)
        err = pv_num_broadcast(b, shape);
    if (err)
        return err;
    if (p->op == NUM_DIVIDE) {
        out->kind = PV_FLOAT;
        return NULL;
    }
    return pv_num_common(out, a, b);
}

static const char *pv_num_pair_plan(pv_num_pair *p, const prpl_val_t *args, int line) {
    if (p->op == NUM_WHERE) {
        if (!pv_num_list(args[0]))
            return PRPL_MSG_ARRAY_ELEMENTS;
        p->flags = args[0].as.list;
        for (int64_t i = 0; i < p->flags->len; i++)
            if (pv_at(p->flags, i).tag != PV_BOOL)
                return PRPL_MSG_ARRAY_ELEMENTS;
        args++;
    }
    const char *err = pv_num_arg(&p->a, args[0]);
    if (!err)
        err = pv_num_arg(&p->b, args[1]);
    if (!err)
        err = pv_num_align_pair(p);
    if (!err)
        err = pv_num_dense(&p->out, line);
    return err;
}

static prpl_val_t pv_num_pair_item(const pv_num_pair *p, int64_t i, int line) {
    if (p->flags) {
        bool yes = pv_at(p->flags, i % p->flags->len).as.b;
        return pv_num_item(yes ? &p->a : &p->b, i);
    }
    prpl_val_t a = pv_num_item(&p->a, i), b = pv_num_item(&p->b, i);
    if (p->op == NUM_DIVIDE)
        return pv_num_divide(a, b, line);
    if (p->out.kind == PV_FLOAT)
        return pv_float(pv_num_binary_fp(p->op, a.as.f, b.as.f, p->out.packing != 0));
    prpl_val_t value = pv_int(pv_num_binary_int(p->op, a.as.i, b.as.i, line));
    if (!pv_num_fits(&p->out, value))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    return value;
}

static const char *pv_num_pair_run(pv_num_pair *p, const prpl_val_t *args, int line) {
    const char *err = pv_num_pair_plan(p, args, line);
    if (err)
        return err;
    for (int64_t i = 0; i < p->out.count; i++)
        pv_num_put(p->out.data.as.list, i, pv_num_pair_item(p, i, line));
    return NULL;
}

static const char *pv_num_join_shape(pv_num_t *out, const pv_num_t *b, int axis, bool stack) {
    if (out->rank != b->rank || axis < 0 || axis > out->rank)
        return PRPL_MSG_SHAPE_MISMATCH;
    if (out->kind != b->kind || out->packing != b->packing)
        return PRPL_MSG_ARRAY_RANGE;
    for (int i = 0; i < out->rank; i++) {
        if ((stack || i != axis) && out->shape[i] != b->shape[i])
            return PRPL_MSG_SHAPE_MISMATCH;
    }
    if (stack) {
        if (out->rank == PV_NUM_RANK)
            return PRPL_MSG_SHAPE_MISMATCH;
        for (int i = out->rank; i > axis; --i)
            out->shape[i] = out->shape[i - 1];
        out->rank++;
        out->shape[axis] = 2;
    } else {
        if (axis == out->rank)
            return PRPL_MSG_SHAPE_MISMATCH;
        if (out->shape[axis] > INT64_MAX - b->shape[axis])
            return PRPL_MSG_ARRAY_BOUNDS;
        out->shape[axis] += b->shape[axis];
    }
    return NULL;
}

static const char *pv_num_join(pv_num_pair *p, const prpl_val_t *args, int line) {
    if (args[2].tag != PV_INT || args[2].as.i < 0 || args[2].as.i > PV_NUM_RANK)
        return PRPL_MSG_ARRAY_BOUNDS;
    int axis = (int)args[2].as.i;
    bool stack = p->op == NUM_STACK;
    const char *err = pv_num_read(&p->a, args[0]);
    if (!err)
        err = pv_num_read(&p->b, args[1]);
    if (err)
        return err;
    pv_num_t *out = &p->out;
    *out = p->a;
    out->offset = 0;
    err = pv_num_join_shape(out, &p->b, axis, stack);
    if (!err)
        err = pv_num_dense(out, line);
    if (err || !out->count)
        return err;
    int64_t block = out->step[axis] / pv_packed_width(out->packing);
    int64_t period = block * out->shape[axis], split = stack ? block : block * p->a.shape[axis];
    int64_t i = 0, j = 0;
    for (int64_t pos = 0; pos < out->count; pos++) {
        prpl_val_t v = pos % period < split ? pv_num_item(&p->a, i++) : pv_num_item(&p->b, j++);
        pv_num_put(out->data.as.list, pos, v);
    }
    return NULL;
}

static double pv_num_unary_fp(pv_num_op op, double x, bool single) {
    switch (op) {
    case NUM_ABS:
        return fabs(x);
    case NUM_SQRT:
        return single ? (double)sqrtf((float)x) : sqrt(x);
    case NUM_EXP:
        return single ? (double)expf((float)x) : exp(x);
    case NUM_LOG:
        return single ? (double)logf((float)x) : log(x);
    case NUM_SIN:
        return single ? (double)sinf((float)x) : sin(x);
    default:
        return single ? (double)cosf((float)x) : cos(x);
    }
}

static bool pv_num_ordered(prpl_val_t x, prpl_val_t y) {
    return x.tag == PV_INT ? x.as.i <= y.as.i : x.as.f <= y.as.f;
}

static prpl_val_t pv_num_clip(prpl_val_t x, prpl_val_t low, prpl_val_t high) {
    if (x.tag == PV_INT) {
        if (x.as.i < low.as.i)
            return low;
        return x.as.i > high.as.i ? high : x;
    }
    if (x.as.f < low.as.f)
        return low;
    return x.as.f > high.as.f ? high : x;
}

static prpl_val_t pv_num_unary_item(const pv_num_pair *p, prpl_val_t v, const prpl_val_t *args,
                                    int line) {
    if (p->op == NUM_CLIP)
        return pv_num_clip(v, args[1], args[2]);
    if (p->op == NUM_ABS && v.tag == PV_INT) {
        prpl_val_t out = v.as.i < 0 ? pv_int(prpl_sub_i64(0, v.as.i, line)) : v;
        if (!pv_num_fits(&p->out, out))
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return out;
    }
    double x;
    if (!pv_num_exact(v, &x))
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_RANGE, line);
    return pv_float(pv_num_unary_fp(p->op, x, p->out.packing == PRPL_PACK_F32));
}

static const char *pv_num_unary(pv_num_pair *p, const prpl_val_t *args, int line) {
    pv_num_t *out = &p->out;
    *out = p->a;
    out->offset = 0;
    if (p->op == NUM_CLIP) {
        if (!pv_num_fits(out, args[1]) || !pv_num_fits(out, args[2]))
            return PRPL_MSG_ARRAY_RANGE;
        if (!pv_num_ordered(args[1], args[2]))
            return PRPL_MSG_ARRAY_PARAMETERS;
    } else if (p->op != NUM_ABS && out->kind == PV_INT) {
        out->kind = PV_FLOAT;
        out->packing = PRPL_WIDE;
    }
    const char *err = pv_num_dense(out, line);
    if (err)
        return err;
    for (int64_t i = 0; i < out->count; i++) {
        prpl_val_t v = pv_num_unary_item(p, pv_num_item(&p->a, i), args, line);
        pv_num_put(out->data.as.list, i, v);
    }
    return NULL;
}

static prpl_val_t pv_num_classify(const pv_num_t *a, bool finite) {
    prpl_vlist_t *values = pv_list_alloc(a->count);
    for (int64_t i = 0; i < a->count; i++) {
        prpl_val_t v = pv_num_item(a, i);
        bool test = finite;
        if (v.tag == PV_FLOAT)
            test = finite ? isfinite(v.as.f) : isnan(v.as.f);
        pv_list_push_mut(values, pv_bool(test));
    }
    return (prpl_val_t){.tag = PV_LIST, .as.list = values};
}

static prpl_val_t pv_num_reduce(const char *op, int argc, const prpl_val_t *args, int line);

static prpl_val_t pv_num_calculate(const char *op, int argc, const prpl_val_t *args, int line) {
    pv_num_pair pair = {.op = pv_num_lookup(op, argc)};
    if (pair.op == NUM_NONE)
        return pv_num_reduce(op, argc, args, line);
    const char *err;
    if (pair.op == NUM_STACK || pair.op == NUM_CONCATENATE)
        err = pv_num_join(&pair, args, line);
    else if (argc == 2 || pair.op == NUM_WHERE)
        err = pv_num_pair_run(&pair, args, line);
    else {
        err = pv_num_read(&pair.a, args[0]);
        if (!err && (pair.op == NUM_ISNAN || pair.op == NUM_ISFINITE))
            return pv_num_classify(&pair.a, pair.op == NUM_ISFINITE);
        if (!err)
            err = pv_num_unary(&pair, args, line);
    }
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    return pv_num_record(&pair.out, true);
}
#endif
