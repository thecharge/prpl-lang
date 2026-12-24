#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* One RGBA8 image, one zlib stream, fixed prefix codes. A run reuses the
 * previous four bytes, so it never needs a dictionary or an external codec. */
typedef struct {
    prpl_sbuf_t buf;
    uint32_t pending, bits, a, b;
} pv_png_stream;
static void pv_png_be(char *dst, uint32_t n) {
    uint8_t bytes[4] = {(uint8_t)(n >> 24), (uint8_t)(n >> 16), (uint8_t)(n >> 8), (uint8_t)n};
    memcpy(dst, bytes, 4);
}
static void pv_png_word(prpl_sbuf_t *out, uint32_t n) {
    char word[4];
    pv_png_be(word, n);
    sb_append_n(out, word, 4);
}
static size_t pv_png_start(prpl_sbuf_t *out, const char *name) {
    pv_png_word(out, 0);
    size_t pos = out->len;
    sb_append_n(out, name, 4);
    return pos;
}
static void pv_png_end(prpl_sbuf_t *out, size_t pos) {
    pv_png_be(out->data + pos - 4, (uint32_t)(out->len - pos - 4));
    uint32_t crc = UINT32_MAX;
    for (size_t i = pos; i < out->len; i++) {
        crc ^= (uint8_t)out->data[i];
        for (unsigned j = 0; j < 8; j++)
            crc = (crc >> 1) ^ (0xedb88320u & (0u - (crc & 1u)));
    }
    pv_png_word(out, ~crc);
}
static void pv_png_push(pv_png_stream *s, uint32_t value, unsigned n) {
    s->pending |= value << s->bits;
    s->bits += n;
    while (s->bits >= 8) {
        uint8_t b = (uint8_t)s->pending;
        sb_append_n(&s->buf, (const char *)&b, 1);
        s->pending >>= 8;
        s->bits -= 8;
    }
}
static void pv_png_code(pv_png_stream *s, unsigned id) {
    uint32_t code = id <= 143 ? id + 48 : id <= 255 ? id + 256 : id <= 279 ? id - 256 : id - 88;
    unsigned n = id <= 143 ? 8 : id <= 255 ? 9 : id <= 279 ? 7 : 8;
    uint32_t reverse = 0;
    for (unsigned i = 0; i < n; ++i) {
        reverse = (reverse << 1) | (code & 1);
        code >>= 1;
    }
    pv_png_push(s, reverse, n);
}
static void pv_png_sum(pv_png_stream *s, uint8_t byte) {
    s->a = (s->a + byte) % 65521;
    s->b = (s->b + s->a) % 65521;
}
static void pv_png_repeat(pv_png_stream *s, unsigned count) {
    static const unsigned lengths[] = {3,  4,  5,  6,  7,  8,  9,  10, 11, 13,  15,  17,  19,  23,
                                       27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227};
    unsigned len = count * 4, slot = 0;
    while (slot + 1 < sizeof lengths / sizeof *lengths && lengths[slot + 1] <= len)
        slot++;
    pv_png_code(s, 257 + slot);
    pv_png_push(s, len - lengths[slot], slot < 8 ? 0 : slot / 4 - 1);
    pv_png_push(s, 24, 5);
}
static void pv_png_row(pv_png_stream *s, const uint32_t *pixels, int width) {
    pv_png_code(s, 0);
    pv_png_sum(s, 0);
    for (int i = 0; i < width;) {
        uint32_t pixel = pixels[i];
        int count = 1;
        if (i > 0 && pixels[i - 1] == pixel) {
            while (count < 64 && i + count < width && pixels[i + count] == pixel)
                count++;
            pv_png_repeat(s, (unsigned)count);
        } else {
            for (int j = 24; j >= 0; j -= 8)
                pv_png_code(s, (uint8_t)(pixel >> j));
        }
        for (int k = 0; k < count; k++)
            for (int j = 24; j >= 0; j -= 8)
                pv_png_sum(s, (uint8_t)(pixel >> j));
        i += count;
    }
}
static bool pv_png_encode(pv_png_stream *s, const pv_raster *r) {
    prpl_sbuf_t *out = &s->buf;
    sb_append_n(out, "\x89PNG\r\n\x1a\n", 8);
    size_t pos = pv_png_start(out, "IHDR");
    pv_png_word(out, (uint32_t)r->width);
    pv_png_word(out, (uint32_t)r->height);
    sb_append_n(out, "\x08\x06\0\0\0", 5);
    pv_png_end(out, pos);
    pos = pv_png_start(out, "IDAT");
    sb_append_n(out, "\x78\x01", 2);
    pv_png_push(s, 3, 3);
    for (int row = 0; row < r->height; row++) {
        pv_png_row(s, r->pixels + row * r->width, r->width);
        if (out->len > 4194304)
            return false;
    }
    pv_png_code(s, 256);
    if (s->bits)
        pv_png_push(s, 0, 8 - s->bits);
    pv_png_word(out, (s->b << 16) | s->a);
    pv_png_end(out, pos);
    pos = pv_png_start(out, "IEND");
    pv_png_end(out, pos);
    return out->len <= 4194304;
}
static prpl_val_t pv_plt_png(pv_figure f, const pv_layer *layers, int line) {
    int64_t n = f.width * f.height;
    if (n > 4194304)
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    pv_raster r = {.width = (int)f.width, .height = (int)f.height, .budget = 67108864};
    pv_surface surface = {.raster = &r};
    pv_raster_style(&r, NULL, f.bg.as.s);
    r.pixels = prpl_rt_alloc_raw((size_t)n * sizeof *r.pixels);
    for (int64_t i = 0; i < n; i++)
        r.pixels[i] = r.stroke;
    for (int64_t p = 0; p < f.rows * f.columns; p++) {
        const char *err = pv_svg_panel(&surface, f, layers, p);
        if (err)
            return pv_signal_error(err, line);
    }
    pv_png_stream s = {.a = 1};
    if (r.budget < 0 || !pv_png_encode(&s, &r))
        return pv_signal_error(PRPL_MSG_PLOT_SCENE, line);
    pv_num_t bytes = {.kind = PV_INT, .packing = PRPL_PACK_U8};
    prpl_val_t result = pv_num_storage(&bytes, (int64_t)s.buf.len, line);
    if (pv_num_list(result))
        memcpy(result.as.list->packed, s.buf.data, s.buf.len);
    return result;
}
#endif
