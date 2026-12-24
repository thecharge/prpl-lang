#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* Structural frames. Recheck all fields because callers can construct ordinary records. */
typedef struct {
    prpl_val_t name, dtype, data, bits;
} pv_column_t;
typedef struct {
    prpl_val_t index;
    int64_t rows, width;
    pv_column_t *cols;
} pv_frame_t;

static prpl_val_t pv_frame_fail(const char *error, int line) {
    prpl_fault(PRPL_CODE_F009, error, line);
    return pv_null();
}
static prpl_val_t pv_frame_list(int64_t count) {
    return (prpl_val_t){.tag = PV_LIST, .as.list = pv_list_alloc(count)};
}
static int64_t pv_frame_len(prpl_val_t list) { return pv_num_list(list) ? list.as.list->len : -1; }
static prpl_tag_t pv_frame_type(prpl_val_t dtype) {
    if (dtype.tag != PV_TEXT)
        return PV_NULL;
    if (!strcmp(dtype.as.s, "i64") || !strcmp(dtype.as.s, "i32"))
        return PV_INT;
    if (!strcmp(dtype.as.s, "f64"))
        return PV_FLOAT;
    if (!strcmp(dtype.as.s, "text"))
        return PV_TEXT;
    if (!strcmp(dtype.as.s, "bool"))
        return PV_BOOL;
    return PV_NULL;
}
static bool pv_frame_fits(prpl_val_t item, prpl_val_t dtype) {
    prpl_tag_t tag = pv_frame_type(dtype);
    if (tag == PV_NULL || item.tag != tag)
        return false;
    return strcmp(dtype.as.s, "i32") || (item.as.i >= INT32_MIN && item.as.i <= INT32_MAX);
}
static bool pv_frame_typed(prpl_val_t list, prpl_val_t dtype, int64_t n) {
    if (n < 0 || pv_frame_len(list) != n || pv_frame_type(dtype) == PV_NULL)
        return false;
    for (int64_t i = 0; i < n; i++)
        if (!pv_frame_fits(pv_at(list.as.list, i), dtype))
            return false;
    return true;
}
static bool pv_frame_all(prpl_val_t list, prpl_tag_t tag, int64_t count) {
    if (tag == PV_NULL || count < 0 || pv_frame_len(list) != count)
        return false;
    for (int64_t i = 0; i < count; i++)
        if (pv_at(list.as.list, i).tag != tag)
            return false;
    return true;
}
static bool pv_frame_index(prpl_val_t list) {
    int64_t n = pv_frame_len(list);
    if (n <= 0)
        return n == 0;
    prpl_tag_t type = pv_at(list.as.list, 0).tag;
    return (type == PV_TEXT || type == PV_INT) && pv_frame_all(list, type, n);
}
static int64_t pv_frame_find(prpl_val_t names, prpl_val_t key, int64_t n) {
    for (int64_t i = 0; i < n; i++)
        if (pv_eq_raw(pv_at(names.as.list, i), key))
            return i;
    return -1;
}
static const char *pv_frame_names(prpl_val_t names) {
    int64_t n = pv_frame_len(names);
    if (!pv_frame_all(names, PV_TEXT, n))
        return PRPL_MSG_FRAME_SCHEMA;
    for (int64_t i = 0; i < n; i++)
        if (pv_frame_find(names, pv_at(names.as.list, i), i) >= 0)
            return PRPL_MSG_FRAME_LABEL;
    return NULL;
}
static prpl_val_t pv_frame_categories(const prpl_val_t *args, int line) {
    const char *err = pv_frame_names(args[1]);
    if (err)
        return pv_frame_fail(err, line);
    int64_t size = pv_frame_len(args[0]);
    if (!pv_frame_all(args[0], PV_TEXT, size))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    prpl_val_t out = pv_rec_new(), codes = pv_num_alloc(PV_INT, size, line);
    for (int64_t i = 0; i < size; i++) {
        int64_t p = pv_frame_find(args[1], pv_at(args[0].as.list, i), pv_frame_len(args[1]));
        if (p < 0)
            return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
        pv_num_put(codes.as.list, i, pv_int(p));
    }
    pv_rec_set_mut(out.as.rec, "categories", args[1]);
    pv_rec_set_mut(out.as.rec, "codes", codes);
    return out;
}

static int64_t pv_frame_bytes(int64_t count) { return count / 8 + (count % 8 != 0); }
static prpl_val_t pv_frame_bits(int64_t count, int line) {
    pv_num_t type = {.kind = PV_INT, .packing = PRPL_PACK_U8};
    int64_t size = pv_frame_bytes(count);
    prpl_val_t bits = pv_num_storage(&type, size, line);
    if (size)
        memset(bits.as.list->packed, 0, (size_t)size);
    return bits;
}
static void pv_frame_mark(prpl_val_t bits, int64_t i) {
    ((uint8_t *)bits.as.list->packed)[i / 8] |= (uint8_t)(1u << (i % 8));
}
static bool pv_frame_present(pv_column_t col, int64_t i) {
    return (pv_at(col.bits.as.list, i / 8).as.i & (1LL << (i % 8))) != 0;
}
static prpl_val_t pv_frame_record(pv_column_t col) {
    prpl_val_t r = pv_rec_new();
    pv_rec_set_mut(r.as.rec, "name", col.name);
    pv_rec_set_mut(r.as.rec, "dtype", col.dtype);
    pv_rec_set_mut(r.as.rec, "data", col.data);
    pv_rec_set_mut(r.as.rec, "validity", col.bits);
    return r;
}
static prpl_val_t pv_frame_column(const prpl_val_t *args, int line) {
    int64_t n = pv_frame_len(args[2]);
    if (args[0].tag != PV_TEXT || !pv_frame_typed(args[2], args[1], n))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (!pv_frame_all(args[3], PV_BOOL, n))
        return pv_frame_fail(PRPL_MSG_FRAME_MASK, line);
    prpl_val_t bits = pv_frame_bits(n, line);
    for (int64_t i = 0; i < n; i++)
        if (pv_at(args[3].as.list, i).as.b)
            pv_frame_mark(bits, i);
    return pv_frame_record((pv_column_t){args[0], args[1], args[2], bits});
}
static bool pv_frame_read_column(prpl_val_t value, int64_t n, pv_column_t *out) {
    out->name = pv_rec_get_field(value, "name");
    out->dtype = pv_rec_get_field(value, "dtype");
    out->data = pv_rec_get_field(value, "data");
    out->bits = pv_rec_get_field(value, "validity");
    if (out->name.tag != PV_TEXT || !pv_frame_typed(out->data, out->dtype, n))
        return false;
    int64_t count = pv_frame_bytes(n);
    if (pv_frame_len(out->bits) != count)
        return false;
    for (int64_t i = 0; i < count; i++) {
        int64_t left = n - i * 8;
        prpl_val_t byte = pv_at(out->bits.as.list, i);
        if (byte.tag != PV_INT || byte.as.i < 0 || byte.as.i >= (1LL << (left < 8 ? left : 8)))
            return false;
    }
    return true;
}
static const char *pv_frame_read(pv_frame_t *table, prpl_val_t labels, prpl_val_t names,
                                 prpl_val_t columns) {
    const char *err = pv_frame_names(names);
    if (err)
        return err;
    int64_t width = pv_frame_len(columns);
    if (!pv_frame_index(labels) || width != pv_frame_len(names))
        return PRPL_MSG_FRAME_SCHEMA;
    if ((uint64_t)width >= SIZE_MAX / sizeof(pv_column_t))
        return PRPL_MSG_FRAME_SCHEMA;
    table->rows = pv_frame_len(labels);
    table->index = labels;
    table->width = width;
    table->cols = prpl_rt_alloc(((size_t)width + 1) * sizeof(pv_column_t));
    for (int64_t i = 0; i < width; i++) {
        pv_column_t col;
        if (!pv_frame_read_column(pv_at(columns.as.list, i), table->rows, &col))
            return PRPL_MSG_FRAME_SCHEMA;
        int64_t slot = pv_frame_find(names, col.name, width);
        if (slot < 0 || table->cols[slot].name.tag == PV_TEXT)
            return PRPL_MSG_FRAME_LABEL;
        table->cols[slot] = col;
    }
    return NULL;
}
static int64_t pv_frame_slot(const pv_frame_t *t, prpl_val_t key) {
    for (int64_t i = 0; i < t->width; i++)
        if (pv_eq_raw(t->cols[i].name, key))
            return i;
    return -1;
}

static const char *pv_frame_project(pv_frame_t *t, prpl_val_t keys) {
    const char *err = pv_frame_names(keys);
    if (err)
        return err;
    int64_t n = pv_frame_len(keys);
    if (n > t->width)
        return PRPL_MSG_FRAME_LABEL;
    pv_column_t *out = prpl_rt_alloc(((size_t)n + 1) * sizeof(pv_column_t));
    for (int64_t i = 0; i < n; i++) {
        int64_t slot = pv_frame_slot(t, pv_at(keys.as.list, i));
        if (slot < 0)
            return PRPL_MSG_FRAME_LABEL;
        out[i] = t->cols[slot];
    }
    t->cols = out;
    t->width = n;
    return NULL;
}
static const char *pv_frame_rename(pv_frame_t *t, prpl_val_t old, prpl_val_t name, bool drop) {
    int64_t slot = pv_frame_slot(t, old);
    if (slot < 0)
        return PRPL_MSG_FRAME_LABEL;
    if (drop) {
        t->width--;
        for (int64_t i = slot; i < t->width; i++)
            t->cols[i] = t->cols[i + 1];
        return NULL;
    }
    if (name.tag != PV_TEXT)
        return PRPL_MSG_FRAME_SCHEMA;
    if (!pv_eq_raw(old, name) && pv_frame_slot(t, name) >= 0)
        return PRPL_MSG_FRAME_LABEL;
    t->cols[slot].name = name;
    return NULL;
}
static const char *pv_frame_edit(pv_frame_t *t, const char *op, const prpl_val_t *args) {
    if (!strcmp(op, "select"))
        return pv_frame_project(t, args[1]);
    if (!strcmp(op, "drop"))
        return pv_frame_rename(t, args[1], pv_null(), true);
    if (!strcmp(op, "rename"))
        return pv_frame_rename(t, args[1], args[2], false);
    if (!strcmp(op, "assign")) {
        pv_column_t col;
        if (!pv_frame_read_column(args[1], t->rows, &col))
            return PRPL_MSG_FRAME_SCHEMA;
        int64_t slot = pv_frame_slot(t, col.name);
        if (slot < 0)
            slot = t->width++;
        t->cols[slot] = col;
    }
    return NULL;
}
static int64_t pv_frame_pos(int64_t n, int64_t p) {
    if (p < 0)
        return n + p < 0 ? 0 : n + p;
    return p > n ? n : p;
}
static int64_t pv_frame_bound(prpl_val_t labels, prpl_val_t value, bool end) {
    int64_t n = pv_frame_len(labels), first = pv_frame_find(labels, value, n);
    if (first < 0)
        return -1;
    int64_t at = first + 1;
    while (at < n && pv_eq_raw(pv_at(labels.as.list, at), value))
        at++;
    for (int64_t i = at; i < n; i++)
        if (pv_eq_raw(pv_at(labels.as.list, i), value))
            return -1;
    return end ? at : first;
}
typedef struct {
    int64_t start, count;
    int64_t *positions;
} pv_frame_rows_t;
static int64_t pv_frame_row(pv_frame_rows_t rows, int64_t i) {
    return rows.positions ? rows.positions[i] : rows.start + i;
}
static bool pv_frame_complete(const pv_frame_t *subset, int64_t row) {
    for (int64_t j = 0; j < subset->width; j++)
        if (!pv_frame_present(subset->cols[j], row))
            return false;
    return true;
}
static const char *pv_frame_filter(const pv_frame_t *t, pv_frame_rows_t *out, prpl_val_t input,
                                   bool mask) {
    pv_frame_t subset = *t;
    if (mask) {
        if (!pv_frame_all(input, PV_BOOL, t->rows))
            return PRPL_MSG_FRAME_MASK;
    } else {
        const char *err = pv_frame_project(&subset, input);
        if (err)
            return err;
    }
    if (!t->rows)
        return NULL;
    if ((uint64_t)t->rows > SIZE_MAX / sizeof(int64_t))
        return PRPL_MSG_FRAME_SCHEMA;
    out->positions = prpl_rt_alloc_raw((size_t)t->rows * sizeof(int64_t));
    for (int64_t i = 0; i < t->rows; i++)
        if (mask ? pv_at(input.as.list, i).as.b : pv_frame_complete(&subset, i))
            out->positions[out->count++] = i;
    return NULL;
}
static const char *pv_frame_rows(const pv_frame_t *t, pv_frame_rows_t *out, const char *op,
                                 const prpl_val_t *args) {
    int64_t n = t->rows, end = n;
    if (!strcmp(op, "filter") || !strcmp(op, "dropna"))
        return pv_frame_filter(t, out, args[1], !strcmp(op, "filter"));
    if (!strcmp(op, "loc")) {
        out->start = pv_frame_bound(t->index, args[1], false);
        end = pv_frame_bound(t->index, args[2], true);
        if (end < 0 || out->start < 0)
            return PRPL_MSG_FRAME_LABEL;
    } else if (!strcmp(op, "iloc")) {
        if (args[1].tag != PV_INT || args[2].tag != PV_INT)
            return PRPL_MSG_FRAME_SCHEMA;
        out->start = pv_frame_pos(n, args[1].as.i);
        end = pv_frame_pos(n, args[2].as.i);
    } else if (!strcmp(op, "head") || !strcmp(op, "tail")) {
        if (args[1].tag != PV_INT)
            return PRPL_MSG_FRAME_SCHEMA;
        int64_t count = pv_frame_pos(n, args[1].as.i);
        if (!strcmp(op, "head"))
            end = count;
        else
            out->start = n - count;
    }
    out->count = end > out->start ? end - out->start : 0;
    return NULL;
}

static prpl_val_t pv_frame_read_values(const pv_frame_t *t, prpl_val_t name, bool missing,
                                       int line) {
    int64_t slot = pv_frame_slot(t, name);
    if (slot < 0)
        return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
    pv_column_t col = t->cols[slot];
    if (!missing)
        return pv_clone(col.data);
    prpl_val_t out = pv_frame_list(t->rows);
    for (int64_t i = 0; i < t->rows; i++)
        pv_list_push_mut(out.as.list, pv_bool(!pv_frame_present(col, i)));
    return out;
}
/* Match the VM's exact scalar equality: canonical NaN and distinct signed zero. */
static bool pv_frame_equal(prpl_val_t a, prpl_val_t b) {
    if (a.tag != PV_FLOAT || b.tag != PV_FLOAT)
        return pv_eq_raw(a, b);
    if (isnan(a.as.f))
        return isnan(b.as.f);
    return a.as.f == b.as.f && signbit(a.as.f) == signbit(b.as.f);
}
static prpl_val_t pv_frame_gather(pv_column_t col, pv_frame_rows_t rows, const prpl_val_t *change,
                                  bool fill, int line) {
    prpl_val_t bits = pv_frame_bits(rows.count, line);
    prpl_val_t data = pv_frame_list(rows.count);
    for (int64_t i = 0; i < rows.count; i++) {
        int64_t row = pv_frame_row(rows, i);
        bool valid = pv_frame_present(col, row);
        prpl_val_t value = pv_at(col.data.as.list, row);
        if (change && fill && !valid) {
            value = change[2];
            valid = true;
        } else if (change && !fill && valid && pv_frame_equal(value, change[2]))
            value = change[3];
        if (valid)
            pv_frame_mark(bits, i);
        pv_list_push_mut(data.as.list, value);
    }
    return pv_frame_record((pv_column_t){col.name, col.dtype, data, bits});
}
static prpl_val_t pv_frame_reset(const pv_frame_t *t, prpl_val_t name, int line) {
    prpl_val_t bits = pv_frame_bits(t->rows, line);
    for (int64_t i = 0; i < t->rows; i++)
        pv_frame_mark(bits, i);
    bool text = t->rows && pv_at(t->index.as.list, 0).tag == PV_TEXT;
    return pv_frame_record(
        (pv_column_t){name, pv_text(text ? "text" : "i64"), pv_clone(t->index), bits});
}
static prpl_val_t pv_frame_result(const pv_frame_t *t, pv_frame_rows_t rows, const char *op,
                                  const prpl_val_t *args, int line) {
    bool reset = !strcmp(op, "reset_index"), fill = !strcmp(op, "fillna");
    int64_t target = -1;
    if (fill || !strcmp(op, "replace")) {
        target = pv_frame_slot(t, args[1]);
        if (target < 0)
            return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
        prpl_val_t dtype = t->cols[target].dtype;
        if (!pv_frame_fits(args[2], dtype) || (!fill && !pv_frame_fits(args[3], dtype)))
            return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    }
    prpl_val_t labels = pv_frame_list(rows.count);
    prpl_val_t names = pv_frame_list(t->width + reset), columns = pv_frame_list(t->width + reset);
    if (reset) {
        if (args[1].tag != PV_TEXT)
            return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
        if (pv_frame_slot(t, args[1]) >= 0)
            return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
        pv_list_push_mut(names.as.list, args[1]);
        pv_list_push_mut(columns.as.list, pv_frame_reset(t, args[1], line));
    }
    for (int64_t i = 0; i < rows.count; i++)
        pv_list_push_mut(labels.as.list,
                         reset ? pv_int(i) : pv_at(t->index.as.list, pv_frame_row(rows, i)));
    for (int64_t j = 0; j < t->width; j++) {
        pv_list_push_mut(names.as.list, t->cols[j].name);
        pv_list_push_mut(columns.as.list,
                         pv_frame_gather(t->cols[j], rows, j == target ? args : NULL, fill, line));
    }
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "index", labels);
    pv_rec_set_mut(result.as.rec, "names", names);
    pv_rec_set_mut(result.as.rec, "columns", columns);
    pv_rec_set_mut(result.as.rec, "rows", pv_int(rows.count));
    return result;
}
static const char *pv_frame_open(pv_frame_t *t, const char *op, const prpl_val_t *args) {
    if (!strcmp(op, "new"))
        return pv_frame_read(t, args[0], args[1], args[2]);
    prpl_val_t src = args[0], rows = pv_rec_get_field(src, "rows");
    const char *err =
        pv_frame_read(t, pv_rec_get_field(src, "index"), pv_rec_get_field(src, "names"),
                      pv_rec_get_field(src, "columns"));
    if (err)
        return err;
    if (rows.tag != PV_INT || rows.as.i != t->rows)
        return PRPL_MSG_FRAME_SCHEMA;
    return pv_frame_edit(t, op, args);
}
static prpl_val_t pv_frame_ordered(pv_frame_t t, const char *op, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_concat(const pv_frame_t *t, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_positions(prpl_val_t labels, prpl_val_t key, int line) {
    if (!pv_frame_index(labels) || (key.tag != PV_TEXT && key.tag != PV_INT))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    int64_t n = pv_frame_len(labels);
    if (n && key.tag != pv_at(labels.as.list, 0).tag)
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < n; i++)
        if (pv_eq_raw(pv_at(labels.as.list, i), key))
            pv_list_push_mut(out.as.list, pv_int(i));
    return out;
}
static prpl_val_t pv_frame_groupby(const pv_frame_t *table, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_agg(const char *op, const prpl_val_t *args, int line);
static bool pv_frame_reduction(const char *op) {
    return !strcmp(op, "agg") || !strcmp(op, "sum") || !strcmp(op, "mean") || !strcmp(op, "min") ||
           !strcmp(op, "max") || !strcmp(op, "count");
}
static prpl_val_t pv_frame_transform(const char *op, const prpl_val_t *args, int line) {
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, op, args);
    if (err)
        return pv_frame_fail(err, line);
    if (!strcmp(op, "groupby"))
        return pv_frame_groupby(&t, args, line);
    if (!strcmp(op, "concat"))
        return pv_frame_concat(&t, args, line);
    if (!strcmp(op, "unique") || !strcmp(op, "sort_values") || !strcmp(op, "value_counts") ||
        !strcmp(op, "drop_duplicates"))
        return pv_frame_ordered(t, op, args, line);
    if (!strcmp(op, "values") || !strcmp(op, "isna"))
        return pv_frame_read_values(&t, args[1], !strcmp(op, "isna"), line);
    pv_frame_rows_t rows = {0};
    err = pv_frame_rows(&t, &rows, op, args);
    if (err)
        return pv_frame_fail(err, line);
    return pv_frame_result(&t, rows, op, args, line);
}
static prpl_val_t pv_frame_join(const char *op, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_assemble(pv_frame_t t) {
    prpl_val_t names = pv_frame_list(t.width), cols = pv_frame_list(t.width);
    for (int64_t j = 0; j < t.width; ++j) {
        pv_list_push_mut(names.as.list, t.cols[j].name);
        pv_list_push_mut(cols.as.list, pv_frame_record(t.cols[j]));
    }
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "index", t.index);
    pv_rec_set_mut(out.as.rec, "names", names);
    pv_rec_set_mut(out.as.rec, "columns", cols);
    pv_rec_set_mut(out.as.rec, "rows", pv_int(t.rows));
    return out;
}

static prpl_val_t pv_frame_read_csv(const prpl_val_t *args, int line);
static prpl_val_t pv_frame_to_csv(const prpl_val_t *args, int line);
static prpl_val_t pv_frame_convert(const prpl_val_t *args, bool apply, int line);
static prpl_val_t pv_frame_reshape(const char *op, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_parquet(const char *op, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_dispatch(const char *op, const prpl_val_t *args, int line) {
    if (!strcmp(op, "read_parquet") || !strcmp(op, "to_parquet"))
        return pv_frame_parquet(op, args, line);
    if (!strcmp(op, "positions"))
        return pv_frame_positions(args[0], args[1], line);
    if (!strcmp(op, "Index"))
        return pv_frame_index(args[0]) ? pv_clone(args[0])
                                       : pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (!strcmp(op, "Categorical"))
        return pv_frame_categories(args, line);
    if (!strcmp(op, "column"))
        return pv_frame_column(args, line);
    if (!strcmp(op, "join") || !strcmp(op, "merge"))
        return pv_frame_join(op, args, line);
    if (pv_frame_reduction(op))
        return pv_frame_agg(op, args, line);
    return pv_frame_transform(op, args, line);
}
static prpl_val_t pv_frame_profile(const char *op, const prpl_val_t *args, int line);
static prpl_val_t pv_frame_rolling(const prpl_val_t *args, int line);
static prpl_val_t pv_frame_group_fixed(const prpl_val_t *args, int line);
static prpl_val_t pv_std_frame(const char *op, int argc, const prpl_val_t *args, int line) {
    if (argc <= 0)
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (!strcmp(op, "group_fixed"))
        return argc == 3 ? pv_frame_group_fixed(args, line)
                         : pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (!strcmp(op, "rolling"))
        return pv_frame_rolling(args, line);
    if (!strcmp(op, "describe") || !strcmp(op, "resample"))
        return pv_frame_profile(op, args, line);
    if (!strcmp(op, "pivot_table") || !strcmp(op, "melt"))
        return pv_frame_reshape(op, args, line);
    if (!strcmp(op, "apply") || !strcmp(op, "astype"))
        return pv_frame_convert(args, !strcmp(op, "apply"), line);
    if (!strcmp(op, "read_csv"))
        return pv_frame_read_csv(args, line);
    if (!strcmp(op, "to_csv"))
        return pv_frame_to_csv(args, line);
    return pv_frame_dispatch(op, args, line);
}
#endif
