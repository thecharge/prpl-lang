#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    int64_t width, required;
    pv_group_op mode;
    prpl_val_t dtype;
    pv_frame_t tail, input;
} pv_window;

static const char *pv_window_column(pv_frame_t *t, const prpl_val_t *src, prpl_val_t name) {
    const char *err = pv_frame_open(t, "copy", src);
    if (err)
        return err;
    int64_t slot = pv_frame_slot(t, name);
    if (slot < 0)
        return PRPL_MSG_FRAME_LABEL;
    t->cols += slot;
    t->width = 1;
    return NULL;
}
static const char *pv_window_init(pv_window *w, const prpl_val_t *args) {
    const char *err = pv_window_column(&w->input, args, args[1]);
    if (!err)
        err = pv_window_column(&w->tail, &args[5], args[1]);
    if (err)
        return err;
    if (args[2].tag != PV_INT || args[3].tag != PV_INT || args[4].tag != PV_TEXT)
        return PRPL_MSG_FRAME_SCHEMA;
    w->width = args[2].as.i;
    w->required = args[3].as.i;
    const char *dtype = pv_group_dtype(args[4].as.s, w->input.cols[0], &w->mode);
    if (!dtype || w->required <= 0 || w->required > w->width || w->tail.rows >= w->width)
        return PRPL_MSG_FRAME_SCHEMA;
    w->dtype = pv_text(dtype);
    return pv_frame_compatible(&w->tail, &w->input);
}
static pv_column_t pv_window_result(pv_window w, pv_column_t col, int line) {
    int64_t n = col.data.as.list->len, valid = 0;
    pv_column_t out = pv_reshape_column(col.name, w.dtype, w.input.rows, line);
    pv_grouped_t g = {.col = col};
    int64_t size = n < w.width ? n : w.width;
    if (size && (w.mode == FRAME_MEAN || w.mode == FRAME_SUM))
        g.scratch = prpl_rt_alloc_raw((size_t)size * sizeof(double));
    for (int64_t i = 0; i < n; ++i) {
        valid += pv_frame_present(col, i);
        if (i >= w.width)
            valid -= pv_frame_present(col, i - w.width);
        if (i < w.tail.rows)
            continue;
        bool present = valid >= w.required;
        prpl_val_t v = pv_frame_placeholder(w.dtype);
        if (present) {
            int64_t start = i >= w.width ? i + 1 - w.width : 0;
            v = w.mode == FRAME_COUNT ? pv_int(valid)
                                      : pv_group_reduce(&g, start, i + 1, w.mode, &present, line);
        }
        pv_reshape_add(out, v, present);
    }
    return out;
}

static prpl_val_t pv_frame_rolling(const prpl_val_t *args, int line) {
    pv_window w = {0};
    const char *err = pv_window_init(&w, args);
    if (err)
        return pv_frame_fail(err, line);
    int64_t n = w.tail.rows + w.input.rows;
    pv_column_t col = pv_reshape_column(args[1], w.input.cols[0].dtype, n, line);
    pv_frame_append(col, 0, &w.tail, 0);
    pv_frame_append(col, w.tail.rows, &w.input, 0);
    pv_column_t data = pv_window_result(w, col, line);
    pv_frame_t result = {pv_clone(w.input.index), w.input.rows, 1, &data};
    int64_t keep = n < w.width ? n : w.width - 1;
    pv_frame_rows_t rows = {.start = n - keep, .count = keep};
    prpl_val_t labels = pv_frame_list(keep);
    for (int64_t i = n - keep; i < n; ++i) {
        prpl_val_t label = i < w.tail.rows ? pv_at(w.tail.index.as.list, i)
                                           : pv_at(w.input.index.as.list, i - w.tail.rows);
        pv_list_push_mut(labels.as.list, label);
    }
    pv_column_t tail = {0};
    prpl_val_t cells = pv_frame_gather(col, rows, NULL, false, line);
    if (!pv_frame_read_column(cells, keep, &tail))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "result", pv_frame_assemble(result));
    pv_rec_set_mut(out.as.rec, "carry", pv_frame_assemble((pv_frame_t){labels, keep, 1, &tail}));
    return out;
}
#endif
