#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)

static void pv_svg_write(pv_surface *out, const char *fmt, ...) {
    if (out->raster)
        return;
    /* All variable-length labels go through pv_svg_escape, outside this buffer. */
    char buf[512];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (n >= 0 && (size_t)n < sizeof buf)
        sb_append_n(&out->svg, buf, (size_t)n);
}
static void pv_svg_escape(pv_surface *out, const char *s) {
    if (out->raster)
        return;
    for (; *s; ++s) {
        switch (*s) {
        case '&':
            pv_surface_append(out, "&amp;");
            break;
        case '<':
            pv_surface_append(out, "&lt;");
            break;
        case '>':
            pv_surface_append(out, "&gt;");
            break;
        case '"':
            pv_surface_append(out, "&quot;");
            break;
        default:
            sb_append_n(&out->svg, s, 1);
            break;
        }
    }
}
static void pv_svg_label(pv_surface *out, const char *kind, double x, double y, const char *s) {
    if (!*s)
        return;
    if (out->raster) {
        pv_raster_label(out->raster, x, y, s, !strcmp(kind, "ylabel"));
        return;
    }
    pv_svg_write(out, "<text class=\"%s\" x=\"%.3f\" y=\"%.3f\"", kind, x, y);
    if (!strcmp(kind, "ylabel"))
        pv_svg_write(out, " transform=\"rotate(-90 %.3f %.3f)\"", x, y);
    pv_surface_append(out, ">");
    pv_svg_escape(out, s);
    pv_surface_append(out, "</text>");
}
static void pv_svg_option(pv_plt_view *v, const pv_layer *l) {
    const prpl_val_t *a = l->args;
    const char *op = l->kind;
    if (!strcmp(op, "xlim"))
        pv_plt_domain(a, &v->x0, &v->x1);
    else if (!strcmp(op, "ylim"))
        pv_plt_domain(a, &v->y0, &v->y1);
    else if (!strcmp(op, "title"))
        v->title = a[0].as.s;
    else if (!strcmp(op, "xlabel"))
        v->xlabel = a[0].as.s;
    else if (!strcmp(op, "ylabel"))
        v->ylabel = a[0].as.s;
    else if (!strcmp(op, "axis"))
        v->equal = !strcmp(a[0].as.s, "equal");
    else if (!strcmp(op, "legend"))
        v->legend = true;
    else if (!strcmp(op, "tight_layout"))
        v->tight = true;
    else if (!strcmp(op, "colorbar"))
        v->ramp = 56;
    else if (!strcmp(op, "imshow"))
        v->image = a;
    else if (!strcmp(op, "xticks"))
        v->xt = true;
    else if (!strcmp(op, "yticks")) {
        for (int64_t i = 0; i < pv_frame_len(a[1]); ++i) {
            size_t n = pv_svg_chars(pv_at(a[1].as.list, i).as.s);
            if (n > v->yt)
                v->yt = n;
        }
    }
}
static bool pv_svg_layout(pv_plt_view *v, pv_figure f, int64_t p, const pv_layer *layers) {
    *v = (pv_plt_view){.w = (double)f.width / (double)f.columns,
                       .h = (double)f.height / (double)f.rows,
                       .title = "",
                       .xlabel = "",
                       .ylabel = "",
                       .x1 = 1.0,
                       .y1 = 1.0};
    for (int64_t i = 0; i < pv_frame_len(f.layers); ++i)
        if (layers[i].panel == p)
            pv_svg_option(v, layers + i);
    double pad = v->tight ? 12 : 0;
    double left = pad + (*v->ylabel ? 20 : 0) + (v->yt ? (double)v->yt * 8 + 10 : 0);
    double top = pad + (*v->title ? 22 : 0);
    v->left = (double)(p % f.columns) * v->w + left;
    v->top = (double)(p / f.columns) * v->h + top;
    v->w -= left + pad + v->ramp;
    v->h -= top + pad + (*v->xlabel ? 20 : 0) + (v->xt ? 20 : 0);
    if (v->equal) {
        double dx = fabs(v->x1 - v->x0), dy = fabs(v->y1 - v->y0);
        double scale = fmin(v->w / dx, v->h / dy);
        v->left += (v->w - scale * dx) * 0.5;
        v->top += (v->h - scale * dy) * 0.5;
        v->w = scale * dx;
        v->h = scale * dy;
    }
    return v->w >= 1 && v->h >= 1;
}
static bool pv_svg_map(pv_plt_view v, double x, double y, double *u, double *z) {
    *u = v.left + (x - v.x0) / (v.x1 - v.x0) * v.w;
    *z = v.top + v.h - (y - v.y0) / (v.y1 - v.y0) * v.h;
    return fabs(*u) <= 1e10 && fabs(*z) <= 1e10;
}
static void pv_svg_labels(pv_surface *out, pv_plt_view v) {
    double cx = v.left + 0.5 * v.w;
    pv_svg_label(out, "title", cx, v.top - 11, v.title);
    pv_svg_label(out, "xlabel", cx, v.top + v.h + (v.xt ? 30 : 10), v.xlabel);
    pv_svg_label(out, "ylabel", v.left - (v.yt ? (double)v.yt * 8 + 20 : 10), v.top + v.h * 0.5,
                 v.ylabel);
}
static void pv_svg_segment(pv_surface *out, double x, double y, double u, double v);
static bool pv_svg_ticks(pv_surface *out, pv_plt_view v, const pv_layer *l) {
    pv_raster_style(out->raster, NULL, "#dbe3eb");
    const prpl_val_t *a = l->args;
    bool horiz = !strcmp(l->kind, "xticks");
    for (int64_t i = 0; i < pv_frame_len(a[0]); ++i) {
        double x, y, t = pv_plt_num(pv_at(a[0].as.list, i));
        if (!pv_svg_map(v, horiz ? t : v.x0, horiz ? v.y0 : t, &x, &y))
            return false;
        if (horiz)
            y = v.top + v.h + 10;
        else
            x = v.left - 5 - (double)v.yt * 4;
        pv_surface_append(out, "<g aria-hidden=\"true\" stroke=\"#dbe3eb\">");
        if (horiz)
            pv_svg_segment(out, x, v.top, x, v.top + v.h);
        else
            pv_svg_segment(out, v.left, y, v.left + v.w, y);
        pv_surface_append(out, "</g>");
        pv_svg_label(out, l->kind, x, y, pv_at(a[1].as.list, i).as.s);
        if (out->svg.len > 67108864)
            return false;
    }
    return true;
}
static void pv_svg_segment(pv_surface *out, double x, double y, double u, double v) {
    pv_raster_line(out->raster, x, y, u, v);
    pv_svg_write(out, "<line x1=\"%.3f\" y1=\"%.3f\" x2=\"%.3f\" y2=\"%.3f\"/>", x, y, u, v);
}
static void pv_svg_source(pv_surface *out, double x) {
    if (out->raster)
        return;
    char num[48];
    snprintf(num, sizeof num, "%.16e", x);
    char *e = strchr(num, 'e');
    if (!e)
        return;
    *e = 0;
    pv_svg_write(out, "%se%d", num, atoi(e + 1));
}
static bool pv_svg_bar(pv_surface *out, pv_plt_view v, double x, double y, const char *ink) {
    double zero, dummy, width = v.w / fabs(v.x1 - v.x0) * 0.8;
    if (width > 1e10 || !pv_svg_map(v, v.x0, 0, &dummy, &zero))
        return false;
    pv_raster_rect(out->raster, x - width * 0.5, fmin(zero, y), width, fabs(zero - y), ink);
    pv_svg_write(out, "<rect x=\"%.3f\" y=\"%.3f\" width=\"%.3f\" height=\"%.3f\" fill=\"%s\"/>",
                 x - width * 0.5, fmin(zero, y), width, fabs(zero - y), ink);
    return true;
}
static bool pv_svg_mark(pv_surface *out, pv_plt_view v, const pv_layer *l, int64_t i, double *px,
                        double *py, bool prev) {
    const prpl_val_t *a = l->args;
    const char *op = l->kind;
    double x = pv_plt_num(pv_at(a[0].as.list, i)), y = pv_plt_num(pv_at(a[1].as.list, i)), u, z;
    if (!pv_svg_map(v, x, y, &u, &z))
        return false;
    const char *ink =
        !strcmp(op, "scatter") ? pv_at(a[3].as.list, i).as.s : a[pv_plt_arity(op) - 2].as.s;
    if (!strcmp(op, "bar") && !pv_svg_bar(out, v, u, z, ink))
        return false;
    if (!strcmp(op, "errorbar")) {
        double e = pv_plt_num(pv_at(a[2].as.list, i)), dummy, lo, hi;
        if (!pv_svg_map(v, x, y - e, &dummy, &lo) || !pv_svg_map(v, x, y + e, &dummy, &hi))
            return false;
        pv_svg_segment(out, u, lo, u, hi);
    }
    if (!strcmp(op, "plot") && prev)
        pv_svg_segment(out, *px, *py, u, z);
    pv_raster_dot(out->raster, u, z, 3, ink);
    pv_svg_write(out,
                 "<circle cx=\"%.3f\" cy=\"%.3f\" r=\"3\" fill=\"%s\" stroke=\"none\" data-x=\"", u,
                 z, ink);
    pv_svg_source(out, x);
    pv_surface_append(out, "\" data-y=\"");
    pv_svg_source(out, y);
    pv_surface_append(out, "\"/>");
    *px = u;
    *py = z;
    return true;
}
static const char *pv_svg_series(pv_surface *out, pv_plt_view v, const pv_layer *l, int index) {
    const prpl_val_t *a = l->args;
    int n = pv_plt_arity(l->kind);
    const char *name = a[n - 3].as.s;
    const char *ink = !strcmp(l->kind, "scatter") ? pv_at(a[3].as.list, 0).as.s : a[n - 2].as.s;
    pv_svg_write(out, "<g class=\"%s\" aria-label=\"", l->kind);
    pv_svg_escape(out, name);
    pv_svg_write(out, "\" stroke=\"%s\" stroke-width=\"2\" fill=\"none\">", ink);
    pv_raster_style(out->raster, &v, ink);
    double px = 0, py = 0;
    bool prev = false;
    for (int64_t i = 0; i < pv_frame_len(a[0]); ++i) {
        if (pv_at(a[1].as.list, i).tag == PV_NULL) {
            prev = false;
            continue;
        }
        if (!pv_svg_mark(out, v, l, i, &px, &py, prev))
            return PRPL_MSG_PLOT_SCALE;
        prev = true;
        if (out->svg.len > 67108864)
            return PRPL_MSG_PLOT_SCENE;
    }
    pv_surface_append(out, "</g>");
    pv_raster_style(out->raster, NULL, ink);
    if (v.legend) {
        double x = v.left + 14, y = v.top + 12 + index * 18;
        pv_raster_dot(out->raster, x, y, 4, ink);
        pv_svg_write(out, "<circle class=\"key\" cx=\"%.3f\" cy=\"%.3f\" r=\"4\" fill=\"%s\"/>", x,
                     y, ink);
        pv_svg_label(out, "legend", x + 10 + (double)pv_svg_chars(name) * 4, y, name);
    }
    return NULL;
}
static const char *pv_svg_extra(pv_surface *out, pv_plt_view v, const pv_layer *l, int index);
static const char *pv_svg_colorbar(pv_surface *out, pv_plt_view v);
static const char *pv_svg_paint(pv_surface *out, pv_plt_view v, const pv_layer *l, int *index) {
    const char *op = l->kind;
    if (pv_plt_extra(op))
        return pv_svg_extra(out, v, l, (*index)++);
    if (!strcmp(op, "colorbar"))
        return pv_svg_colorbar(out, v);
    if (!strcmp(op, "text")) {
        double x, y;
        if (!pv_svg_map(v, pv_plt_num(l->args[0]), pv_plt_num(l->args[1]), &x, &y))
            return PRPL_MSG_PLOT_SCALE;
        pv_svg_label(out, "note", x, y, l->args[2].as.s);
    } else if (!strcmp(op, "plot") || !strcmp(op, "bar") || !strcmp(op, "scatter") ||
               !strcmp(op, "errorbar")) {
        pv_svg_write(out, "<g clip-path=\"url(#view%d)\">", (int)l->panel);
        const char *err = pv_svg_series(out, v, l, (*index)++);
        if (err)
            return err;
        pv_surface_append(out, "</g>");
    }
    return NULL;
}
static const char *pv_svg_panel(pv_surface *out, pv_figure f, const pv_layer *layers, int64_t p) {
    pv_plt_view v;
    if (!pv_svg_layout(&v, f, p, layers))
        return PRPL_MSG_PLOT_SCENE;
    pv_svg_write(out, "<g role=\"group\" data-panel=\"%d\" aria-label=\"", (int)p);
    pv_svg_escape(out, v.title);
    pv_surface_append(out, " ");
    pv_svg_escape(out, v.xlabel);
    pv_surface_append(out, " ");
    pv_svg_escape(out, v.ylabel);
    pv_svg_write(out,
                 "\"><clipPath id=\"view%d\"><rect x=\"%.3f\" y=\"%.3f\" width=\"%.3f\" "
                 "height=\"%.3f\"/></clipPath>",
                 (int)p, v.left, v.top, v.w, v.h);
    pv_svg_labels(out, v);
    for (int64_t i = 0; i < pv_frame_len(f.layers); ++i) {
        if (layers[i].panel != p)
            continue;
        const char *kind = layers[i].kind;
        if ((!strcmp(kind, "xticks") || !strcmp(kind, "yticks")) &&
            !pv_svg_ticks(out, v, layers + i))
            return out->svg.len > 67108864 ? PRPL_MSG_PLOT_SCENE : PRPL_MSG_PLOT_SCALE;
    }
    int index = 0;
    for (int64_t i = 0; i < pv_frame_len(f.layers); ++i) {
        if (layers[i].panel != p)
            continue;
        const char *err = pv_svg_paint(out, v, layers + i, &index);
        if (err)
            return err;
        if (out->svg.len > 67108864)
            return PRPL_MSG_PLOT_SCENE;
    }
    pv_surface_append(out, "</g>");
    return NULL;
}
static prpl_val_t pv_plt_draw(pv_figure f, const pv_layer *layers, int line) {
    pv_surface out = {0};
    int w = (int)f.width, h = (int)f.height;
    pv_svg_write(&out,
                 "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"%d\" height=\"%d\" viewBox=\"0 "
                 "0 %d %d\" role=\"img\" font-family=\"sans-serif\" font-size=\"12\" "
                 "text-anchor=\"middle\" dominant-baseline=\"central\" fill=\"#16293a\"><rect "
                 "width=\"%d\" height=\"%d\" fill=\"%s\"/>",
                 w, h, w, h, w, h, f.bg.as.s);
    for (int64_t p = 0; p < f.rows * f.columns; ++p) {
        const char *err = pv_svg_panel(&out, f, layers, p);
        if (err)
            return pv_signal_error(err, line);
    }
    pv_surface_append(&out, "</svg>");
    return pv_text(out.svg.data);
}
#endif
