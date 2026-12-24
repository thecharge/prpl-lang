#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static bool pv_reshape_fits(int64_t rows, int64_t columns) {
    return (uint64_t)columns <= SIZE_MAX / sizeof(pv_column_t) &&
           (uint64_t)rows <= SIZE_MAX / sizeof(prpl_val_t) / ((size_t)columns + 1);
}
static pv_column_t pv_reshape_column(prpl_val_t name, prpl_val_t dtype, int64_t n, int line) {
    return (pv_column_t){name, dtype, pv_frame_list(n), pv_frame_bits(n, line)};
}
static void pv_reshape_add(pv_column_t col, prpl_val_t cell, bool valid) {
    if (valid)
        pv_frame_mark(col.bits, col.data.as.list->len);
    pv_list_push_mut(col.data.as.list, cell);
}

static const char *pv_melt_check(pv_frame_t ids, pv_frame_t values) {
    for (int64_t j = 0; j < ids.width; ++j) {
        prpl_val_t name = ids.cols[j].name;
        if (!strcmp(name.as.s, "variable") || !strcmp(name.as.s, "value") ||
            pv_frame_slot(&values, name) >= 0)
            return PRPL_MSG_FRAME_LABEL;
    }
    if (!values.width || ids.rows > INT64_MAX / values.width)
        return PRPL_MSG_FRAME_SCHEMA;
    for (int64_t j = 1; j < values.width; ++j)
        if (!pv_eq_raw(values.cols[0].dtype, values.cols[j].dtype))
            return PRPL_MSG_FRAME_SCHEMA;
    return NULL;
}
static prpl_val_t pv_melt(pv_frame_t ids, pv_frame_t values, const prpl_val_t *args, int line) {
    const char *err = pv_frame_project(&ids, args[1]);
    if (!err)
        err = pv_frame_project(&values, args[2]);
    if (!err)
        err = pv_melt_check(ids, values);
    if (err)
        return pv_frame_fail(err, line);
    int64_t n = ids.rows * values.width;
    if (!pv_reshape_fits(n, ids.width + 2))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    pv_frame_t out = {pv_frame_list(n), n, ids.width + 2, NULL};
    out.cols = prpl_rt_alloc((size_t)out.width * sizeof(pv_column_t));
    for (int64_t j = 0; j < ids.width; ++j)
        out.cols[j] = pv_reshape_column(ids.cols[j].name, ids.cols[j].dtype, n, line);
    out.cols[ids.width] = pv_reshape_column(pv_text("variable"), pv_text("text"), n, line);
    out.cols[ids.width + 1] = pv_reshape_column(pv_text("value"), values.cols[0].dtype, n, line);
    for (int64_t i = 0; i < n; ++i) {
        int64_t row = i % ids.rows;
        pv_column_t v = values.cols[i / ids.rows];
        pv_list_push_mut(out.index.as.list, pv_int(i));
        for (int64_t j = 0; j < ids.width; ++j) {
            pv_column_t id = ids.cols[j];
            pv_reshape_add(out.cols[j], pv_at(id.data.as.list, row), pv_frame_present(id, row));
        }
        pv_reshape_add(out.cols[ids.width], v.name, true);
        pv_reshape_add(out.cols[ids.width + 1], pv_at(v.data.as.list, row),
                       pv_frame_present(v, row));
    }
    return pv_frame_assemble(out);
}

typedef struct {
    pv_column_t keys[2], values;
    pv_group_op mode;
    prpl_val_t dtype;
    pv_frame_rows_t rows;
    int64_t *slots;
    pv_grouped_t ordered;
} pv_pivot;

static const char *pv_pivot_init(pv_pivot *p, pv_frame_t t, const prpl_val_t *args) {
    int64_t row = pv_frame_slot(&t, args[1]), col = pv_frame_slot(&t, args[2]),
            value = pv_frame_slot(&t, args[3]);
    if (row < 0 || col < 0 || value < 0)
        return PRPL_MSG_FRAME_LABEL;
    p->keys[0] = t.cols[col];
    p->keys[1] = t.cols[row];
    p->values = t.cols[value];
    prpl_tag_t index = pv_frame_type(p->keys[1].dtype);
    if ((index != PV_TEXT && index != PV_INT) || pv_frame_type(p->keys[0].dtype) != PV_TEXT ||
        args[4].tag != PV_TEXT)
        return PRPL_MSG_FRAME_SCHEMA;
    const char *dtype = pv_group_dtype(args[4].as.s, p->values, &p->mode);
    if (!dtype || (uint64_t)t.rows > SIZE_MAX / sizeof(int64_t))
        return PRPL_MSG_FRAME_SCHEMA;
    p->dtype = pv_text(dtype);
    return NULL;
}
static bool pv_pivot_present(const pv_pivot *p, int64_t row) {
    return pv_frame_present(p->keys[0], row) && pv_frame_present(p->keys[1], row);
}
/* Rank the observed row labels independently from the cell order. */
static pv_frame_t pv_pivot_axes(pv_pivot *p, int64_t n) {
    pv_frame_t out = {.index = pv_frame_list(n)};
    if (!n)
        return out;
    p->slots = prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
    int64_t *by_row = pv_frame_permutation((pv_frame_keys){&p->keys[1], 1, true}, n);
    prpl_val_t last = pv_null();
    for (int64_t i = 0; i < n; ++i) {
        int64_t row = by_row[i];
        if (!pv_pivot_present(p, row))
            continue;
        prpl_val_t label = pv_at(p->keys[1].data.as.list, row);
        if (!out.rows || !pv_eq_raw(label, last)) {
            pv_list_push_mut(out.index.as.list, label);
            ++out.rows;
            last = label;
        }
        p->slots[row] = out.rows - 1;
    }
    int64_t *order = pv_frame_permutation((pv_frame_keys){p->keys, 2, true}, n);
    p->rows.positions = order;
    for (int64_t i = 0; i < n; ++i) {
        int64_t row = order[i];
        if (!pv_pivot_present(p, row))
            continue;
        prpl_val_t key = pv_at(p->keys[0].data.as.list, row);
        if (!out.width || !pv_eq_raw(key, last))
            ++out.width;
        last = key;
        order[p->rows.count++] = row;
    }
    return out;
}

static void pv_pivot_pad(pv_column_t col, int64_t stop) {
    while (col.data.as.list->len < stop)
        pv_reshape_add(col, pv_frame_placeholder(col.dtype), false);
}
static prpl_val_t pv_pivot_table(pv_frame_t t, const prpl_val_t *args, int line) {
    pv_pivot p = {0};
    const char *err = pv_pivot_init(&p, t, args);
    if (err)
        return pv_frame_fail(err, line);
    pv_frame_t out = pv_pivot_axes(&p, t.rows);
    if (!out.width)
        return pv_frame_assemble(out);
    if (!pv_reshape_fits(out.rows, out.width))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    prpl_val_t sorted = pv_frame_gather(p.values, p.rows, NULL, false, line);
    if (!pv_frame_read_column(sorted, p.rows.count, &p.ordered.col))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    p.ordered.scratch = prpl_rt_alloc_raw((size_t)p.rows.count * sizeof(double));
    out.cols = prpl_rt_alloc((size_t)out.width * sizeof(pv_column_t));
    int64_t *order = p.rows.positions, begin = 0;
    pv_frame_keys keys = {p.keys, 2, true};
    for (int64_t j = 0; j < out.width; ++j) {
        prpl_val_t key = pv_at(p.keys[0].data.as.list, order[begin]);
        pv_column_t col = pv_reshape_column(key, p.dtype, out.rows, line);
        while (begin < p.rows.count &&
               pv_eq_raw(key, pv_at(p.keys[0].data.as.list, order[begin]))) {
            int64_t end = begin + 1;
            while (end < p.rows.count && !pv_frame_order(keys, order[begin], order[end]))
                ++end;
            pv_pivot_pad(col, p.slots[order[begin]]);
            bool valid;
            prpl_val_t v = pv_group_reduce(&p.ordered, begin, end, p.mode, &valid, line);
            pv_reshape_add(col, v, valid);
            begin = end;
        }
        pv_pivot_pad(col, out.rows);
        out.cols[j] = col;
    }
    return pv_frame_assemble(out);
}

static prpl_val_t pv_frame_reshape(const char *op, const prpl_val_t *args, int line) {
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, "copy", args);
    if (err)
        return pv_frame_fail(err, line);
    if (!strcmp(op, "melt"))
        return pv_melt(t, t, args, line);
    return pv_pivot_table(t, args, line);
}
#endif
