#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    pv_column_t col;
    prpl_val_t limits[2];
} pv_plt_variable;

static bool pv_plt_variable_open(pv_plt_variable *dest, pv_column_t col, int64_t rows) {
    if (!pv_plt_text(col.name))
        return false;
    double lo = INFINITY, hi = -INFINITY;
    for (int64_t i = 0; i < rows; ++i) {
        if (!pv_frame_present(col, i))
            continue;
        double x = pv_plt_at(col.data, i);
        if (!isfinite(x))
            return false;
        lo = fmin(lo, x);
        hi = fmax(hi, x);
    }
    prpl_val_t limits[2] = {pv_float(lo), pv_float(hi)};
    if (!pv_plt_domain(limits, &lo, &hi))
        return false;
    dest->col = col;
    dest->limits[0] = pv_float(lo);
    dest->limits[1] = pv_float(hi);
    return true;
}
static void pv_plt_variable_axis(prpl_val_t layers, int64_t panel, const pv_plt_variable *v,
                                 bool horizontal) {
    pv_list_push_mut(layers.as.list,
                     pv_plt_item(panel, horizontal ? "xlim" : "ylim", 2, v->limits));
    pv_list_push_mut(layers.as.list,
                     pv_plt_item(panel, horizontal ? "xlabel" : "ylabel", 1, &v->col.name));
}
static bool pv_plt_pair(prpl_val_t layers, int64_t panel, int64_t rows, const pv_plt_variable *x,
                        const pv_plt_variable *y) {
    prpl_val_t args[] = {pv_frame_list(rows), pv_frame_list(rows), y->col.name,
                         pv_frame_list(rows)};
    for (int64_t i = 0; i < rows; ++i) {
        if (!pv_frame_present(x->col, i) || !pv_frame_present(y->col, i))
            continue;
        pv_list_push_mut(args[0].as.list, pv_float(pv_plt_at(x->col.data, i)));
        pv_list_push_mut(args[1].as.list, pv_float(pv_plt_at(y->col.data, i)));
        pv_list_push_mut(args[3].as.list, pv_text("#1857be"));
    }
    if (!pv_frame_len(args[0]))
        return false;
    pv_plt_variable_axis(layers, panel, x, true);
    pv_plt_variable_axis(layers, panel, y, false);
    pv_list_push_mut(layers.as.list, pv_plt_item(panel, "tight_layout", 0, NULL));
    pv_list_push_mut(layers.as.list, pv_plt_item(panel, "scatter", 4, args));
    return true;
}
static prpl_val_t pv_plt_matrix(pv_figure f, const prpl_val_t *args, int line) {
    if (pv_frame_len(f.layers))
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    pv_frame_t table = {0};
    int64_t n = pv_frame_len(args[1]);
    if (n < 1 || n > 8 || pv_frame_open(&table, "select", args) ||
        table.rows > (PV_SIGNAL_LIMIT - 5 * n * n) / (n * n))
        return pv_signal_error(PRPL_MSG_PLOT_DATA, line);
    pv_plt_variable cols[8];
    for (int64_t j = 0; j < n; ++j)
        if (!pv_plt_variable_open(cols + j, table.cols[j], table.rows))
            return pv_signal_error(PRPL_MSG_PLOT_DATA, line);
    f.rows = n;
    f.columns = n;
    f.panel = 0;
    f.layers = pv_frame_list(n * n * 6);
    for (int64_t i = 0; i < n; ++i)
        for (int64_t j = 0; j < n; ++j)
            if (!pv_plt_pair(f.layers, i * n + j, table.rows, cols + j, cols + i))
                return pv_signal_error(PRPL_MSG_PLOT_DATA, line);
    return pv_plt_record(f);
}

static void pv_view_layers(prpl_sbuf_t *out, pv_figure f, const pv_layer *layers) {
    sb_append(out, "[");
    for (int64_t i = 0; i < pv_frame_len(f.layers); ++i) {
        if (i)
            sb_append(out, ",");
        const pv_layer *l = layers + i;
        char header[128];
        snprintf(header, sizeof header, "{\"panel\":%d,\"kind\":\"%s\",\"args\":[", (int)l->panel,
                 l->kind);
        sb_append(out, header);
        int n = pv_plt_arity(l->kind) - 1;
        for (int j = 0; j < n; ++j) {
            if (j)
                sb_append(out, ",");
            pv_json_fmt_into(out, l->args[j]);
        }
        sb_append(out, "]}");
    }
    sb_append(out, "]");
}
static prpl_val_t pv_plt_show(pv_figure f, const pv_layer *layers, int line) {
    prpl_val_t svg = pv_plt_draw(f, layers, line);
    if (svg.tag != PV_TEXT)
        return pv_null();
    prpl_sbuf_t data = {0}, page = {0};
    pv_view_layers(&data, f, layers);
    sb_append(&page, pv_view_head);
    sb_append(&page, svg.as.s);
    sb_append(&page, pv_view_middle);
    const char *s = data.data, *next;
    while ((next = strchr(s, '<'))) {
        sb_append_n(&page, s, (size_t)(next - s));
        sb_append(&page, "\\u003c");
        s = next + 1;
    }
    sb_append(&page, s);
    if (page.len - strlen(pv_view_head) - strlen(pv_view_middle) > 67108864)
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    sb_append(&page, pv_view_tail);
    return pv_text(page.data);
}
#endif
