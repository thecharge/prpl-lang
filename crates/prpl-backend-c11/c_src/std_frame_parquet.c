#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* Optional flat leaves. Wire tags combine the field delta with the compact type. */
#define PV_PQ_BYTES ((size_t)67108864)
#define PV_PQ_CELLS ((size_t)4194304)

static bool pv_pq_fits(size_t rows, size_t width) {
    return width && width <= 65536 && rows <= PV_PQ_CELLS / width;
}
typedef struct {
    prpl_sbuf_t buf;
    int line;
} pv_pq_out;
typedef struct {
    size_t start, size;
} pv_pq_span;

static void pv_pq_put(pv_pq_out *o, const void *p, size_t n) {
    if (n > PV_PQ_BYTES - o->buf.len) {
        pv_frame_fail(PRPL_MSG_FRAME_PARQUET_LIMIT, o->line);
        return;
    }
    if (n)
        sb_append_n(&o->buf, (const char *)p, n);
}
static void pv_pq_byte(pv_pq_out *o, uint8_t byte) { pv_pq_put(o, &byte, 1); }
static void pv_pq_le(pv_pq_out *o, uint64_t value, int width) {
    uint8_t bytes[8];
    for (int i = 0; i < width; ++i)
        bytes[i] = (uint8_t)(value >> (8 * i));
    pv_pq_put(o, bytes, (size_t)width);
}
static void pv_pq_var(pv_pq_out *o, size_t v) {
    while (v >= 128) {
        pv_pq_byte(o, (uint8_t)(v | 128));
        v >>= 7;
    }
    pv_pq_byte(o, (uint8_t)v);
}
static void pv_pq_num(pv_pq_out *o, uint8_t tag, size_t n) {
    pv_pq_byte(o, tag);
    pv_pq_var(o, n * 2);
}
static void pv_pq_string(pv_pq_out *o, const char *s) {
    size_t n = strlen(s);
    pv_pq_var(o, n);
    pv_pq_put(o, s, n);
}
static void pv_pq_structs(pv_pq_out *o, size_t n) {
    pv_pq_byte(o, 0x19);
    pv_pq_byte(o, (uint8_t)(((n < 15 ? n : 15) << 4) | 12));
    if (n >= 15)
        pv_pq_var(o, n);
}
static int pv_pq_type(prpl_val_t dtype) {
    const char *s = dtype.as.s;
    if (!strcmp(s, "bool"))
        return 0;
    if (!strcmp(s, "i32"))
        return 1;
    if (!strcmp(s, "i64"))
        return 2;
    if (!strcmp(s, "f64"))
        return 5;
    return 6;
}

static void pv_pq_scalar(pv_pq_out *o, prpl_val_t cell, int type) {
    if (type == 6) {
        size_t n = strlen(cell.as.s);
        pv_pq_le(o, n, 4);
        pv_pq_put(o, cell.as.s, n);
    } else if (type == 5) {
        uint64_t bits;
        memcpy(&bits, &cell.as.f, 8);
        pv_pq_le(o, bits, 8);
    } else
        pv_pq_le(o, (uint64_t)cell.as.i, type == 1 ? 4 : 8);
}

static void pv_pq_payload(pv_pq_out *o, pv_column_t col) {
    size_t n = (size_t)col.bits.as.list->len;
    pv_pq_le(o, 0, 4);
    pv_pq_var(o, 2 * n + 1);
    for (size_t i = 0; i < n; ++i)
        pv_pq_byte(o, (uint8_t)pv_at(col.bits.as.list, (int64_t)i).as.i);
    uint32_t len = (uint32_t)(o->buf.len - 4);
    for (int i = 0; i < 4; ++i)
        o->buf.data[i] = (char)(uint8_t)(len >> (8 * i));
    int type = pv_pq_type(col.dtype), pos = 0;
    uint8_t bits = 0;
    for (int64_t i = 0; i < col.data.as.list->len; ++i) {
        if (!pv_frame_present(col, i))
            continue;
        prpl_val_t v = pv_at(col.data.as.list, i);
        if (type != 0)
            pv_pq_scalar(o, v, type);
        else {
            bits |= (uint8_t)(v.as.b << pos);
            if (++pos == 8) {
                pv_pq_byte(o, bits);
                bits = 0;
                pos = 0;
            }
        }
    }
    if (pos)
        pv_pq_byte(o, bits);
}

static pv_pq_span pv_pq_page(pv_pq_out *o, pv_column_t col) {
    size_t start = o->buf.len;
    pv_pq_out body = {.line = o->line};
    pv_pq_payload(&body, col);
    pv_pq_num(o, 0x15, 0);
    pv_pq_num(o, 0x15, body.buf.len);
    pv_pq_num(o, 0x15, body.buf.len);
    pv_pq_byte(o, 0x2c);
    pv_pq_num(o, 0x15, (size_t)col.data.as.list->len);
    pv_pq_num(o, 0x15, 0);
    pv_pq_num(o, 0x15, 3);
    pv_pq_num(o, 0x15, 3);
    pv_pq_le(o, 0, 2);
    pv_pq_put(o, body.buf.data, body.buf.len);
    return (pv_pq_span){start, o->buf.len - start};
}
static void pv_pq_schema(pv_pq_out *o, pv_frame_t t) {
    pv_pq_num(o, 0x15, 1);
    pv_pq_structs(o, (size_t)t.width + 1);
    pv_pq_byte(o, 0x48);
    pv_pq_string(o, "schema");
    pv_pq_num(o, 0x15, (size_t)t.width);
    pv_pq_byte(o, 0);
    for (int64_t i = 0; i < t.width; ++i) {
        int kind = pv_pq_type(t.cols[i].dtype);
        pv_pq_num(o, 0x15, (size_t)kind);
        pv_pq_num(o, 0x25, 1);
        pv_pq_byte(o, 0x18);
        pv_pq_string(o, t.cols[i].name.as.s);
        if (kind == 6)
            pv_pq_num(o, 0x25, 0);
        pv_pq_byte(o, 0);
    }
}
static void pv_pq_chunk(pv_pq_out *o, pv_column_t col, pv_pq_span span) {
    pv_pq_num(o, 0x26, 0);
    pv_pq_byte(o, 0x1c);
    pv_pq_num(o, 0x15, (size_t)pv_pq_type(col.dtype));
    const uint8_t path[] = {0x19, 0x25, 0, 6, 0x19, 0x18};
    pv_pq_put(o, path, sizeof(path));
    pv_pq_string(o, col.name.as.s);
    pv_pq_num(o, 0x15, 0);
    pv_pq_num(o, 0x16, (size_t)col.data.as.list->len);
    pv_pq_num(o, 0x16, span.size);
    pv_pq_num(o, 0x16, span.size);
    pv_pq_num(o, 0x26, span.start);
    pv_pq_le(o, 0, 2);
}
static prpl_val_t pv_frame_to_parquet(const prpl_val_t *args, int line) {
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, "copy", args);
    if (err)
        return pv_frame_fail(err, line);
    if (!t.width)
        return pv_frame_fail(PRPL_MSG_FRAME_PARQUET, line);
    if (!pv_pq_fits((size_t)t.rows, (size_t)t.width))
        return pv_frame_fail(PRPL_MSG_FRAME_PARQUET_LIMIT, line);
    pv_pq_out out = {.line = line};
    pv_pq_put(&out, "PAR1", 4);
    pv_pq_span *chunks = prpl_rt_alloc_raw((size_t)t.width * sizeof(*chunks));
    for (int64_t i = 0; i < t.width; ++i) {
        if (!*t.cols[i].name.as.s)
            return pv_frame_fail(PRPL_MSG_FRAME_PARQUET, line);
        if (t.rows)
            chunks[i] = pv_pq_page(&out, t.cols[i]);
    }
    size_t footer = out.buf.len;
    pv_pq_schema(&out, t);
    pv_pq_num(&out, 0x16, (size_t)t.rows);
    pv_pq_structs(&out, t.rows ? 1 : 0);
    if (t.rows) {
        pv_pq_structs(&out, (size_t)t.width);
        for (int64_t i = 0; i < t.width; ++i)
            pv_pq_chunk(&out, t.cols[i], chunks[i]);
        pv_pq_num(&out, 0x16, footer - 4);
        pv_pq_num(&out, 0x16, (size_t)t.rows);
        pv_pq_byte(&out, 0);
    }
    pv_pq_byte(&out, 0);
    pv_pq_le(&out, out.buf.len - footer, 4);
    pv_pq_put(&out, "PAR1", 4);
    pv_num_t bytes = {.kind = PV_INT, .packing = PRPL_PACK_U8};
    prpl_val_t result = pv_num_storage(&bytes, (int64_t)out.buf.len, line);
    if (pv_num_list(result))
        memcpy(result.as.list->packed, out.buf.data, out.buf.len);
    return result;
}
#endif
