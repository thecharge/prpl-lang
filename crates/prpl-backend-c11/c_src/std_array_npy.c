/* Numeric NPY 1.0 byte exchange. The caller owns any file operations. */
#if !defined(PRPL_EMBEDDED_NO_STD)
static const uint8_t pv_npy_magic[8] = {0x93, 'N', 'U', 'M', 'P', 'Y', 1, 0};
static const char *const pv_npy_types[] = {"<i8", "|i1", "|u1", "<i2", "<u2",
                                           "<i4", "<u4", "<f4", "<f8"};

static size_t pv_npy_header(const pv_num_t *a, uint8_t header[512]) {
    char dims[256] = {0};
    size_t pos = 0;
    for (int i = 0; i < a->rank; i++) {
        int n = snprintf(dims + pos, sizeof(dims) - pos, "%s%" PRId64 "%s", i ? ", " : "",
                         a->shape[i], a->rank == 1 ? "," : "");
        if (n < 0 || (size_t)n >= sizeof(dims) - pos)
            return 0;
        pos += (size_t)n;
    }
    const char *dtype = pv_npy_types[!a->packing && a->kind == PV_FLOAT ? 8 : a->packing];
    int written = snprintf((char *)header + 10, 502,
                           "{'descr': '%s', 'fortran_order': False, 'shape': (%s), }", dtype, dims);
    if (written < 0 || written > 501)
        return 0;
    size_t start = 10 + (size_t)written;
    size_t end = (start + 64) & ~(size_t)63;
    memcpy(header, pv_npy_magic, 8);
    header[8] = (uint8_t)(end - 10);
    header[9] = (uint8_t)((end - 10) >> 8);
    memset(header + start, ' ', end - start - 1);
    header[end - 1] = '\n';
    return end;
}

static uint64_t pv_npy_bits(prpl_val_t v, int width) {
    if (v.tag == PV_INT)
        return (uint64_t)v.as.i;
    if (width == 4) {
        float single = (float)v.as.f;
        uint32_t bits;
        memcpy(&bits, &single, sizeof(bits));
        return bits;
    }
    uint64_t bits;
    memcpy(&bits, &v.as.f, sizeof(bits));
    return bits;
}

static prpl_val_t pv_npy_save(const pv_num_t *a, int line) {
    uint8_t header[512];
    int64_t start = (int64_t)pv_npy_header(a, header);
    int width = (int)pv_packed_width(a->packing);
    if (!start || a->count > (INT64_MAX - start) / width) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
        return pv_null();
    }
    pv_num_t bytes = {.kind = PV_INT, .packing = PRPL_PACK_U8};
    prpl_val_t result = pv_num_storage(&bytes, start + a->count * width, line);
    if (!pv_num_list(result))
        return pv_null();
    uint8_t *dst = result.as.list->packed;
    memcpy(dst, header, (size_t)start);
    for (int64_t i = 0; i < a->count; i++) {
        uint64_t bits = pv_npy_bits(pv_num_item(a, i), width);
        for (int j = 0; j < width; j++)
            dst[start + i * width + j] = (uint8_t)(bits >> (8 * j));
    }
    return result;
}

typedef struct {
    const char *cur;
    bool big;
    pv_num_t array;
} pv_npy_info;

static bool pv_npy_token(pv_npy_info *p, const char *s) {
    while (*p->cur == ' ')
        p->cur++;
    size_t n = strlen(s);
    if (strncmp(p->cur, s, n))
        return false;
    p->cur += n;
    return true;
}

static bool pv_npy_string(pv_npy_info *p, char *out, size_t cap) {
    while (*p->cur == ' ')
        p->cur++;
    char quote = *p->cur;
    if (quote != '\'' && quote != '"')
        return false;
    p->cur++;
    const char *end = strchr(p->cur, quote);
    if (!end || (size_t)(end - p->cur) >= cap)
        return false;
    size_t len = (size_t)(end - p->cur);
    memcpy(out, p->cur, len);
    out[len] = 0;
    p->cur = end + 1;
    return true;
}

static bool pv_npy_dtype(pv_npy_info *p) {
    char desc[4];
    if (!pv_npy_string(p, desc, sizeof(desc)))
        return false;
    p->big = desc[0] == '>';
    if (p->big)
        desc[0] = '<';
    for (uint8_t i = 0; i < sizeof(pv_npy_types) / sizeof(*pv_npy_types); i++) {
        if (strcmp(desc, pv_npy_types[i]))
            continue;
        p->array.kind = i >= PRPL_PACK_F32 ? PV_FLOAT : PV_INT;
        p->array.packing = i == 8 ? PRPL_WIDE : i;
        return true;
    }
    return false;
}

static bool pv_npy_dimension(pv_npy_info *p) {
    if (p->array.rank == PV_NUM_RANK || *p->cur < '0' || *p->cur > '9')
        return false;
    if (*p->cur == '0' && p->cur[1] >= '0' && p->cur[1] <= '9')
        return false;
    int64_t n = 0;
    while (*p->cur >= '0' && *p->cur <= '9') {
        int digit = *p->cur++ - '0';
        if (n > (INT64_MAX - digit) / 10)
            return false;
        n = n * 10 + digit;
    }
    p->array.shape[p->array.rank++] = n;
    return true;
}

static bool pv_npy_shape(pv_npy_info *p) {
    if (!pv_npy_token(p, "("))
        return false;
    while (!pv_npy_token(p, ")")) {
        if (!pv_npy_dimension(p))
            return false;
        if (!pv_npy_token(p, ","))
            return p->array.rank >= 2 && pv_npy_token(p, ")");
    }
    return true;
}

static int pv_npy_field(pv_npy_info *p) {
    char key[16];
    if (!pv_npy_string(p, key, sizeof(key)) || !pv_npy_token(p, ":"))
        return 0;
    if (!strcmp(key, "descr"))
        return pv_npy_dtype(p) ? 1 : 0;
    if (!strcmp(key, "fortran_order"))
        return pv_npy_token(p, "False") ? 2 : 0;
    if (!strcmp(key, "shape"))
        return pv_npy_shape(p) ? 4 : 0;
    return 0;
}

static bool pv_npy_fields(pv_npy_info *p) {
    if (!pv_npy_token(p, "{"))
        return false;
    int fields = 0;
    for (int i = 0; i < 3; i++) {
        int bit = pv_npy_field(p);
        if (!bit || (bit & fields))
            return false;
        fields |= bit;
        if (!pv_npy_token(p, ",") && i < 2)
            return false;
    }
    if (!pv_npy_token(p, "}"))
        return false;
    while (*p->cur == ' ')
        p->cur++;
    return !*p->cur && fields == 7;
}

static bool pv_npy_byte(prpl_vlist_t *src, int64_t index, uint8_t *dest) {
    prpl_val_t item = pv_at(src, index);
    if (item.tag != PV_INT || item.as.i < 0 || item.as.i > 255)
        return false;
    *dest = (uint8_t)item.as.i;
    return true;
}

static int64_t pv_npy_prefix(pv_npy_info *p, prpl_vlist_t *src) {
    uint8_t prefix[10];
    if (src->len < 10)
        return 0;
    for (int i = 0; i < 10; i++)
        if (!pv_npy_byte(src, i, prefix + i))
            return 0;
    if (memcmp(prefix, pv_npy_magic, 8))
        return 0;
    int len = prefix[8] + 256 * prefix[9];
    if (len > 4096 || (len + 10) % 16 || src->len < len + 10)
        return 0;
    uint8_t text[4096];
    for (int i = 0; i < len; i++)
        if (!pv_npy_byte(src, 10 + i, text + i) || !text[i] || text[i] > 127)
            return 0;
    if (text[len - 1] != '\n')
        return 0;
    text[len - 1] = 0;
    p->cur = (const char *)text;
    bool valid = pv_npy_fields(p);
    p->cur = NULL;
    return valid ? len + 10 : 0;
}

static bool pv_npy_size(const pv_num_t *a, int64_t length) {
    int64_t size = pv_packed_width(a->packing);
    for (int i = a->rank - 1; i >= 0; i--) {
        if (a->shape[i] && size > INT64_MAX / a->shape[i])
            return false;
        size *= a->shape[i];
    }
    return length == size;
}

static prpl_val_t pv_npy_value(const pv_num_t *a, int width, uint64_t bits) {
    if (a->packing == PRPL_PACK_F32) {
        uint32_t word = (uint32_t)bits;
        float single;
        memcpy(&single, &word, sizeof(single));
        return pv_float(single);
    }
    if (a->kind == PV_FLOAT) {
        double number;
        memcpy(&number, &bits, sizeof(number));
        return pv_float(number);
    }
    bool extend =
        a->packing == PRPL_PACK_I8 || a->packing == PRPL_PACK_I16 || a->packing == PRPL_PACK_I32;
    if (extend && (bits >> (8 * width - 1)))
        bits |= UINT64_MAX << (8 * width);
    int64_t number;
    memcpy(&number, &bits, sizeof(number));
    return pv_int(number);
}

static bool pv_npy_load(pv_npy_info *p, prpl_vlist_t *src, int line) {
    int64_t start = pv_npy_prefix(p, src);
    pv_num_t *a = &p->array;
    if (!start || !pv_npy_size(a, src->len - start))
        return false;
    if (pv_num_dense(a, line))
        return false;
    int width = (int)pv_packed_width(a->packing);
    for (int64_t i = 0; i < a->count; i++) {
        uint64_t bits = 0;
        for (int j = 0; j < width; j++) {
            uint8_t byte;
            if (!pv_npy_byte(src, start + i * width + j, &byte))
                return false;
            bits |= (uint64_t)byte << (8 * (p->big ? width - 1 - j : j));
        }
        pv_num_put(a->data.as.list, i, pv_npy_value(a, width, bits));
    }
    return true;
}

static prpl_val_t pv_num_npy(const char *op, int argc, const prpl_val_t *args, int line) {
    if (argc == 1 && !strcmp(op, "save")) {
        pv_num_t source = {0};
        const char *err = pv_num_read(&source, args[0]);
        if (!err)
            return pv_npy_save(&source, line);
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    if (argc == 1 && !strcmp(op, "load")) {
        pv_npy_info p = {0};
        if (pv_num_list(args[0]) && pv_npy_load(&p, args[0].as.list, line))
            return pv_num_record(&p.array, true);
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_NPY, line);
        return pv_null();
    }
    return pv_num_construct(op, argc, args, line);
}
#endif
