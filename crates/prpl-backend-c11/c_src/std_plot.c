#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* Keep source coordinates in the public scene. Check all fields again on import. */
typedef struct {
    int64_t width, height, rows, columns, panel, entries;
    prpl_val_t bg, layers;
} pv_figure;

typedef struct {
    int64_t panel;
    const char *kind;
    prpl_val_t args[5];
} pv_layer;

static bool pv_plt_int(prpl_val_t v, int64_t low, int64_t high) {
    return v.tag == PV_INT && v.as.i >= low && v.as.i <= high;
}
static double pv_plt_num(prpl_val_t v) {
    double result;
    return (v.tag == PV_INT || v.tag == PV_FLOAT) && pv_num_exact(v, &result) ? result : NAN;
}
static bool pv_plt_text(prpl_val_t v) {
    if (v.tag != PV_TEXT || strlen(v.as.s) > 1024)
        return false;
    const unsigned char *p = (const unsigned char *)v.as.s;
    for (; *p; ++p)
        if (*p < 32 || *p == 127 || (*p == 194 && p[1] >= 128 && p[1] <= 159))
            return false;
    return true;
}
static bool pv_plt_color(prpl_val_t v) {
    return pv_plt_text(v) && v.as.s[0] == '#' && strlen(v.as.s) == 7 &&
           strspn(v.as.s + 1, "0123456789abcdefABCDEF") == 6;
}
static bool pv_plt_endpoints(double l, double r, double s, double e) {
    return l != r && s != e && isfinite(r - l) && isfinite(e - s);
}
static bool pv_plt_log_domain(double low, double high, double x, bool inv) {
    return low > 0 && high > 0 && (inv || x > 0);
}
static prpl_val_t pv_plt_scale(bool log_axis, const prpl_val_t *a, int line) {
    double v = pv_plt_num(a[0]), l = pv_plt_num(a[1]), r = pv_plt_num(a[2]), s = pv_plt_num(a[3]),
           e = pv_plt_num(a[4]);
    for (int i = 0; i < 5; ++i)
        if (!isfinite(pv_plt_num(a[i])))
            return pv_signal_error(PRPL_MSG_PLOT_DATA, line);
    if (a[5].tag != PV_BOOL)
        return pv_signal_error(PRPL_MSG_PLOT_SCALE, line);
    bool inv = a[5].as.b;
    if (log_axis) {
        if (!pv_plt_log_domain(l, r, v, inv))
            return pv_signal_error(PRPL_MSG_PLOT_SCALE, line);
        l = log10(l);
        r = log10(r);
    }
    if (!pv_plt_endpoints(l, r, s, e))
        return pv_signal_error(PRPL_MSG_PLOT_SCALE, line);
    double x;
    if (inv) {
        x = l + (v - s) / (e - s) * (r - l);
        if (log_axis)
            x = pow(10.0, x);
    } else {
        x = s + ((log_axis ? log10(v) : v) - l) / (r - l) * (e - s);
    }
    if (!isfinite(x) || (inv && log_axis && x == 0))
        return pv_signal_error(PRPL_MSG_PLOT_SCALE, line);
    return pv_float(x);
}
static bool pv_plt_domain(const prpl_val_t *a, double *lo, double *hi) {
    *lo = pv_plt_num(a[0]);
    *hi = pv_plt_num(a[1]);
    if (*lo == *hi) {
        double d = fmax(1.0, 0.05 * fabs(*lo));
        *lo -= d;
        *hi += d;
    }
    return isfinite(*hi - *lo);
}
static bool pv_plt_series(prpl_val_t values, int64_t n, bool optional) {
    if (n <= 0 || pv_signal_size(values) != n)
        return false;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t x = pv_at(values.as.list, i);
        if (!(optional && x.tag == PV_NULL) && !isfinite(pv_plt_num(x)))
            return false;
    }
    return true;
}
static bool pv_plt_labels(prpl_val_t labels, int64_t n, bool colors) {
    if (pv_signal_size(labels) != n)
        return false;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t v = pv_at(labels.as.list, i);
        if (!(colors ? pv_plt_color(v) : pv_plt_text(v)))
            return false;
    }
    return true;
}
static bool pv_plt_errors(prpl_val_t values, prpl_val_t errors, int64_t n) {
    if (!pv_plt_series(errors, n, false))
        return false;
    for (int64_t i = 0; i < n; ++i) {
        double v = pv_plt_num(pv_at(values.as.list, i)), e = pv_plt_num(pv_at(errors.as.list, i));
        if (e < 0 || !isfinite(fabs(v) + e))
            return false;
    }
    return true;
}
static bool pv_plt_points(const char *op, const prpl_val_t *a, int64_t n) {
    if (!pv_plt_series(a[0], n, false) || !pv_plt_series(a[1], n, !strcmp(op, "plot")))
        return false;
    if (!strcmp(op, "errorbar"))
        return pv_plt_errors(a[1], a[2], n) && pv_plt_text(a[3]) && pv_plt_color(a[4]);
    return pv_plt_text(a[2]) &&
           (!strcmp(op, "scatter") ? pv_plt_labels(a[3], n, true) : pv_plt_color(a[3]));
}
static int pv_plt_arity(const char *op) {
    static const struct {
        const char *name;
        int args;
    } calls[] = {
        {"figure", 4},       {"subplots", 3},     {"axes", 2},         {"axis", 2},
        {"xlim", 3},         {"xticks", 3},       {"xlabel", 2},       {"ylim", 3},
        {"yticks", 3},       {"ylabel", 2},       {"title", 2},        {"text", 4},
        {"legend", 1},       {"tight_layout", 1}, {"plot", 5},         {"scatter", 5},
        {"bar", 5},          {"hist", 5},         {"boxplot", 4},      {"imshow", 4},
        {"contour", 5},      {"errorbar", 6},     {"fill_between", 6}, {"scatter_matrix", 3},
        {"linear_scale", 6}, {"log_scale", 6},    {"colorbar", 1},     {"save_svg", 1},
        {"save_png", 1},     {"show", 1},
    };
    for (size_t i = 0; i < sizeof calls / sizeof calls[0]; ++i)
        if (!strcmp(calls[i].name, op))
            return calls[i].args;
    return -1;
}
static const char *pv_plt_axes(const char *op, const prpl_val_t *a) {
    if (!strcmp(op, "xlim") || !strcmp(op, "ylim")) {
        double l, r;
        if (!isfinite(pv_plt_num(a[0])) || !isfinite(pv_plt_num(a[1])))
            return PRPL_MSG_PLOT_DATA;
        if (!pv_plt_domain(a, &l, &r))
            return PRPL_MSG_PLOT_SCALE;
        return NULL;
    } else if (!strcmp(op, "axis")) {
        if (!pv_plt_text(a[0]))
            return PRPL_MSG_PLOT_DATA;
        if (strcmp(a[0].as.s, "equal") && strcmp(a[0].as.s, "auto"))
            return PRPL_MSG_PLOT_SCENE;
        return NULL;
    }
    return PRPL_MSG_PLOT_SCENE;
}
static const char *pv_plt_option(const char *op, const prpl_val_t *a) {
    bool ok;
    if (!strcmp(op, "title") || !strcmp(op, "xlabel") || !strcmp(op, "ylabel")) {
        ok = pv_plt_text(a[0]);
    } else if (!strcmp(op, "text")) {
        ok = isfinite(pv_plt_num(a[0])) && isfinite(pv_plt_num(a[1])) && pv_plt_text(a[2]);
    } else if (!strcmp(op, "legend") || !strcmp(op, "tight_layout") || !strcmp(op, "colorbar"))
        ok = true;
    else
        return pv_plt_axes(op, a);
    return ok ? NULL : PRPL_MSG_PLOT_DATA;
}
static bool pv_plt_extra(const char *op);
static bool pv_plt_special(const char *op, const prpl_val_t *a, int64_t *count);
static const char *pv_plt_validate(pv_figure *f, const char *op, const prpl_val_t *a) {
    bool ok;
    int64_t count = 1;
    if (!strcmp(op, "xticks") || !strcmp(op, "yticks")) {
        count = pv_signal_size(a[0]);
        ok = pv_plt_series(a[0], count, false) && pv_plt_labels(a[1], count, false);
    } else if (!strcmp(op, "plot") || !strcmp(op, "scatter") || !strcmp(op, "bar") ||
               !strcmp(op, "errorbar")) {
        count = pv_signal_size(a[0]);
        ok = pv_plt_points(op, a, count);
    } else if (pv_plt_extra(op)) {
        ok = pv_plt_special(op, a, &count);
    } else {
        const char *err = pv_plt_option(op, a);
        if (err)
            return err;
        ok = true;
    }
    if (!ok)
        return PRPL_MSG_PLOT_DATA;
    f->entries += count;
    return f->entries > PV_SIGNAL_LIMIT ? PRPL_MSG_PLOT_SCENE : NULL;
}
static const char *pv_plt_layer(pv_layer *out, pv_figure *f, prpl_val_t item) {
    prpl_val_t op = pv_rec_get_field(item, "kind"), a = pv_rec_get_field(item, "args"),
               p = pv_rec_get_field(item, "panel");
    int64_t n = pv_frame_len(a);
    if (!pv_plt_int(p, 0, f->rows * f->columns - 1) || !pv_plt_text(op) || n < 0 || n > 5 ||
        pv_plt_arity(op.as.s) != n + 1)
        return PRPL_MSG_PLOT_SCENE;
    out->kind = op.as.s;
    out->panel = p.as.i;
    for (int64_t j = 0; j < n; ++j)
        out->args[j] = pv_at(a.as.list, j);
    return pv_plt_validate(f, out->kind, out->args);
}
static const char *pv_plt_open(pv_figure *f, prpl_val_t src, pv_layer **layers) {
    prpl_val_t w = pv_rec_get_field(src, "width"), h = pv_rec_get_field(src, "height"),
               r = pv_rec_get_field(src, "rows"), c = pv_rec_get_field(src, "columns"),
               p = pv_rec_get_field(src, "panel");
    f->bg = pv_rec_get_field(src, "background");
    f->layers = pv_rec_get_field(src, "layers");
    int64_t n = pv_frame_len(f->layers);
    if (!pv_plt_int(w, 1, 4096) || !pv_plt_int(h, 1, 4096) || !pv_plt_int(r, 1, 64) ||
        !pv_plt_int(c, 1, 64 / r.as.i) || !pv_plt_int(p, 0, r.as.i * c.as.i - 1) || n < 0 ||
        n > 1024)
        return PRPL_MSG_PLOT_SCENE;
    if (!pv_plt_color(f->bg))
        return PRPL_MSG_PLOT_DATA;
    f->width = w.as.i;
    f->height = h.as.i;
    f->rows = r.as.i;
    f->columns = c.as.i;
    f->panel = p.as.i;
    if (n)
        *layers = prpl_rt_alloc_raw((size_t)n * sizeof(pv_layer));
    for (int64_t i = 0; i < n; ++i) {
        const char *err = pv_plt_layer(&(*layers)[i], f, pv_at(f->layers.as.list, i));
        if (err)
            return err;
    }
    return NULL;
}
static prpl_val_t pv_plt_record(pv_figure f) {
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "width", pv_int(f.width));
    pv_rec_set_mut(out.as.rec, "height", pv_int(f.height));
    pv_rec_set_mut(out.as.rec, "rows", pv_int(f.rows));
    pv_rec_set_mut(out.as.rec, "columns", pv_int(f.columns));
    pv_rec_set_mut(out.as.rec, "panel", pv_int(f.panel));
    pv_rec_set_mut(out.as.rec, "background", f.bg);
    pv_rec_set_mut(out.as.rec, "layers", f.layers);
    return out;
}
static prpl_val_t pv_plt_blank(const prpl_val_t *a, int line) {
    if (!pv_plt_int(a[2], 1, 65536))
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    double w = round(pv_plt_num(a[0]) * (double)a[2].as.i),
           h = round(pv_plt_num(a[1]) * (double)a[2].as.i);
    if (!isfinite(w) || !isfinite(h) || w < 1 || w > 4096 || h < 1 || h > 4096)
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    if (!pv_plt_color(a[3]))
        return pv_signal_error(PRPL_MSG_PLOT_DATA, line);
    return pv_plt_record((pv_figure){(int64_t)w, (int64_t)h, 1, 1, 0, 0, a[3], pv_frame_list(0)});
}
static prpl_val_t pv_plt_item(int64_t panel, const char *op, int argc, const prpl_val_t *args) {
    prpl_val_t item = pv_rec_new(), a = pv_frame_list(argc);
    for (int i = 0; i < argc; ++i)
        pv_list_push_mut(a.as.list, args[i]);
    pv_rec_set_mut(item.as.rec, "panel", pv_int(panel));
    pv_rec_set_mut(item.as.rec, "kind", pv_text(op));
    pv_rec_set_mut(item.as.rec, "args", a);
    return item;
}
static void pv_plt_append(pv_figure *f, const char *op, int argc, const prpl_val_t *args) {
    int64_t n = pv_frame_len(f->layers);
    prpl_val_t item = pv_plt_item(f->panel, op, argc - 1, args + 1), layers = pv_frame_list(n + 1);
    for (int64_t i = 0; i < n; ++i)
        pv_list_push_mut(layers.as.list, pv_at(f->layers.as.list, i));
    pv_list_push_mut(layers.as.list, item);
    f->layers = layers;
}
static prpl_val_t pv_plt_png(pv_figure f, const pv_layer *layers, int line);
static prpl_val_t pv_plt_draw(pv_figure f, const pv_layer *layers, int line);
static prpl_val_t pv_plt_matrix(pv_figure f, const prpl_val_t *args, int line);
static prpl_val_t pv_plt_show(pv_figure f, const pv_layer *layers, int line);
static bool pv_plt_panels(pv_figure *f, const prpl_val_t *args) {
    if (pv_frame_len(f->layers) || !pv_plt_int(args[1], 1, 64) ||
        !pv_plt_int(args[2], 1, 64 / args[1].as.i))
        return false;
    f->rows = args[1].as.i;
    f->columns = args[2].as.i;
    f->panel = 0;
    return true;
}
static prpl_val_t pv_plt_export(const char *op, pv_figure f, const pv_layer *layers, int line) {
    if (!strcmp(op, "show"))
        return pv_plt_show(f, layers, line);
    if (!strcmp(op, "save_png"))
        return pv_plt_png(f, layers, line);
    return pv_plt_draw(f, layers, line);
}
static prpl_val_t pv_std_plot(const char *op, int argc, const prpl_val_t *args, int line) {
    if (argc != pv_plt_arity(op))
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    if (!strcmp(op, "figure"))
        return pv_plt_blank(args, line);
    if (!strcmp(op, "linear_scale") || !strcmp(op, "log_scale"))
        return pv_plt_scale(!strcmp(op, "log_scale"), args, line);
    pv_figure f = {0};
    pv_layer *layers = NULL;
    const char *err = pv_plt_open(&f, args[0], &layers);
    if (err)
        return pv_signal_error(err, line);
    if (!strcmp(op, "scatter_matrix"))
        return pv_plt_matrix(f, args + 1, line);
    if (!strcmp(op, "show") || !strncmp(op, "save_", 5))
        return pv_plt_export(op, f, layers, line);
    if (!strcmp(op, "subplots")) {
        if (!pv_plt_panels(&f, args))
            return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    } else if (!strcmp(op, "axes")) {
        if (!pv_plt_int(args[1], 0, f.rows * f.columns - 1))
            return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
        f.panel = args[1].as.i;
    } else {
        if (pv_frame_len(f.layers) >= 1024)
            return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
        err = pv_plt_validate(&f, op, args + 1);
        if (err)
            return pv_signal_error(err, line);
        pv_plt_append(&f, op, argc, args);
    }
    return pv_plt_record(f);
}
#endif
