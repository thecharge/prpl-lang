#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static bool pv_plt_extra(const char *op) {
    return !strcmp(op, "hist") || !strcmp(op, "boxplot") || !strcmp(op, "fill_between") ||
           !strcmp(op, "contour") || !strcmp(op, "imshow");
}
static double pv_plt_at(prpl_val_t list, int64_t i) { return pv_plt_num(pv_at(list.as.list, i)); }
static bool pv_plt_image_shape(const prpl_val_t *a, int64_t *count, bool contour) {
    int64_t rows = pv_signal_size(a[0]), min = contour ? 2 : 1;
    if (rows < min)
        return false;
    int64_t width = pv_signal_size(pv_at(a[0].as.list, 0));
    if (width < min || rows > PV_SIGNAL_LIMIT / width)
        return false;
    *count = rows * width;
    for (int64_t i = 0; i < rows; ++i)
        if (!pv_plt_series(pv_at(a[0].as.list, i), width, false))
            return false;
    double level = pv_plt_num(a[1]);
    if (contour)
        return isfinite(level);
    double span = pv_plt_num(a[2]) - level;
    return span > 0 && isfinite(span);
}
static bool pv_plt_bins(prpl_val_t edges, int64_t *count) {
    int64_t n = pv_signal_size(edges);
    if (n < 2 || !pv_plt_series(edges, n, false))
        return false;
    for (int64_t i = 1; i < n; ++i)
        if (pv_plt_at(edges, i) <= pv_plt_at(edges, i - 1))
            return false;
    *count += n;
    return true;
}
static bool pv_plt_special(const char *op, const prpl_val_t *a, int64_t *count) {
    if (!strcmp(op, "imshow"))
        return pv_plt_image_shape(a, count, false);
    int n = pv_plt_arity(op);
    if (!pv_plt_text(a[n - 3]) || !pv_plt_color(a[n - 2]))
        return false;
    if (!strcmp(op, "contour"))
        return pv_plt_image_shape(a, count, true);
    *count = pv_signal_size(a[0]);
    if (!pv_plt_series(a[0], *count, false))
        return false;
    if (!strcmp(op, "hist"))
        return pv_plt_bins(a[1], count);
    if (!strcmp(op, "fill_between"))
        return pv_plt_series(a[1], *count, true) && pv_plt_series(a[2], *count, true);
    return !strcmp(op, "boxplot");
}
static void pv_svg_rect(pv_surface *out, double x, double y, double w, double h, const char *ink) {
    pv_raster_rect(out->raster, x, y, w, h, ink);
    pv_svg_write(out, "<rect x=\"%.3f\" y=\"%.3f\" width=\"%.3f\" height=\"%.3f\" fill=\"%s\"/>", x,
                 y, w, h, ink);
}
static int64_t pv_svg_bin(prpl_val_t bins, double x, int64_t n) {
    if (x < pv_plt_at(bins, 0) || x > pv_plt_at(bins, n))
        return -1;
    int64_t lo = 0, hi = n;
    while (hi - lo > 1) {
        int64_t mid = lo + (hi - lo) / 2;
        if (pv_plt_at(bins, mid) <= x)
            lo = mid;
        else
            hi = mid;
    }
    return lo;
}
static bool pv_svg_hist(pv_surface *out, pv_plt_view v, const prpl_val_t *a) {
    int64_t n = pv_frame_len(a[1]) - 1;
    int *counts = prpl_rt_alloc_raw((size_t)n * sizeof(int));
    memset(counts, 0, (size_t)n * sizeof(int));
    for (int64_t i = 0; i < pv_frame_len(a[0]); ++i) {
        int64_t bin = pv_svg_bin(a[1], pv_plt_at(a[0], i), n);
        if (bin >= 0)
            counts[bin]++;
    }
    for (int64_t i = 0; i < n; ++i) {
        double left, base, right, top;
        if (!pv_svg_map(v, pv_plt_at(a[1], i), 0, &left, &base) ||
            !pv_svg_map(v, pv_plt_at(a[1], i + 1), counts[i], &right, &top))
            return false;
        pv_svg_write(out, "<g data-count=\"%d\">", counts[i]);
        pv_svg_rect(out, fmin(left, right), fmin(top, base), fabs(right - left), fabs(top - base),
                    a[3].as.s);
        pv_surface_append(out, "</g>");
    }
    return true;
}
static bool pv_svg_box(pv_surface *out, pv_plt_view v, const prpl_val_t *a) {
    int64_t n = pv_frame_len(a[0]);
    double *data = prpl_rt_alloc_raw((size_t)n * sizeof(double));
    for (int64_t i = 0; i < n; ++i)
        data[i] = pv_plt_at(a[0], i);
    qsort(data, (size_t)n, sizeof(double), pv_cmp_f64_total);
    double q1 = pv_frame_quartile(data, n, 1), q3 = pv_frame_quartile(data, n, 3),
           margin = 1.5 * (q3 - q1);
    int64_t lo = 0, hi = n;
    while (lo < n && data[lo] < q1 - margin)
        ++lo;
    while (hi > lo && data[hi - 1] > q3 + margin)
        --hi;
    if (hi <= lo)
        return false;
    double center = v.left + v.w * 0.5, radius = v.w * 0.15, dummy;
    double y[] = {data[lo], data[hi - 1], pv_frame_quartile(data, n, 2), q1, q3};
    for (size_t i = 0; i < 5; ++i)
        if (!pv_svg_map(v, v.x0, y[i], &dummy, &y[i]))
            return false;
    pv_svg_segment(out, center, y[0], center, y[1]);
    for (int i = 0; i < 3; ++i)
        pv_svg_segment(out, center - radius, y[i], center + radius, y[i]);
    pv_svg_rect(out, center - radius, fmin(y[3], y[4]), 2 * radius, fabs(y[3] - y[4]), "none");
    for (int64_t i = 0; i < n; ++i) {
        if (i >= lo && i < hi)
            continue;
        double pos;
        if (!pv_svg_map(v, v.x0, data[i], &dummy, &pos))
            return false;
        pv_raster_dot(out->raster, center, pos, 2, a[2].as.s);
        pv_svg_write(out, "<circle cx=\"%.3f\" cy=\"%.3f\" r=\"2\" fill=\"%s\" data-y=\"", center,
                     pos, a[2].as.s);
        pv_svg_source(out, data[i]);
        pv_surface_append(out, "\"/>");
    }
    return true;
}
static bool pv_svg_boundary(pv_surface *out, pv_plt_view v, const prpl_val_t *a, int64_t first,
                            int64_t end, bool upper) {
    for (int64_t i = first; i < end; ++i) {
        int64_t j = upper ? end - 1 - (i - first) : i;
        double x, y;
        if (!pv_svg_map(v, pv_plt_at(a[0], j), pv_plt_at(a[upper ? 2 : 1], j), &x, &y))
            return false;
        pv_svg_write(out, "%.3f,%.3f ", x, y);
    }
    return true;
}
static bool pv_band_segment(pv_raster *r, pv_plt_view v, const prpl_val_t *a, int64_t first,
                            int64_t end) {
    pv_band_point last = {0};
    for (int64_t j = first; j < end; j++) {
        pv_band_point cur;
        double x = pv_plt_at(a[0], j);
        if (!pv_svg_map(v, x, pv_plt_at(a[1], j), &cur.x, &cur.lo) ||
            !pv_svg_map(v, x, pv_plt_at(a[2], j), &cur.x, &cur.hi))
            return false;
        if (j > first)
            pv_raster_band(r, last, cur, a[4].as.s);
        last = cur;
    }
    return true;
}
static bool pv_svg_fill(pv_surface *out, pv_plt_view v, const prpl_val_t *a) {
    int64_t first = 0, n = pv_frame_len(a[0]);
    for (int64_t i = 0; i <= n; ++i) {
        if (i < n && pv_at(a[1].as.list, i).tag != PV_NULL && pv_at(a[2].as.list, i).tag != PV_NULL)
            continue;
        if (i > first + 1 && out->raster) {
            if (!pv_band_segment(out->raster, v, a, first, i))
                return false;
        } else if (i > first + 1) {
            pv_svg_write(out, "<polygon fill=\"%s\" points=\"", a[4].as.s);
            if (!pv_svg_boundary(out, v, a, first, i, false) ||
                !pv_svg_boundary(out, v, a, first, i, true))
                return false;
            pv_surface_append(out, "\"/>");
        }
        first = i + 1;
    }
    return true;
}
static void pv_svg_ramp(char ink[8], double t) {
    unsigned red = (unsigned)round(255 * fmin(1.0, fmax(0.0, t)));
    snprintf(ink, 8, "#%02x00%02x", red, 255 - red);
}
static bool pv_svg_image(pv_surface *out, pv_plt_view v, const prpl_val_t *a) {
    double low = pv_plt_num(a[1]), high = pv_plt_num(a[2]);
    int64_t rows = pv_frame_len(a[0]);
    double h = v.h / (double)rows;
    for (int64_t i = 0; i < rows; ++i) {
        prpl_val_t row = pv_at(a[0].as.list, i);
        double w = v.w / (double)pv_frame_len(row);
        for (int64_t j = 0; j < pv_frame_len(row); ++j) {
            char ink[8];
            pv_svg_ramp(ink, (pv_plt_at(row, j) - low) / (high - low));
            pv_svg_rect(out, v.left + (double)j * w, v.top + (double)i * h, w, h, ink);
        }
        if (out->svg.len > 67108864)
            return false;
    }
    return true;
}
static const char *pv_svg_colorbar(pv_surface *out, pv_plt_view v) {
    if (!v.image)
        return PRPL_MSG_PLOT_DATA;
    double left = v.left + v.w + 4;
    pv_surface_append(out, "<g class=\"colorbar\">");
    for (int i = 0; i < 32; ++i) {
        char ink[8];
        pv_svg_ramp(ink, 1.0 - (double)i / 31.0);
        pv_svg_rect(out, left, v.top + i * v.h / 32, 8, v.h / 32, ink);
    }
    for (int i = 2; i >= 1; --i) {
        char s[330];
        snprintf(s, sizeof s, "%.3f", pv_plt_num(v.image[i]));
        pv_svg_label(out, "limit", left + 29, i == 2 ? v.top + 7 : v.top + v.h - 7, s);
    }
    pv_surface_append(out, "</g>");
    return NULL;
}
typedef struct {
    double x, y;
} pv_svg_point;
static void pv_svg_cell(pv_surface *out, const double values[4], double level, double left,
                        double top, double w, double h) {
    double scale = fabs(level), d[4];
    for (int i = 0; i < 4; ++i)
        scale = fmax(scale, fabs(values[i]));
    if (scale == 0.0)
        return;
    for (int i = 0; i < 4; ++i)
        d[i] = values[i] / scale - level / scale;
    pv_svg_point cross[4];
    int n = 0;
    for (int j = 0; j < 4; ++j) {
        int k = (j + 1) % 4;
        if ((values[j] < level) == (values[k] < level))
            continue;
        double t = d[j] / (d[j] - d[k]);
        switch (j) {
        case 0:
            cross[n++] = (pv_svg_point){left + t * w, top};
            break;
        case 1:
            cross[n++] = (pv_svg_point){left + w, top + t * h};
            break;
        case 2:
            cross[n++] = (pv_svg_point){left + (1 - t) * w, top + h};
            break;
        default:
            cross[n++] = (pv_svg_point){left, top + (1 - t) * h};
            break;
        }
    }
    int start = n == 4 && d[0] * d[2] < d[1] * d[3] ? 1 : 0;
    for (int j = 0; j < n; j += 2) {
        pv_svg_point a = cross[(start + j) % n], b = cross[(start + j + 1) % n];
        pv_svg_segment(out, a.x, a.y, b.x, b.y);
    }
}
static bool pv_svg_contour(pv_surface *out, pv_plt_view v, const prpl_val_t *a) {
    int64_t rows = pv_frame_len(a[0]), cols = pv_frame_len(pv_at(a[0].as.list, 0));
    double h = v.h / (double)(rows - 1), w = v.w / (double)(cols - 1);
    for (int64_t i = 0; i < rows - 1; ++i) {
        prpl_val_t upper = pv_at(a[0].as.list, i), lower = pv_at(a[0].as.list, i + 1);
        for (int64_t j = 0; j < cols - 1; ++j) {
            double values[] = {pv_plt_at(upper, j), pv_plt_at(upper, j + 1),
                               pv_plt_at(lower, j + 1), pv_plt_at(lower, j)};
            pv_svg_cell(out, values, pv_plt_num(a[1]), v.left + (double)j * w,
                        v.top + (double)i * h, w, h);
        }
        if (out->svg.len > 67108864)
            return false;
    }
    return true;
}
static bool pv_svg_stat(pv_surface *out, pv_plt_view v, const pv_layer *l) {
    if (!strcmp(l->kind, "hist"))
        return pv_svg_hist(out, v, l->args);
    if (!strcmp(l->kind, "fill_between"))
        return pv_svg_fill(out, v, l->args);
    if (!strcmp(l->kind, "boxplot"))
        return pv_svg_box(out, v, l->args);
    if (!strcmp(l->kind, "imshow"))
        return pv_svg_image(out, v, l->args);
    return pv_svg_contour(out, v, l->args);
}
static const char *pv_svg_extra(pv_surface *out, pv_plt_view v, const pv_layer *l, int index) {
    const prpl_val_t *a = l->args;
    bool image = !strcmp(l->kind, "imshow");
    int n = pv_plt_arity(l->kind);
    const char *name = image ? "image" : a[n - 3].as.s, *ink = image ? "none" : a[n - 2].as.s;
    pv_svg_write(out, "<g clip-path=\"url(#view%d)\" class=\"%s\" aria-label=\"", (int)l->panel,
                 l->kind);
    pv_svg_escape(out, name);
    pv_svg_write(out, "\" fill=\"none\" stroke=\"%s\">", ink);
    pv_raster_style(out->raster, &v, ink);
    if (!pv_svg_stat(out, v, l))
        return out->svg.len > 67108864 ? PRPL_MSG_PLOT_SCENE : PRPL_MSG_PLOT_SCALE;
    pv_surface_append(out, "</g>");
    pv_raster_style(out->raster, NULL, ink);
    if (v.legend && !image) {
        double x = v.left + 14, y = v.top + 12 + index * 18;
        pv_raster_dot(out->raster, x, y, 4, ink);
        pv_svg_write(out, "<circle class=\"key\" cx=\"%.3f\" cy=\"%.3f\" r=\"4\" fill=\"%s\"/>", x,
                     y, ink);
        pv_svg_label(out, "legend", x + 10 + (double)pv_svg_chars(name) * 4, y, name);
    }
    return NULL;
}
#endif
