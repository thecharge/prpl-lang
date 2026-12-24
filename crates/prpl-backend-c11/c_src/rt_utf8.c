static int pv_utf8_cont(uint8_t b) { return (b & 0xC0) == 0x80; }

static size_t pv_utf8_step_wide(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if ((c & 0xF0) == 0xE0 && i + 2 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2])) {
        uint32_t cp = ((uint32_t)(c & 0x0F) << 12) | ((uint32_t)(buf[i + 1] & 0x3F) << 6) |
                      (uint32_t)(buf[i + 2] & 0x3F);
        return (cp >= 0x800 && (cp < 0xD800 || cp > 0xDFFF)) ? 3 : 0;
    }
    if ((c & 0xF8) == 0xF0 && i + 3 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2]) &&
        pv_utf8_cont(buf[i + 3])) {
        uint32_t cp = ((uint32_t)(c & 0x07) << 18) | ((uint32_t)(buf[i + 1] & 0x3F) << 12) |
                      ((uint32_t)(buf[i + 2] & 0x3F) << 6) | (uint32_t)(buf[i + 3] & 0x3F);
        return (cp >= 0x10000 && cp <= 0x10FFFF) ? 4 : 0;
    }
    return 0;
}

static size_t pv_utf8_step(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if (c < 0x80)
        return 1;
    if ((c & 0xE0) == 0xC0 && i + 1 < n && pv_utf8_cont(buf[i + 1]) && c >= 0xC2)
        return 2;
    return pv_utf8_step_wide(buf, n, i);
}

static int pv_utf8_valid_bytes(const uint8_t *buf, size_t n) {
    for (size_t i = 0; i < n;) {
        size_t step = pv_utf8_step(buf, n, i);
        if (step == 0)
            return 0;
        i += step;
    }
    return 1;
}
