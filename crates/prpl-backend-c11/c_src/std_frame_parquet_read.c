#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    const uint8_t *p;
    size_t n;
} pv_pq_in;
typedef struct {
    uint8_t kind;
    pv_pq_in body;
} pv_pq_field;
typedef struct {
    pv_pq_field f[16];
} pv_pq_fields;

static const uint8_t *pv_pq_take(pv_pq_in *s, size_t n) {
    if (n > s->n)
        return NULL;
    const uint8_t *p = s->p;
    s->p += n;
    s->n -= n;
    return p;
}
static size_t pv_pq_length(pv_pq_in *s) {
    const uint8_t *p = pv_pq_take(s, 4);
    if (!p)
        return SIZE_MAX;
    return (size_t)p[0] | ((size_t)p[1] << 8) | ((size_t)p[2] << 16) | ((size_t)p[3] << 24);
}
static size_t pv_pq_uint(pv_pq_in *s) {
    size_t result = 0;
    for (unsigned shift = 0; shift < sizeof(size_t) * 8; shift += 7) {
        const uint8_t *next = pv_pq_take(s, 1);
        if (!next)
            return SIZE_MAX;
        size_t payload = *next & 127;
        if (payload > (SIZE_MAX >> shift))
            return SIZE_MAX;
        result |= payload << shift;
        if (*next < 128)
            return result;
    }
    return SIZE_MAX;
}
static size_t pv_pq_pos(pv_pq_in *s) {
    size_t raw = pv_pq_uint(s);
    return raw & 1 ? SIZE_MAX : raw >> 1;
}
static size_t pv_pq_list_len(pv_pq_in *s, uint8_t *kind) {
    const uint8_t *tag = pv_pq_take(s, 1);
    if (!tag)
        return SIZE_MAX;
    *kind = *tag & 15;
    size_t n = *tag >= 240 ? pv_pq_uint(s) : (size_t)(*tag >> 4);
    return n > s->n ? SIZE_MAX : n;
}

static bool pv_pq_scan(pv_pq_in *s, int depth, pv_pq_fields *out);
static bool pv_pq_skip(pv_pq_in *s, uint8_t kind, int depth);
static bool pv_pq_skip_list(pv_pq_in *s, int depth) {
    uint8_t kind = 0;
    size_t n = pv_pq_list_len(s, &kind);
    if (n == SIZE_MAX || kind <= 2)
        return false;
    for (size_t i = 0; i < n; ++i)
        if (!pv_pq_skip(s, kind, depth + 1))
            return false;
    return true;
}
static bool pv_pq_skip(pv_pq_in *s, uint8_t kind, int depth) {
    if (depth >= 24)
        return false;
    switch (kind) {
    case 1:
    case 2:
        return true;
    case 3:
        return pv_pq_take(s, 1) != NULL;
    case 4:
    case 5:
    case 6:
        return pv_pq_uint(s) != SIZE_MAX;
    case 7:
        return pv_pq_take(s, 8) != NULL;
    case 8: {
        size_t n = pv_pq_uint(s);
        return pv_pq_take(s, n) != NULL;
    }
    case 9:
    case 10:
        return pv_pq_skip_list(s, depth);
    case 12:
        return pv_pq_scan(s, depth + 1, NULL);
    default:
        return false;
    }
}
static bool pv_pq_scan(pv_pq_in *s, int depth, pv_pq_fields *out) {
    if (out)
        memset(out, 0, sizeof(*out));
    size_t last = 0;
    for (;;) {
        const uint8_t *p = pv_pq_take(s, 1);
        if (!p)
            return false;
        uint8_t tag = *p;
        if (!tag)
            return true;
        size_t id = tag < 16 ? pv_pq_pos(s) : last + (tag >> 4);
        if (id <= last || id > 32767)
            return false;
        last = id;
        if (out && id < 16)
            out->f[id] = (pv_pq_field){tag & 15, *s};
        if (!pv_pq_skip(s, tag & 15, depth))
            return false;
    }
}

static size_t pv_pq_int(pv_pq_field f) {
    size_t value = f.kind == 5 ? pv_pq_pos(&f.body) : SIZE_MAX;
    return value <= INT32_MAX ? value : SIZE_MAX;
}
static bool pv_pq_text_type(pv_pq_field legacy, pv_pq_field logical) {
    if (legacy.kind && pv_pq_int(legacy) != 0)
        return false;
    if (!logical.kind)
        return legacy.kind != 0;
    const uint8_t tag[] = {0x1c, 0, 0};
    return logical.kind == 12 && logical.body.n >= sizeof tag &&
           memcmp(logical.body.p, tag, sizeof tag) == 0;
}
static size_t pv_pq_long(pv_pq_field f) { return f.kind == 6 ? pv_pq_pos(&f.body) : SIZE_MAX; }
static bool pv_pq_nested(pv_pq_field f, pv_pq_fields *out) {
    return f.kind == 12 && pv_pq_scan(&f.body, 0, out);
}
static size_t pv_pq_list(pv_pq_field f, pv_pq_in *s) {
    if (f.kind != 9)
        return SIZE_MAX;
    *s = f.body;
    uint8_t kind = 0;
    size_t n = pv_pq_list_len(s, &kind);
    return kind == 12 ? n : SIZE_MAX;
}
static const char *pv_pq_utf8(pv_pq_in *s, size_t n) {
    const uint8_t *p = pv_pq_take(s, n);
    if (!p || memchr(p, 0, n) || !pv_utf8_valid_bytes(p, n))
        return NULL;
    char *text = prpl_rt_alloc_raw(n + 1);
    memcpy(text, p, n);
    text[n] = 0;
    return text;
}
static const char *pv_pq_name(pv_pq_field f) {
    if (f.kind != 8)
        return NULL;
    size_t n = pv_pq_uint(&f.body);
    return pv_pq_utf8(&f.body, n);
}
static bool pv_pq_path(pv_pq_field f, const char *name) {
    uint8_t kind = 0;
    if (f.kind != 9 || pv_pq_list_len(&f.body, &kind) != 1 || kind != 8)
        return false;
    size_t n = pv_pq_uint(&f.body);
    return n <= f.body.n && n == strlen(name) && memcmp(f.body.p, name, n) == 0;
}

typedef struct {
    const char *name, *dtype;
    size_t type, slot;
    bool optional;
} pv_pq_leaf;
static const char *pv_pq_dtype(size_t type) {
    switch (type) {
    case 0:
        return "bool";
    case 1:
        return "i32";
    case 2:
        return "i64";
    case 5:
        return "f64";
    case 6:
        return "text";
    default:
        return NULL;
    }
}
static bool pv_pq_leaf_read(pv_pq_in *s, pv_pq_leaf *leaf) {
    pv_pq_fields obj;
    if (!pv_pq_scan(s, 0, &obj))
        return false;
    pv_pq_field *f = obj.f;
    leaf->name = pv_pq_name(f[4]);
    leaf->type = pv_pq_int(f[1]);
    leaf->dtype = pv_pq_dtype(leaf->type);
    size_t repeat = pv_pq_int(f[3]);
    leaf->optional = repeat == 1;
    if (!leaf->name || !*leaf->name || !leaf->dtype || repeat > 1 || f[5].kind)
        return false;
    return leaf->type == 6 ? pv_pq_text_type(f[6], f[10]) : !f[6].kind && !f[10].kind;
}
static bool pv_pq_level_run(pv_pq_in *s, prpl_val_t bits, size_t *pos, size_t end) {
    size_t tag = pv_pq_uint(s), count = tag >> 1, left = end - *pos;
    if (!count || count > left)
        return false;
    if (tag & 1) {
        if (count > (left + 7) / 8)
            return false;
        const uint8_t *p = pv_pq_take(s, count);
        if (!p)
            return false;
        size_t used = count * 8 < left ? count * 8 : left;
        for (size_t i = 0; i < used; ++i)
            if (p[i / 8] & (1u << (i % 8)))
                pv_frame_mark(bits, (int64_t)(*pos + i));
        *pos += used;
    } else {
        const uint8_t *p = pv_pq_take(s, 1);
        if (!p || *p > 1)
            return false;
        if (*p)
            for (size_t i = 0; i < count; ++i)
                pv_frame_mark(bits, (int64_t)(*pos + i));
        *pos += count;
    }
    return true;
}
static bool pv_pq_levels(pv_pq_in *s, pv_column_t col, bool optional, size_t n) {
    size_t pos = (size_t)col.data.as.list->len, end = pos + n;
    if (!optional) {
        for (; pos < end; ++pos)
            pv_frame_mark(col.bits, (int64_t)pos);
        return true;
    }
    size_t size = pv_pq_length(s);
    pv_pq_in stream = {pv_pq_take(s, size), size};
    if (!stream.p)
        return false;
    while (pos < end)
        if (!pv_pq_level_run(&stream, col.bits, &pos, end))
            return false;
    return !stream.n;
}
static prpl_val_t pv_pq_value(pv_pq_in *s, size_t type) {
    if (type == 6) {
        size_t n = pv_pq_length(s);
        const char *text = pv_pq_utf8(s, n);
        return text ? pv_text(text) : pv_null();
    }
    size_t width = type == 1 ? 4 : 8;
    const uint8_t *p = pv_pq_take(s, width);
    if (!p)
        return pv_null();
    uint64_t bits = 0;
    for (size_t i = 0; i < width; ++i)
        bits |= ((uint64_t)p[i]) << (8 * i);
    if (type == 5) {
        double x;
        memcpy(&x, &bits, 8);
        return pv_float(x);
    }
    if (type == 1 && bits > INT32_MAX)
        return pv_int((int64_t)bits - INT64_C(4294967296));
    int64_t n;
    memcpy(&n, &bits, 8);
    return pv_int(n);
}
static bool pv_pq_values(pv_pq_in body, pv_pq_leaf leaf, pv_column_t col, size_t n) {
    if (!pv_pq_levels(&body, col, leaf.optional, n))
        return false;
    uint8_t bits = 0;
    size_t pos = 0;
    for (size_t i = 0; i < n; ++i) {
        prpl_val_t cell = pv_frame_placeholder(col.dtype);
        if (pv_frame_present(col, col.data.as.list->len)) {
            if (!leaf.type) {
                if (pos % 8 == 0) {
                    const uint8_t *next = pv_pq_take(&body, 1);
                    if (!next)
                        return false;
                    bits = *next;
                }
                ++pos;
                cell = pv_bool(bits & 1);
                bits >>= 1;
            } else
                cell = pv_pq_value(&body, leaf.type);
            if (cell.tag == PV_NULL)
                return false;
        }
        pv_list_push_mut(col.data.as.list, cell);
    }
    return !body.n;
}

static bool pv_pq_pages(pv_pq_in s, pv_pq_leaf leaf, pv_column_t col, size_t rows) {
    while (rows) {
        pv_pq_fields page, header;
        if (!pv_pq_scan(&s, 0, &page) || !pv_pq_nested(page.f[5], &header))
            return false;
        size_t size = pv_pq_int(page.f[3]);
        if (pv_pq_int(page.f[1]) != 0 || pv_pq_int(page.f[2]) != size || page.f[4].kind)
            return false;
        size_t n = pv_pq_int(header.f[1]);
        if (!n || n > rows || pv_pq_int(header.f[2]) != 0 || pv_pq_int(header.f[3]) != 3)
            return false;
        pv_pq_in body = {pv_pq_take(&s, size), size};
        if (!body.p || !pv_pq_values(body, leaf, col, n))
            return false;
        rows -= n;
    }
    return !s.n;
}
static bool pv_pq_decode(pv_pq_in src, pv_pq_leaf leaf, pv_column_t col, pv_pq_field *chunk,
                         size_t rows) {
    pv_pq_fields meta;
    if (chunk[1].kind || chunk[8].kind || chunk[9].kind || !pv_pq_nested(chunk[3], &meta))
        return false;
    pv_pq_field *f = meta.f;
    if (pv_pq_int(f[1]) != leaf.type || !pv_pq_path(f[3], leaf.name) || pv_pq_int(f[4]) ||
        f[11].kind)
        return false;
    size_t start = pv_pq_long(f[9]), size = pv_pq_long(f[7]);
    if (start < 4 || start > src.n || size > src.n - start || pv_pq_long(f[5]) != rows ||
        pv_pq_long(f[6]) != size)
        return false;
    return pv_pq_pages((pv_pq_in){src.p + start, size}, leaf, col, rows);
}
typedef struct {
    pv_pq_in bytes;
    pv_pq_fields footer;
    pv_pq_leaf *leaves;
    size_t width;
    pv_frame_t out;
} pv_pq_file;

static bool pv_pq_open(pv_pq_file *file, prpl_val_t bytes, int64_t n) {
    uint8_t *raw = prpl_rt_alloc_raw((size_t)n);
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t v = pv_at(bytes.as.list, i);
        if (v.tag != PV_INT || v.as.i < 0 || v.as.i > 255)
            return false;
        raw[i] = (uint8_t)v.as.i;
    }
    if (memcmp(raw, "PAR1", 4) || memcmp(raw + n - 4, "PAR1", 4))
        return false;
    pv_pq_in tail = {raw + n - 8, 4};
    size_t len = pv_pq_length(&tail);
    if (len > (size_t)n - 12)
        return false;
    file->bytes = (pv_pq_in){raw, (size_t)n - 8 - len};
    pv_pq_in footer = {raw + file->bytes.n, len};
    if (!pv_pq_scan(&footer, 0, &file->footer) || footer.n || file->footer.f[8].kind)
        return false;
    size_t version = pv_pq_int(file->footer.f[1]);
    return version == 1 || version == 2;
}
static int pv_pq_cmp_name(const void *a, const void *b) {
    return strcmp(*(const char *const *)a, *(const char *const *)b);
}
static bool pv_pq_schema_read(pv_pq_file *file, prpl_val_t names, int line) {
    pv_pq_in schema;
    size_t n = pv_pq_list(file->footer.f[2], &schema);
    pv_pq_fields root;
    if (n < 2 || n > 65537 || !pv_pq_scan(&schema, 0, &root) || pv_pq_int(root.f[5]) != n - 1)
        return false;
    file->width = n - 1;
    file->leaves = prpl_rt_alloc_raw(file->width * sizeof(pv_pq_leaf));
    const char **labels = prpl_rt_alloc_raw(file->width * sizeof(*labels));
    int64_t requested = names.as.list->len;
    size_t width = requested ? (size_t)requested : file->width;
    size_t rows = pv_pq_long(file->footer.f[3]);
    if (rows == SIZE_MAX || width > file->width)
        return false;
    if (!pv_pq_fits(rows, width)) {
        pv_frame_fail(PRPL_MSG_FRAME_PARQUET_LIMIT, line);
        return false;
    }
    file->out = (pv_frame_t){pv_frame_list((int64_t)rows), (int64_t)rows, (int64_t)width,
                             prpl_rt_alloc(width * sizeof(pv_column_t))};
    size_t found = 0;
    for (size_t j = 0; j < file->width; ++j) {
        pv_pq_leaf *leaf = &file->leaves[j];
        if (!pv_pq_leaf_read(&schema, leaf))
            return false;
        labels[j] = leaf->name;
        prpl_val_t name = pv_text(leaf->name);
        leaf->slot = requested ? (size_t)pv_frame_find(names, name, requested) : j;
        if (leaf->slot == SIZE_MAX)
            continue;
        file->out.cols[leaf->slot] =
            pv_reshape_column(name, pv_text(leaf->dtype), (int64_t)rows, line);
        ++found;
    }
    qsort(labels, file->width, sizeof(*labels), pv_pq_cmp_name);
    for (size_t j = 1; j < file->width; ++j)
        if (!strcmp(labels[j - 1], labels[j]))
            return false;
    return found == width;
}
static bool pv_pq_group_read(pv_pq_file *file, pv_pq_fields *group, size_t n) {
    pv_pq_in columns;
    if (pv_pq_list(group->f[1], &columns) != file->width)
        return false;
    for (size_t i = 0; i < file->width; ++i) {
        pv_pq_fields chunk;
        if (!pv_pq_scan(&columns, 0, &chunk))
            return false;
        pv_pq_leaf leaf = file->leaves[i];
        if (leaf.slot == SIZE_MAX)
            continue;
        if (!pv_pq_decode(file->bytes, leaf, file->out.cols[leaf.slot], chunk.f, n))
            return false;
    }
    return true;
}
static bool pv_pq_read_groups(pv_pq_file *file) {
    pv_pq_in groups;
    size_t count = pv_pq_list(file->footer.f[4], &groups), remaining = (size_t)file->out.rows;
    if (count == SIZE_MAX)
        return false;
    for (size_t i = 0; i < count; ++i) {
        pv_pq_fields group;
        if (!pv_pq_scan(&groups, 0, &group))
            return false;
        size_t rows = pv_pq_long(group.f[3]);
        if (rows > remaining || !pv_pq_group_read(file, &group, rows))
            return false;
        remaining -= rows;
    }
    return !remaining;
}
static prpl_val_t pv_frame_parquet(const char *op, const prpl_val_t *args, int line) {
    if (!strcmp(op, "to_parquet"))
        return pv_frame_to_parquet(args, line);
    int64_t n = pv_frame_len(args[0]);
    if (n < 12)
        return pv_frame_fail(PRPL_MSG_FRAME_PARQUET, line);
    if ((uint64_t)n > PV_PQ_BYTES)
        return pv_frame_fail(PRPL_MSG_FRAME_PARQUET_LIMIT, line);
    const char *err = pv_frame_names(args[1]);
    if (err)
        return pv_frame_fail(err, line);
    pv_pq_file file = {0};
    if (!pv_pq_open(&file, args[0], n) || !pv_pq_schema_read(&file, args[1], line) ||
        !pv_pq_read_groups(&file))
        return pv_frame_fail(PRPL_MSG_FRAME_PARQUET, line);
    for (int64_t i = 0; i < file.out.rows; ++i)
        pv_list_push_mut(file.out.index.as.list, pv_int(i));
    return pv_frame_assemble(file.out);
}
#endif
