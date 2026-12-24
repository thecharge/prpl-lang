#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* No global sort context. Keep the row number as the last ascending key. */
typedef struct {
    const pv_column_t *cols;
    int64_t width;
    bool ascending;
} pv_frame_keys;

static int pv_frame_compare(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_TEXT) {
        int cmp = strcmp(a.as.s, b.as.s);
        return (cmp > 0) - (cmp < 0);
    }
    if (a.tag == PV_BOOL)
        return (int)a.as.b - (int)b.as.b;
    return pv_num_key_order(a, b);
}
static int pv_frame_order(pv_frame_keys keys, int64_t a, int64_t b) {
    for (int64_t i = 0; i < keys.width; i++) {
        pv_column_t col = keys.cols[i];
        bool left = pv_frame_present(col, a), right = pv_frame_present(col, b);
        if (left != right)
            return left ? -1 : 1;
        if (!left)
            continue;
        int cmp = pv_frame_compare(pv_at(col.data.as.list, a), pv_at(col.data.as.list, b));
        if (cmp)
            return keys.ascending ? cmp : -cmp;
    }
    return 0;
}
static bool pv_frame_before(pv_frame_keys keys, int64_t a, int64_t b) {
    int cmp = pv_frame_order(keys, a, b);
    return cmp ? cmp < 0 : a < b;
}
static void pv_frame_sift(pv_frame_keys keys, int64_t *p, int64_t i, int64_t n) {
    int64_t first = p[i];
    while (i < n / 2) {
        int64_t k = i * 2 + 1;
        if (k + 1 < n && pv_frame_before(keys, p[k], p[k + 1]))
            k++;
        if (!pv_frame_before(keys, first, p[k]))
            break;
        p[i] = p[k];
        i = k;
    }
    p[i] = first;
}
static int64_t *pv_frame_permutation(pv_frame_keys keys, int64_t n) {
    int64_t *p = prpl_rt_alloc_raw((size_t)n * sizeof(*p));
    for (int64_t i = 0; i < n; i++)
        p[i] = i;
    for (int64_t i = n / 2; i > 0; --i)
        pv_frame_sift(keys, p, i - 1, n);
    for (int64_t i = n - 1; i > 0; --i) {
        int64_t tmp = p[i];
        p[i] = p[0];
        p[0] = tmp;
        pv_frame_sift(keys, p, 0, i);
    }
    return p;
}

typedef struct {
    int64_t row, count;
} pv_frame_group;
static int pv_frame_position_cmp(const void *x, const void *y) {
    const pv_frame_group *a = x, *b = y;
    return (a->row > b->row) - (a->row < b->row);
}
static int pv_frame_count_cmp(const void *x, const void *y) {
    const pv_frame_group *a = x, *b = y;
    return a->count == b->count ? pv_frame_position_cmp(x, y) : (a->count > b->count ? -1 : 1);
}
static int64_t pv_frame_groups(pv_frame_keys keys, pv_frame_rows_t rows, pv_frame_group *out,
                               const char *keep, bool include) {
    int64_t used = 0;
    for (int64_t start = 0; start < rows.count;) {
        int64_t end = start + 1, first = rows.positions[start];
        while (end < rows.count && !pv_frame_order(keys, first, rows.positions[end]))
            end++;
        bool skip = !include && !pv_frame_present(keys.cols[0], first);
        if (!skip && (end - start == 1 || strcmp(keep, "none"))) {
            int64_t index = !strcmp(keep, "last") ? rows.positions[end - 1] : first;
            out[used++] = (pv_frame_group){index, end - start};
        }
        start = end;
    }
    return used;
}
static void pv_frame_counts(pv_frame_t *t, pv_frame_rows_t rows, const pv_frame_group *runs,
                            int line) {
    pv_column_t *cols = prpl_rt_alloc(2 * sizeof(*cols));
    cols[0] = t->cols[0];
    cols[0].name = pv_text("value");
    prpl_val_t data = pv_num_alloc(PV_INT, t->rows, line), bits = pv_frame_bits(t->rows, line);
    for (int64_t i = 0; i < rows.count; i++) {
        int64_t row = rows.positions[i];
        pv_frame_mark(bits, row);
        pv_num_put(data.as.list, row, pv_int(runs[i].count));
    }
    cols[1] = (pv_column_t){pv_text("count"), pv_text("i64"), data, bits};
    t->cols = cols;
    t->width = 2;
}
static const char *pv_frame_keys_for(pv_frame_t *keys, const char *op, const prpl_val_t *args,
                                     const char **keep) {
    if (!strcmp(op, "drop_duplicates")) {
        const char *err = pv_frame_project(keys, args[1]);
        if (err)
            return err;
        if (!keys->width || args[2].tag != PV_TEXT)
            return PRPL_MSG_FRAME_SCHEMA;
        *keep = args[2].as.s;
        if (strcmp(*keep, "last") && strcmp(*keep, "first") && strcmp(*keep, "none"))
            return PRPL_MSG_FRAME_SCHEMA;
        return NULL;
    }
    int64_t at = pv_frame_slot(keys, args[1]);
    if (at < 0)
        return PRPL_MSG_FRAME_LABEL;
    keys->cols += at;
    keys->width = 1;
    if (strcmp(op, "unique") && args[2].tag != PV_BOOL)
        return PRPL_MSG_FRAME_SCHEMA;
    return NULL;
}
static prpl_val_t pv_frame_ordered(pv_frame_t t, const char *op, const prpl_val_t *args, int line) {
    pv_frame_t subset = t;
    const char *keep = "first";
    const char *err = pv_frame_keys_for(&subset, op, args, &keep);
    if (err)
        return pv_frame_fail(err, line);
    if ((uint64_t)t.rows > SIZE_MAX / sizeof(pv_frame_group))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    bool sort = !strcmp(op, "sort_values"), count = !strcmp(op, "value_counts");
    pv_frame_keys keys = {subset.cols, subset.width, !sort || args[2].as.b};
    pv_frame_rows_t rows = {.count = t.rows};
    if (t.rows)
        rows.positions = pv_frame_permutation(keys, t.rows);
    if (sort)
        return pv_frame_result(&t, rows, op, args, line);
    pv_frame_group *runs = t.rows ? prpl_rt_alloc_raw((size_t)t.rows * sizeof(*runs)) : NULL;
    rows.count = pv_frame_groups(keys, rows, runs, keep, !count || args[2].as.b);
    if (rows.count > 1)
        qsort(runs, (size_t)rows.count, sizeof(*runs),
              count ? pv_frame_count_cmp : pv_frame_position_cmp);
    for (int64_t i = 0; i < rows.count; i++)
        rows.positions[i] = runs[i].row;
    if (count)
        pv_frame_counts(&subset, rows, runs, line);
    return pv_frame_result(!strcmp(op, "drop_duplicates") ? &t : &subset, rows, op, args, line);
}

static prpl_val_t pv_frame_placeholder(prpl_val_t dtype) {
    switch (pv_frame_type(dtype)) {
    case PV_BOOL:
        return pv_bool(false);
    case PV_TEXT:
        return pv_text("");
    case PV_FLOAT:
        return pv_float(0.0);
    default:
        return pv_int(0);
    }
}
static void pv_frame_append(pv_column_t dst, int64_t start, const pv_frame_t *src, int64_t slot) {
    prpl_val_t empty = pv_frame_placeholder(dst.dtype);
    for (int64_t i = 0; i < src->rows; i++) {
        prpl_val_t value = empty;
        if (slot >= 0) {
            pv_column_t col = src->cols[slot];
            value = pv_at(col.data.as.list, i);
            if (pv_frame_present(col, i))
                pv_frame_mark(dst.bits, start + i);
        }
        pv_list_push_mut(dst.data.as.list, value);
    }
}
static const char *pv_frame_compatible(const pv_frame_t *a, const pv_frame_t *b) {
    if (a->rows && b->rows && pv_at(a->index.as.list, 0).tag != pv_at(b->index.as.list, 0).tag)
        return PRPL_MSG_FRAME_SCHEMA;
    if (a->rows > INT64_MAX - b->rows ||
        (uint64_t)(a->rows + b->rows) > SIZE_MAX / sizeof(prpl_val_t))
        return PRPL_MSG_FRAME_SCHEMA;
    for (int64_t i = 0; i < a->width; i++) {
        int64_t j = pv_frame_slot(b, a->cols[i].name);
        if (j >= 0 && !pv_eq_raw(a->cols[i].dtype, b->cols[j].dtype))
            return PRPL_MSG_FRAME_SCHEMA;
    }
    return NULL;
}
static prpl_val_t pv_frame_concat(const pv_frame_t *a, const prpl_val_t *args, int line) {
    pv_frame_t b = {0};
    const char *err = pv_frame_open(&b, "copy", args + 1);
    if (!err)
        err = pv_frame_compatible(a, &b);
    if (err)
        return pv_frame_fail(err, line);
    int64_t rows = a->rows + b.rows;
    prpl_val_t labels = pv_frame_list(rows), names = pv_list_new(), cols = pv_list_new();
    pv_list_spread_mut(labels.as.list, a->index);
    pv_list_spread_mut(labels.as.list, b.index);
    for (int64_t i = 0; i < a->width + b.width; i++) {
        pv_column_t col = i < a->width ? a->cols[i] : b.cols[i - a->width];
        int64_t left = pv_frame_slot(a, col.name);
        if (i >= a->width && left >= 0)
            continue;
        col.data = pv_frame_list(rows);
        col.bits = pv_frame_bits(rows, line);
        pv_frame_append(col, 0, a, left);
        pv_frame_append(col, a->rows, &b, pv_frame_slot(&b, col.name));
        pv_list_push_mut(names.as.list, col.name);
        pv_list_push_mut(cols.as.list, pv_frame_record(col));
    }
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "index", labels);
    pv_rec_set_mut(result.as.rec, "names", names);
    pv_rec_set_mut(result.as.rec, "columns", cols);
    pv_rec_set_mut(result.as.rec, "rows", pv_int(rows));
    return result;
}
#endif
