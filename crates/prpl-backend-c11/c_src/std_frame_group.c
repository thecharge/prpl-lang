#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* Stable runs in key order are rearranged by the original position of each first member. */
typedef struct {
    int64_t first, start, count;
} pv_group_run;
static int pv_group_sequence(const void *x, const void *y) {
    const pv_group_run *a = x, *b = y;
    return (a->first > b->first) - (a->first < b->first);
}
static int64_t pv_group_runs(const pv_frame_t *keys, const int64_t *p, pv_group_run *groups,
                             bool include) {
    int64_t used = 0;
    pv_frame_keys order = {keys->cols, keys->width, true};
    for (int64_t start = 0; start < keys->rows;) {
        int64_t end = start + 1;
        while (end < keys->rows && !pv_frame_order(order, p[start], p[end]))
            end++;
        if (include || pv_frame_complete(keys, p[start]))
            groups[used++] = (pv_group_run){p[start], start, end - start};
        start = end;
    }
    if (used > 1)
        qsort(groups, (size_t)used, sizeof(*groups), pv_group_sequence);
    return used;
}
static prpl_val_t pv_frame_groupby(const pv_frame_t *table, const prpl_val_t *args, int line) {
    pv_frame_t keys = *table;
    const char *err = pv_frame_project(&keys, args[1]);
    if (err)
        return pv_frame_fail(err, line);
    if (!keys.width || args[2].tag != PV_BOOL ||
        (uint64_t)table->rows > SIZE_MAX / sizeof(pv_group_run))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    int64_t n = table->rows;
    pv_frame_keys order = {keys.cols, keys.width, true};
    int64_t *p = n ? pv_frame_permutation(order, n) : NULL;
    pv_group_run *runs = n ? prpl_rt_alloc_raw((size_t)n * sizeof(*runs)) : NULL;
    int64_t count = pv_group_runs(&keys, p, runs, args[2].as.b);
    prpl_val_t sizes = pv_num_alloc(PV_INT, count, line);
    pv_frame_rows_t first = {.count = count}, members = {0};
    if (count)
        first.positions = prpl_rt_alloc_raw((size_t)count * sizeof(int64_t));
    if (n)
        members.positions = prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
    for (int64_t i = 0; i < count; i++) {
        pv_group_run g = runs[i];
        first.positions[i] = g.first;
        pv_num_put(sizes.as.list, i, pv_int(g.count));
        memcpy(members.positions + members.count, p + g.start, (size_t)g.count * sizeof(*p));
        members.count += g.count;
    }
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "keys", pv_frame_result(&keys, first, "copy", args, line));
    pv_rec_set_mut(out.as.rec, "sizes", sizes);
    pv_rec_set_mut(out.as.rec, "table", pv_frame_result(table, members, "copy", args, line));
    return out;
}

typedef struct {
    pv_frame_t keys, table;
    prpl_val_t sizes;
    pv_column_t col;
    double *scratch;
} pv_grouped_t;
static const char *pv_group_check(pv_grouped_t *g, const prpl_val_t *args) {
    prpl_val_t keys = pv_rec_get_field(args[0], "keys"), table = pv_rec_get_field(args[0], "table");
    const char *err = pv_frame_open(&g->keys, "copy", &keys);
    if (!err)
        err = pv_frame_open(&g->table, "copy", &table);
    if (err)
        return err;
    int64_t at = pv_frame_slot(&g->table, args[1]);
    if (at < 0)
        return PRPL_MSG_FRAME_LABEL;
    g->col = g->table.cols[at];
    g->sizes = pv_rec_get_field(args[0], "sizes");
    if (pv_frame_len(g->sizes) != g->keys.rows)
        return PRPL_MSG_FRAME_SCHEMA;
    int64_t remaining = g->table.rows, max = 0;
    for (int64_t i = 0; i < g->keys.rows; i++) {
        prpl_val_t n = pv_at(g->sizes.as.list, i);
        if (n.tag != PV_INT || n.as.i <= 0 || n.as.i > remaining)
            return PRPL_MSG_FRAME_SCHEMA;
        remaining -= n.as.i;
        if (n.as.i > max)
            max = n.as.i;
    }
    if (remaining || (uint64_t)max > SIZE_MAX / sizeof(double))
        return PRPL_MSG_FRAME_SCHEMA;
    if (max)
        g->scratch = prpl_rt_alloc_raw((size_t)max * sizeof(double));
    return NULL;
}

typedef enum { FRAME_COUNT, FRAME_SUM, FRAME_MEAN, FRAME_MIN, FRAME_MAX } pv_group_op;
static const char *pv_group_dtype(const char *op, pv_column_t col, pv_group_op *mode) {
    if (!strcmp(op, "count")) {
        *mode = FRAME_COUNT;
        return "i64";
    }
    prpl_tag_t kind = pv_frame_type(col.dtype);
    if (kind != PV_INT && kind != PV_FLOAT)
        return NULL;
    if (!strcmp(op, "mean")) {
        *mode = FRAME_MEAN;
        return "f64";
    }
    if (!strcmp(op, "sum")) {
        *mode = FRAME_SUM;
        return kind == PV_INT ? "i64" : "f64";
    }
    if (!strcmp(op, "min"))
        *mode = FRAME_MIN;
    else if (!strcmp(op, "max"))
        *mode = FRAME_MAX;
    else
        return NULL;
    return col.dtype.as.s;
}
static prpl_val_t pv_group_integer_sum(pv_column_t col, int64_t from, int64_t end, int line) {
    int64_t total = 0;
    for (int64_t i = from; i < end; i++) {
        if (!pv_frame_present(col, i))
            continue;
        int64_t x = pv_at(col.data.as.list, i).as.i;
        if ((x > 0 && total > INT64_MAX - x) || (x < 0 && total < INT64_MIN - x)) {
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
            return pv_null();
        }
        total += x;
    }
    return pv_int(total);
}
static prpl_val_t pv_group_extreme(pv_column_t col, int64_t from, int64_t end, bool min,
                                   bool *valid) {
    prpl_val_t best = pv_frame_placeholder(col.dtype);
    *valid = false;
    for (int64_t i = from; i < end; i++) {
        if (!pv_frame_present(col, i))
            continue;
        prpl_val_t x = pv_at(col.data.as.list, i);
        if (!*valid || pv_num_prefer(x, best, min, false))
            best = x;
        *valid = true;
    }
    return best;
}
static prpl_val_t pv_group_reduce(const pv_grouped_t *g, int64_t from, int64_t end, pv_group_op op,
                                  bool *valid, int line) {
    *valid = true;
    if (op == FRAME_MIN || op == FRAME_MAX)
        return pv_group_extreme(g->col, from, end, op == FRAME_MIN, valid);
    if (op == FRAME_SUM && pv_frame_type(g->col.dtype) == PV_INT)
        return pv_group_integer_sum(g->col, from, end, line);
    int64_t count = 0;
    for (int64_t i = from; i < end; i++) {
        if (!pv_frame_present(g->col, i))
            continue;
        if (op != FRAME_COUNT && !pv_num_exact(pv_at(g->col.data.as.list, i), &g->scratch[count]))
            return pv_frame_fail(PRPL_MSG_ARRAY_RANGE, line);
        count++;
    }
    if (op == FRAME_COUNT)
        return pv_int(count);
    if (count == 0) {
        *valid = op == FRAME_SUM;
        return pv_float(0.0);
    }
    double sum = pv_tree_sum_f64(g->scratch, count);
    return pv_float(op == FRAME_MEAN ? sum / (double)count : sum);
}
static prpl_val_t pv_group_column(const pv_grouped_t *g, prpl_val_t name, int line) {
    if (pv_frame_slot(&g->keys, name) >= 0)
        return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
    pv_group_op mode = FRAME_COUNT;
    const char *dtype = pv_group_dtype(name.as.s, g->col, &mode);
    if (!dtype)
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    int64_t n = g->keys.rows, start = 0;
    prpl_val_t data = pv_frame_list(n), bits = pv_frame_bits(n, line);
    for (int64_t i = 0; i < n; i++) {
        int64_t end = start + pv_at(g->sizes.as.list, i).as.i;
        bool valid;
        prpl_val_t value = pv_group_reduce(g, start, end, mode, &valid, line);
        if (valid)
            pv_frame_mark(bits, i);
        pv_list_push_mut(data.as.list, value);
        start = end;
    }
    return pv_frame_record((pv_column_t){name, pv_text(dtype), data, bits});
}
static prpl_val_t pv_frame_agg(const char *op, const prpl_val_t *args, int line) {
    pv_grouped_t g = {0};
    const char *err = pv_group_check(&g, args);
    if (err)
        return pv_frame_fail(err, line);
    bool many = !strcmp(op, "agg");
    int64_t n = many ? pv_frame_len(args[2]) : 1;
    if (n <= 0)
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (many) {
        err = pv_frame_names(args[2]);
        if (err)
            return pv_frame_fail(err, line);
    }
    pv_frame_rows_t rows = {.count = g.keys.rows};
    prpl_val_t result = pv_frame_result(&g.keys, rows, "copy", args, line);
    prpl_val_t names = pv_rec_get_field(result, "names"),
               cols = pv_rec_get_field(result, "columns");
    for (int64_t i = 0; i < n; i++) {
        prpl_val_t name = many ? pv_at(args[2].as.list, i) : pv_text(op);
        prpl_val_t col = pv_group_column(&g, name, line);
        pv_list_push_mut(names.as.list, name);
        pv_list_push_mut(cols.as.list, col);
    }
    return result;
}
#endif
