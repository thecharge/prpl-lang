#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#define BPE_ROWS(a) (sizeof(a) / sizeof((a)[0]))
#define BPE_NFC_EXPANSION 16u

typedef struct {
    uint32_t cp, cls;
    size_t start, end;
} bpe_point;

typedef struct {
    uint8_t *bytes;
    size_t len;
    bpe_point *source;
} bpe_normalized;

static size_t bpe_read_cp(const uint8_t *p, size_t n, size_t pos, uint32_t *cp) {
    size_t width = pv_utf8_step(p, n, pos);
    if (width < 2) {
        *cp = p[pos];
        return pos + 1;
    }
    *cp = p[pos] & (0x7fu >> width);
    for (size_t j = 1; j < width; j++)
        *cp = (*cp << 6) | (p[pos + j] & 63u);
    return pos + width;
}

static size_t bpe_write_cp(uint8_t *p, uint32_t cp) {
    size_t w = cp < 128 ? 1 : (cp < 2048 ? 2 : (cp < 65536 ? 3 : 4));
    for (size_t i = w - 1; i > 0; i--) {
        p[i] = 0x80u | (cp & 63u);
        cp >>= 6;
    }
    const uint8_t prefix[] = {0, 0, 0xc0, 0xe0, 0xf0};
    p[0] = prefix[w] | (uint8_t)cp;
    return w;
}

static const uint32_t *bpe_properties(uint32_t cp) {
    size_t lo = 0, hi = BPE_ROWS(bpe_classes);
    while (lo + 1 < hi) {
        size_t mid = (lo + hi) / 2;
        if (bpe_classes[mid][0] <= cp)
            lo = mid;
        else
            hi = mid;
    }
    return bpe_classes[lo];
}

static size_t bpe_class_after(const uint8_t *p, size_t n, size_t i, uint32_t *kind) {
    uint32_t cp;
    size_t end = bpe_read_cp(p, n, i, &cp);
    *kind = bpe_properties(cp)[1];
    return end;
}

static size_t bpe_boundary(const uint8_t *p, size_t n, size_t i) {
    uint32_t kind, other;
    size_t end = bpe_class_after(p, n, i, &kind), last = i;
    if (p[i] == 32 && end < n) {
        size_t look = bpe_class_after(p, n, end, &other);
        if (other != 4) {
            kind = other;
            last = end;
            end = look;
        }
    }
    while (end < n) {
        size_t next = bpe_class_after(p, n, end, &other);
        if (other != kind)
            return kind == 4 && last > i ? last : end;
        last = end;
        end = next;
    }
    return end;
}

static void bpe_decompose(uint32_t cp, uint32_t *dst) {
    if (cp >= 0xac00 && cp < 0xd7a4) {
        uint32_t s = cp - 0xac00;
        dst[0] = 0x1100 + s / 588;
        dst[1] = 0x1161 + s % 588 / 28;
        dst[2] = s % 28 ? 0x11a7 + s % 28 : 0;
        return;
    }
    size_t lo = 0, hi = BPE_ROWS(bpe_expanded);
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        if (bpe_expanded[mid][0] < cp)
            lo = mid + 1;
        else
            hi = mid;
    }
    if (lo < BPE_ROWS(bpe_expanded) && bpe_expanded[lo][0] == cp)
        memcpy(dst, bpe_expanded[lo] + 1, 4 * sizeof(*dst));
    else
        dst[0] = cp;
}

static uint32_t bpe_compose_hangul(uint32_t a, uint32_t b) {
    if (a >= 0x1100 && a < 0x1113 && b >= 0x1161 && b < 0x1176)
        return 0xac00 + ((a - 0x1100) * 21 + b - 0x1161) * 28;
    if (a >= 0xac00 && a < 0xd7a4 && (a - 0xac00) % 28 == 0 && b >= 0x11a8 && b < 0x11c3)
        return a + b - 0x11a7;
    return 0;
}

static uint32_t bpe_compose(uint32_t a, uint32_t b) {
    uint32_t joined = bpe_compose_hangul(a, b);
    if (joined)
        return joined;
    size_t lo = 0, hi = BPE_ROWS(bpe_pairs);
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        const uint32_t *pair = bpe_pairs[mid];
        if (pair[0] == a && pair[1] == b)
            return pair[2];
        if (pair[0] < a || (pair[0] == a && pair[1] < b))
            lo = mid + 1;
        else
            hi = mid;
    }
    return 0;
}

static int bpe_order_marks(const void *x, const void *y) {
    const bpe_point *a = x, *b = y;
    if (a->cls != b->cls)
        return (int)a->cls - (int)b->cls;
    return (a->start > b->start) - (a->start < b->start);
}

static size_t bpe_ordered_points(const uint8_t *p, size_t n, bpe_point *pts) {
    size_t start = 0, count = 0;
    for (size_t i = 0; i < n;) {
        uint32_t cp, parts[4] = {0};
        size_t end = bpe_read_cp(p, n, i, &cp);
        bpe_decompose(cp, parts);
        for (unsigned j = 0; j < 4 && (!j || parts[j]); j++) {
            uint32_t cls = bpe_properties(parts[j])[2];
            if (!cls) {
                if (count - start > 1)
                    qsort(pts + start, count - start, sizeof(*pts), bpe_order_marks);
                start = count + 1;
            }
            pts[count++] = (bpe_point){parts[j], cls, i, end};
        }
        i = end;
    }
    if (count - start > 1)
        qsort(pts + start, count - start, sizeof(*pts), bpe_order_marks);
    return count;
}

static size_t bpe_recompose(bpe_point *pts, size_t n) {
    uint32_t prev = 0;
    size_t starter = 0, used = 0;
    for (size_t i = 0; i < n; i++) {
        bpe_point item = pts[i];
        if (used && (!prev || prev < item.cls)) {
            bpe_point *base = pts + starter;
            uint32_t cp = bpe_compose(base->cp, item.cp);
            if (cp) {
                base->cp = cp;
                if (item.start < base->start)
                    base->start = item.start;
                if (item.end > base->end)
                    base->end = item.end;
                continue;
            }
        }
        if (!item.cls)
            starter = used;
        prev = item.cls;
        pts[used++] = item;
    }
    return used;
}

static bool bpe_normalize(const uint8_t *bytes, size_t n, bool offsets, bpe_normalized *out) {
    if (n > PTRDIFF_MAX / BPE_NFC_EXPANSION / sizeof(bpe_point) || !pv_utf8_valid_bytes(bytes, n))
        return false;
    bpe_point *pts = malloc(n * 4 * sizeof(*pts));
    uint8_t *text = malloc(n * BPE_NFC_EXPANSION);
    bpe_point *source = offsets ? malloc(n * BPE_NFC_EXPANSION * sizeof(*pts)) : NULL;
    if (!pts || !text || (offsets && !source)) {
        free(pts);
        free(text);
        free(source);
        return false;
    }
    size_t count = bpe_recompose(pts, bpe_ordered_points(bytes, n, pts));
    size_t used = 0;
    for (size_t i = 0; i < count; i++) {
        size_t w = bpe_write_cp(text + used, pts[i].cp);
        if (offsets)
            for (size_t j = 0; j < w; j++)
                source[used + j] = pts[i];
        used += w;
    }
    free(pts);
    *out = (bpe_normalized){text, used, source};
    return true;
}
#endif
