#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    double x0, x1, y0, y1, left, top, w, h, ramp;
    const prpl_val_t *image;
    const char *title, *xlabel, *ylabel;
    bool legend, xt, equal, tight;
    size_t yt;
} pv_plt_view;
static size_t pv_svg_chars(const char *s) {
    size_t count = 0;
    for (; *s; ++s)
        count += ((unsigned char)*s & 192) != 128;
    return count;
}

/* The SVG and bitmap paths share one panel transform. Coordinates are clipped
 * before iteration. Count coverage work separately from the memory limit. */
typedef struct {
    int width, height, left, top, right, bottom;
    int64_t budget;
    uint32_t *pixels, stroke;
} pv_raster;
typedef struct {
    prpl_sbuf_t svg;
    pv_raster *raster;
} pv_surface;
static void pv_surface_append(pv_surface *out, const char *s) {
    if (!out->raster)
        sb_append(&out->svg, s);
}
static uint32_t pv_raster_color(const char *s) {
    return *s == '#' ? ((uint32_t)strtoul(s + 1, NULL, 16) << 8) | 255u : 255u;
}
static int pv_pixel(double x) { return (int)floor(fmax(-1e8, fmin(1e8, x))); }
static int pv_bound(double x) { return pv_pixel(x + 0.5); }
static int pv_px_min(int a, int b) { return a < b ? a : b; }
static int pv_px_max(int a, int b) { return a > b ? a : b; }
static void pv_raster_style(pv_raster *r, const pv_plt_view *v, const char *color) {
    if (!r)
        return;
    r->stroke = pv_raster_color(color);
    r->left = v ? pv_px_max(0, pv_bound(v->left)) : 0;
    r->top = v ? pv_px_max(0, pv_bound(v->top)) : 0;
    r->right = v ? pv_px_min(r->width, pv_bound(v->left + v->w)) : r->width;
    r->bottom = v ? pv_px_min(r->height, pv_bound(v->top + v->h)) : r->height;
}
static bool pv_raster_spend(pv_raster *r, int64_t n) {
    if (r->budget < 0)
        return false;
    r->budget -= n;
    return r->budget >= 0;
}
static void pv_raster_put(pv_raster *r, int x, int y, uint32_t ink) {
    if (x >= r->left && x < r->right && y >= r->top && y < r->bottom)
        r->pixels[y * r->width + x] = ink;
}
static int pv_raster_sample(double start, double end, int pos, double low, double high) {
    if (end <= start)
        return pv_pixel(low);
    double t = fmin(1, fmax(0, (pos + 0.5 - start) / (end - start)));
    return pv_pixel(low + (high - low) * t);
}
static void pv_raster_line(pv_raster *r, double x, double y, double u, double v) {
    if (!r)
        return;
    bool vertical = fabs(v - y) > fabs(u - x);
    double start = vertical ? y : x, end = vertical ? v : u, low = vertical ? x : y,
           high = vertical ? u : v;
    if (start > end) {
        double a = start, b = low;
        start = end;
        end = a;
        low = high;
        high = b;
    }
    int first = pv_px_max(vertical ? r->top : r->left, pv_pixel(start));
    int last = pv_px_min(vertical ? r->bottom : r->right, pv_pixel(end) + 1);
    if (first >= last || !pv_raster_spend(r, last - first))
        return;
    for (int pos = first; pos < last; pos++) {
        int at = pv_raster_sample(start, end, pos, low, high);
        pv_raster_put(r, vertical ? at : pos, vertical ? pos : at, r->stroke);
    }
}
static void pv_raster_rect(pv_raster *r, double x, double y, double w, double h,
                           const char *color) {
    if (!r)
        return;
    if (!strcmp(color, "none")) {
        pv_raster_line(r, x, y, x + w, y);
        pv_raster_line(r, x, y + h, x + w, y + h);
        pv_raster_line(r, x, y, x, y + h);
        pv_raster_line(r, x + w, y, x + w, y + h);
        return;
    }
    int x0 = pv_px_max(r->left, pv_bound(x)), x1 = pv_px_min(r->right, pv_bound(x + w));
    int y0 = pv_px_max(r->top, pv_bound(y)), y1 = pv_px_min(r->bottom, pv_bound(y + h));
    if (x1 <= x0 || y1 <= y0 || !pv_raster_spend(r, (int64_t)(x1 - x0) * (y1 - y0)))
        return;
    uint32_t ink = pv_raster_color(color);
    for (int row = y0; row < y1; ++row)
        for (int col = x0; col < x1; ++col)
            pv_raster_put(r, col, row, ink);
}
static void pv_raster_dot(pv_raster *r, double x, double y, double radius, const char *color) {
    if (!r || !pv_raster_spend(r, 100))
        return;
    uint32_t ink = pv_raster_color(color);
    int end = pv_px_min(r->bottom, pv_bound(y + radius)),
        last = pv_px_min(r->right, pv_bound(x + radius));
    for (int row = pv_px_max(r->top, pv_pixel(y - radius)); row < end; row++)
        for (int col = pv_px_max(r->left, pv_pixel(x - radius)); col < last; col++) {
            double dx = col + 0.5 - x, dy = row + 0.5 - y;
            if (dx * dx + dy * dy <= radius * radius)
                pv_raster_put(r, col, row, ink);
        }
}
typedef struct {
    double x, lo, hi;
} pv_band_point;
static void pv_raster_band(pv_raster *r, pv_band_point a, pv_band_point b, const char *color) {
    if (a.x > b.x) {
        pv_band_point t = a;
        a = b;
        b = t;
    }
    uint32_t ink = pv_raster_color(color);
    int end = pv_px_min(r->right, pv_bound(b.x));
    for (int col = pv_px_max(r->left, pv_bound(a.x)); col < end; col++) {
        int lo = pv_raster_sample(a.x, b.x, col, a.lo, b.lo),
            hi = pv_raster_sample(a.x, b.x, col, a.hi, b.hi);
        int start = pv_px_max(r->top, pv_px_min(lo, hi)),
            stop = pv_px_min(r->bottom, pv_px_max(lo, hi));
        if (!pv_raster_spend(r, 1 + pv_px_max(0, stop - start)))
            return;
        for (int row = start; row < stop; row++)
            pv_raster_put(r, col, row, ink);
    }
}
static const uint8_t *pv_raster_glyph(uint32_t code) {
    size_t i = 0, n = sizeof pv_glyphs / sizeof *pv_glyphs, hi = n;
    while (i < hi) {
        size_t mid = (i + hi) / 2;
        if (pv_glyphs[mid].code < code)
            i = mid + 1;
        else
            hi = mid;
    }
    return pv_glyphs[i < n && pv_glyphs[i].code == code ? i : n - 1].rows;
}
static void pv_raster_label(pv_raster *r, double x, double y, const char *s, bool vertical) {
    int n = (int)pv_svg_chars(s);
    if (!pv_raster_spend(r, n * 35))
        return;
    int cx = pv_pixel(fmin(10000, fmax(-10000, x))), cy = pv_pixel(fmin(10000, fmax(-10000, y)));
    int offset = -3 * n;
    const unsigned char *p = (const unsigned char *)s;
    while (*p) {
        unsigned lead = *p++;
        unsigned more = lead < 192 ? 0 : lead < 224 ? 1 : lead < 240 ? 2 : 3;
        uint32_t code = more ? lead & (63u >> more) : lead;
        for (unsigned j = 0; j < more && (*p & 192) == 128; j++)
            code = (code << 6) | (*p++ & 63);
        const uint8_t *rows = pv_raster_glyph(code);
        for (int dy = -3; dy <= 3; dy++)
            for (int dx = 0; dx < 5; dx++)
                if (rows[dy + 3] & (16 >> dx))
                    pv_raster_put(r, vertical ? cx + dy : cx + offset + dx,
                                  vertical ? cy - offset - dx : cy + dy, 0x16293affu);
        offset += 6;
    }
}
#endif
