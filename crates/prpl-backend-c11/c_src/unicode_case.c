static const prpl_case_entry *pv_case_lookup(const unsigned char *p, size_t width) {
    uint32_t scalar = width == 1 ? *p : (*p & (0x7Fu >> width));
    for (size_t i = 1; i < width; ++i)
        scalar = (scalar << 6) | (p[i] & 63u);
    size_t start = 0, end = sizeof(prpl_case_table) / sizeof(prpl_case_table[0]);
    while (start < end) {
        size_t mid = start + (end - start) / 2;
        const prpl_case_entry *entry = &prpl_case_table[mid];
        if (entry->scalar == scalar)
            return entry;
        if (entry->scalar < scalar)
            start = mid + 1;
        else
            end = mid;
    }
    return NULL;
}

static bool pv_followed_by_cased(const unsigned char *p) {
    while (*p) {
        size_t width = prpl_utf8_width(p);
        const prpl_case_entry *next = pv_case_lookup(p, width);
        if (!next || next->context != 2)
            return next && next->context == 1;
        p += width;
    }
    return false;
}

static prpl_val_t pv_change_case(const char *text, bool upper) {
    prpl_sbuf_t result = {0};
    bool preceded = false;
    const unsigned char *p = (const unsigned char *)text;
    while (*p) {
        size_t width = prpl_utf8_width(p);
        const prpl_case_entry *entry = pv_case_lookup(p, width);
        const char *mapped = entry ? (upper ? entry->upper : entry->lower) : "";
        if (!upper && entry && entry->scalar == 0x3A3u && preceded &&
            !pv_followed_by_cased(p + width))
            mapped = "\xCF\x82";
        if (*mapped)
            sb_append(&result, mapped);
        else
            sb_append_n(&result, (const char *)p, width);
        if (!entry || entry->context != 2)
            preceded = entry && entry->context == 1;
        p += width;
    }
    return pv_text(result.data ? result.data : "");
}
