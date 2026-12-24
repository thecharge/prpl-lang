static uint32_t pv_decode_scalar(const unsigned char *p, size_t width) {
    uint32_t scalar = width == 1 ? *p : (*p & (0x7Fu >> width));
    for (size_t i = 1; i < width; ++i)
        scalar = (scalar << 6) | (p[i] & 63u);
    return scalar;
}

static size_t pv_encode_utf8(uint32_t cp, char out[4]) {
    if (cp < 0x80u) {
        out[0] = (char)cp;
        return 1u;
    }
    if (cp < 0x800u) {
        out[0] = (char)(0xC0u | (cp >> 6));
        out[1] = (char)(0x80u | (cp & 0x3Fu));
        return 2u;
    }
    if (cp < 0x10000u) {
        out[0] = (char)(0xE0u | (cp >> 12));
        out[1] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
        out[2] = (char)(0x80u | (cp & 0x3Fu));
        return 3u;
    }
    out[0] = (char)(0xF0u | (cp >> 18));
    out[1] = (char)(0x80u | ((cp >> 12) & 0x3Fu));
    out[2] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
    out[3] = (char)(0x80u | (cp & 0x3Fu));
    return 4u;
}

static uint8_t pv_case_ctx(uint32_t scalar) {
    size_t lo = 0u, hi = sizeof(prpl_case_ctx) / sizeof(prpl_case_ctx[0]);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        const prpl_ctx_range *r = &prpl_case_ctx[mid];
        if (scalar < r->first)
            hi = mid;
        else if (scalar >= r->first + r->count)
            lo = mid + 1u;
        else
            return r->cls;
    }
    return 0u;
}

static bool pv_case_range_map(uint32_t scalar, const prpl_case_range *tbl, size_t n,
                              uint32_t *out) {
    size_t lo = 0u, hi = n;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        const prpl_case_range *r = &tbl[mid];
        uint32_t last = r->first + (uint32_t)(r->count - 1u) * (uint32_t)r->step;
        if (scalar < r->first)
            hi = mid;
        else if (scalar > last)
            lo = mid + 1u;
        else {
            if ((scalar - r->first) % (uint32_t)r->step != 0u)
                return false;
            *out = (uint32_t)((int64_t)scalar + (int64_t)r->delta);
            return true;
        }
    }
    return false;
}

static const char *pv_case_exc_map(uint32_t scalar, const prpl_case_exc *tbl, size_t n) {
    size_t lo = 0u, hi = n;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        if (tbl[mid].scalar == scalar)
            return tbl[mid].mapped;
        if (tbl[mid].scalar < scalar)
            lo = mid + 1u;
        else
            hi = mid;
    }
    return NULL;
}

static bool pv_followed_by_cased(const unsigned char *p, const unsigned char *end) {
    while (p < end) {
        size_t width = prpl_utf8_width(p);
        uint8_t cls = pv_case_ctx(pv_decode_scalar(p, width));
        if (cls != 2u)
            return cls == 1u;
        p += width;
    }
    return false;
}

static void pv_append_mapped_scalar(prpl_sbuf_t *result, const unsigned char *p, size_t width,
                                    uint32_t scalar, bool upper, bool preceded,
                                    const unsigned char *end) {
    if (!upper && scalar == 0x3A3u && preceded && !pv_followed_by_cased(p + width, end)) {
        sb_append_n(result, "\xCF\x82", 2u);
        return;
    }
    const prpl_case_range *ranges = upper ? prpl_upper_ranges : prpl_lower_ranges;
    size_t n_ranges = upper ? (sizeof(prpl_upper_ranges) / sizeof(prpl_upper_ranges[0]))
                            : (sizeof(prpl_lower_ranges) / sizeof(prpl_lower_ranges[0]));
    uint32_t mapped_cp = 0u;
    if (pv_case_range_map(scalar, ranges, n_ranges, &mapped_cp)) {
        char buf[4];
        sb_append_n(result, buf, pv_encode_utf8(mapped_cp, buf));
        return;
    }
    const prpl_case_exc *excs = upper ? prpl_upper_exc : prpl_lower_exc;
    size_t n_excs = upper ? (sizeof(prpl_upper_exc) / sizeof(prpl_upper_exc[0]))
                          : (sizeof(prpl_lower_exc) / sizeof(prpl_lower_exc[0]));
    const char *exc = pv_case_exc_map(scalar, excs, n_excs);
    if (exc)
        sb_append(result, exc);
    else
        sb_append_n(result, (const char *)p, width);
}

static prpl_val_t pv_change_case(prpl_val_t text, bool upper) {
    prpl_sbuf_t result = {0};
    bool preceded = false;
    const unsigned char *p = (const unsigned char *)text.as.s;
    const unsigned char *end = p + pv_text_bytes(text);
    while (p < end) {
        size_t width = prpl_utf8_width(p);
        uint32_t scalar = pv_decode_scalar(p, width);
        pv_append_mapped_scalar(&result, p, width, scalar, upper, preceded, end);
        uint8_t cls = pv_case_ctx(scalar);
        if (cls != 2u)
            preceded = (cls == 1u);
        p += width;
    }
    return pv_text_n(result.data, result.len);
}
