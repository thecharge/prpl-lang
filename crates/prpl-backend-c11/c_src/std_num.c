/* Hosted numeric views use signed byte strides over an immutable list owner. */
#if !defined(PRPL_EMBEDDED_NO_STD)
enum { PV_NUM_RANK = 8 };
typedef struct {
    prpl_val_t data;
    prpl_tag_t kind;
    uint8_t packing;
    int rank;
    int64_t shape[PV_NUM_RANK], step[PV_NUM_RANK], offset, count;
} pv_num_t;

static const char *const pv_num_names[] = {"", "i8", "u8", "i16", "u16", "i32", "u32", "f32"};

static const char *pv_num_name(const pv_num_t *a) {
    if (a->packing)
        return pv_num_names[a->packing];
    return a->kind == PV_FLOAT ? "f64" : "i64";
}

static bool pv_num_type(pv_num_t *a, prpl_val_t name) {
    if (name.tag != PV_TEXT)
        return false;
    a->packing = PRPL_WIDE;
    if (!strcmp(name.as.s, "i64"))
        a->kind = PV_INT;
    else if (!strcmp(name.as.s, "f64"))
        a->kind = PV_FLOAT;
    else {
        for (uint8_t i = 1; i < sizeof(pv_num_names) / sizeof(*pv_num_names); i++) {
            if (!strcmp(name.as.s, pv_num_names[i])) {
                a->packing = i;
                a->kind = i == PRPL_PACK_F32 ? PV_FLOAT : PV_INT;
                return true;
            }
        }
        return false;
    }
    return true;
}

static bool pv_num_fits(const pv_num_t *a, prpl_val_t v) {
    if (v.tag != a->kind)
        return false;
    if (!a->packing)
        return true;
    if (a->packing == PRPL_PACK_F32) {
        if (!isfinite(v.as.f))
            return isinf(v.as.f);
        if (fabs(v.as.f) > 0x1.fffffep127)
            return false;
        return (double)(float)v.as.f == v.as.f;
    }
    static const int64_t lo[] = {0, INT8_MIN, 0, INT16_MIN, 0, INT32_MIN, 0};
    static const int64_t hi[] = {0,          INT8_MAX,  UINT8_MAX, INT16_MAX,
                                 UINT16_MAX, INT32_MAX, UINT32_MAX};
    return v.as.i >= lo[a->packing] && v.as.i <= hi[a->packing];
}

static void pv_num_packed_put(prpl_vlist_t *list, int64_t slot, prpl_val_t value) {
    switch (list->packing) {
    case PRPL_PACK_I8:
        ((int8_t *)list->packed)[slot] = (int8_t)value.as.i;
        break;
    case PRPL_PACK_U8:
        ((uint8_t *)list->packed)[slot] = (uint8_t)value.as.i;
        break;
    case PRPL_PACK_I16:
        ((int16_t *)list->packed)[slot] = (int16_t)value.as.i;
        break;
    case PRPL_PACK_U16:
        ((uint16_t *)list->packed)[slot] = (uint16_t)value.as.i;
        break;
    case PRPL_PACK_I32:
        ((int32_t *)list->packed)[slot] = (int32_t)value.as.i;
        break;
    case PRPL_PACK_U32:
        ((uint32_t *)list->packed)[slot] = (uint32_t)value.as.i;
        break;
    case PRPL_PACK_F32:
        ((float *)list->packed)[slot] = (float)value.as.f;
        break;
    }
}

static bool pv_num_list(prpl_val_t v) { return v.tag == PV_LIST && v.as.list; }

static bool pv_num_axes(prpl_val_t items, int64_t *out) {
    if (!pv_num_list(items) || items.as.list->len > PV_NUM_RANK)
        return false;
    for (int i = 0; i < items.as.list->len; ++i) {
        prpl_val_t n = pv_at(items.as.list, i);
        if (n.tag != PV_INT)
            return false;
        out[i] = n.as.i;
    }
    return true;
}

static bool pv_num_layout(pv_num_t *a, prpl_val_t offset, prpl_val_t shape, prpl_val_t steps) {
    if (offset.tag != PV_INT || !pv_num_axes(shape, a->shape) || !pv_num_axes(steps, a->step))
        return false;
    a->rank = (int)shape.as.list->len;
    a->offset = offset.as.i;
    return a->rank == steps.as.list->len;
}

static bool pv_num_extent(pv_num_t *a) {
    int64_t n = a->data.as.list->len;
    int64_t width = pv_packed_width(a->packing);
    if (n > INT64_MAX / width || a->offset < 0 || a->offset % width || a->offset > n * width)
        return false;
    a->count = 1;
    for (int i = 0; i < a->rank; i++) {
        if (a->shape[i] < 0 || a->step[i] == INT64_MIN || a->step[i] % width)
            return false;
        if (a->shape[i] == 0)
            a->count = 0;
    }
    return true;
}

/* Subtract each axis span from its available side. Test the quotient first. */
static bool pv_num_bounds(pv_num_t *a) {
    if (!pv_num_extent(a))
        return false;
    if (!a->count)
        return true;
    int64_t n = a->data.as.list->len;
    int64_t bytes = pv_packed_width(a->packing);
    int64_t before = a->offset, after = n * bytes - bytes - a->offset;
    if (after < 0)
        return false;
    for (int i = 0; i < a->rank; i++) {
        if (a->count > INT64_MAX / bytes / a->shape[i])
            return false;
        a->count *= a->shape[i];
        int64_t *side = a->step[i] < 0 ? &before : &after;
        int64_t width = a->step[i] < 0 ? -a->step[i] : a->step[i];
        if (width && a->shape[i] - 1 > *side / width)
            return false;
        *side -= width * (a->shape[i] - 1);
    }
    return true;
}

static bool pv_num_unique(const pv_num_t *a) {
    if (a->count == 0)
        return true;
    bool seen[PV_NUM_RANK] = {false};
    int64_t occupied = pv_packed_width(a->packing);
    for (;;) {
        int next = -1;
        int64_t width = INT64_MAX;
        for (int i = 0; i < a->rank; i++) {
            if (seen[i] || a->shape[i] < 2)
                continue;
            int64_t w = a->step[i] < 0 ? -a->step[i] : a->step[i];
            if (w < width) {
                next = i;
                width = w;
            }
        }
        if (next < 0)
            return true;
        if (width < occupied)
            return false;
        occupied += width * (a->shape[next] - 1);
        seen[next] = true;
    }
}

static int64_t pv_num_slot(const pv_num_t *a, int64_t flat) {
    int64_t offset = a->offset;
    for (int i = a->rank - 1; i >= 0; i--) {
        offset += flat % a->shape[i] * a->step[i];
        flat /= a->shape[i];
    }
    return offset / pv_packed_width(a->packing);
}

static prpl_val_t pv_num_vector(const int64_t *items, int rank) {
    prpl_val_t result = pv_list_new();
    for (int i = 0; i < rank; ++i)
        pv_list_push_mut(result.as.list, pv_int(items[i]));
    return result;
}

static prpl_val_t pv_num_record(const pv_num_t *a, bool copied) {
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "data", a->data);
    pv_rec_set_mut(result.as.rec, "dtype", pv_text(pv_num_name(a)));
    pv_rec_set_mut(result.as.rec, "shape", pv_num_vector(a->shape, a->rank));
    pv_rec_set_mut(result.as.rec, "strides", pv_num_vector(a->step, a->rank));
    pv_rec_set_mut(result.as.rec, "offset", pv_int(a->offset));
    pv_rec_set_mut(result.as.rec, "transfer", pv_text(copied ? "copied" : "shared"));
    return result;
}

static bool pv_num_kind(prpl_vlist_t *list, const pv_num_t *a) {
    if (a->packing && list->packing == a->packing)
        return true;
    if (!a->packing && !list->packing &&
        ((a->kind == PV_FLOAT && list->numbers) || (a->kind == PV_INT && list->integers)))
        return true;
    for (int64_t i = 0; i < list->len; ++i)
        if (!pv_num_fits(a, pv_at(list, i)))
            return false;
    return true;
}

static const char *pv_num_read(pv_num_t *a, prpl_val_t input) {
    a->data = pv_rec_get_field(input, "data");
    if (!pv_num_list(a->data))
        return PRPL_MSG_SHAPE_MISMATCH;
    prpl_val_t kind = pv_rec_get_field(input, "dtype");
    if (!pv_num_type(a, kind))
        return PRPL_MSG_ARRAY_ELEMENTS;
    if (!pv_num_kind(a->data.as.list, a))
        return PRPL_MSG_ARRAY_RANGE;
    if (!pv_num_layout(a, pv_rec_get_field(input, "offset"), pv_rec_get_field(input, "shape"),
                       pv_rec_get_field(input, "strides")))
        return PRPL_MSG_SHAPE_MISMATCH;
    return pv_num_bounds(a) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static prpl_val_t pv_num_alloc(prpl_tag_t kind, int64_t n, int line) {
    size_t header = kind == PV_INT ? sizeof(prpl_int_buffer) : 0;
    if ((uint64_t)n > (SIZE_MAX - header) / 8 || (uint64_t)n > (INT64_MAX - header) / 8) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
        return pv_null();
    }
    prpl_vlist_t *list = pv_list_alloc(0);
    if (!list) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
        return pv_null();
    }
    list->shared = true;
    list->len = n;
    if (n > 0) {
        void *bytes = prpl_rt_alloc_raw(header + (size_t)n * 8);
        if (kind == PV_INT) {
            list->integers = bytes;
            list->integers->len = list->integers->capacity = n;
        } else
            list->numbers = bytes;
    }
    return (prpl_val_t){.tag = PV_LIST, .as.list = list};
}

static prpl_val_t pv_num_storage(const pv_num_t *a, int64_t n, int line) {
    if (!a->packing)
        return pv_num_alloc(a->kind, n, line);
    size_t width = (size_t)pv_packed_width(a->packing);
    if ((uint64_t)n > SIZE_MAX / width || (uint64_t)n > INT64_MAX / width) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
        return pv_null();
    }
    prpl_vlist_t *list = pv_list_alloc(0);
    list->shared = true;
    list->len = n;
    list->packing = a->packing;
    if (n)
        list->packed = prpl_rt_alloc_raw((size_t)n * width);
    return (prpl_val_t){.tag = PV_LIST, .as.list = list};
}

static void pv_num_put(prpl_vlist_t *out, int64_t slot, prpl_val_t v) {
    if (out->packing)
        pv_num_packed_put(out, slot, v);
    else if (out->numbers)
        out->numbers[slot] = v.as.f;
    else
        out->integers->values[slot] = v.as.i;
}

static const char *pv_num_dimensions(pv_num_t *a, prpl_val_t input) {
    if (!pv_num_list(input))
        return PRPL_MSG_SHAPE_MISMATCH;
    prpl_vlist_t *rows = input.as.list;
    prpl_val_t first = rows->len ? pv_at(rows, 0) : pv_null();
    bool matrix = pv_num_list(first);
    int64_t columns = matrix ? first.as.list->len : 1;
    if (columns > INT64_MAX / 8 || (columns && rows->len > INT64_MAX / 8 / columns))
        return PRPL_MSG_ARRAY_BOUNDS;
    a->rank = matrix ? 2 : 1;
    a->shape[0] = rows->len;
    a->shape[1] = columns;
    a->step[0] = columns * 8;
    a->step[1] = 8;
    a->count = rows->len * columns;
    if (matrix && columns)
        first = pv_at(first.as.list, 0);
    a->kind = first.tag == PV_FLOAT ? PV_FLOAT : PV_INT;
    if (matrix) {
        for (int64_t i = 0; i < rows->len; i++) {
            prpl_val_t row = pv_at(rows, i);
            if (!pv_num_list(row) || columns != row.as.list->len)
                return PRPL_MSG_SHAPE_MISMATCH;
        }
    }
    return NULL;
}

static const char *pv_num_array(pv_num_t *a, prpl_val_t input, int line) {
    const char *error = pv_num_dimensions(a, input);
    if (error)
        return error;
    prpl_vlist_t *rows = input.as.list;
    bool matrix = a->rank == 2;
    int64_t columns = a->shape[1];
    a->data = pv_num_storage(a, a->count, line);
    if (!pv_num_list(a->data))
        return PRPL_MSG_ARRAY_BOUNDS;
    for (int64_t i = 0; i < rows->len; i++) {
        prpl_val_t row = pv_at(rows, i);
        for (int64_t j = 0; j < columns; j++) {
            prpl_val_t item = matrix ? pv_at(row.as.list, j) : row;
            if (item.tag != a->kind)
                return PRPL_MSG_ARRAY_ELEMENTS;
            pv_num_put(a->data.as.list, i * columns + j, item);
        }
    }
    return NULL;
}

static const char *pv_num_broadcast(pv_num_t *a, prpl_val_t shape) {
    int64_t axes[PV_NUM_RANK] = {0};
    if (!pv_num_axes(shape, axes))
        return PRPL_MSG_SHAPE_MISMATCH;
    int rank = (int)shape.as.list->len, prefix = rank - a->rank;
    if (prefix < 0)
        return PRPL_MSG_SHAPE_MISMATCH;
    for (int i = rank - 1; i >= 0; --i) {
        int from = i - prefix;
        if (axes[i] < 0)
            return PRPL_MSG_ARRAY_BOUNDS;
        if (from >= 0 && a->shape[from] != axes[i] && a->shape[from] != 1)
            return PRPL_MSG_SHAPE_MISMATCH;
        a->step[i] = from >= 0 && a->shape[from] == axes[i] ? a->step[from] : 0;
        a->shape[i] = axes[i];
    }
    a->rank = rank;
    return NULL;
}

static const char *pv_num_reverse(pv_num_t *a, prpl_val_t index) {
    if (index.tag != PV_INT)
        return PRPL_MSG_SHAPE_MISMATCH;
    int64_t axis = index.as.i;
    if (axis < 0 || axis >= a->rank)
        return PRPL_MSG_ARRAY_BOUNDS;
    if (a->count)
        a->offset += (a->shape[axis] - 1) * a->step[axis];
    a->step[axis] = -a->step[axis];
    return NULL;
}

/* A backwards stop of -1 includes index zero. Empty slices never move the base. */
static int64_t pv_num_slice_len(int64_t length, int64_t start, int64_t stop, int64_t step) {
    int64_t lo = step < 0 ? -1 : 0, hi = length + lo;
    if (start < lo || stop < lo || start > hi || stop > hi)
        return -1;
    if (step > 0 && start < stop)
        return 1 + (stop - start - 1) / step;
    if (step < 0 && start > stop)
        return 1 + (stop - start + 1) / step;
    return 0;
}

static const char *pv_num_slice(pv_num_t *a, const prpl_val_t *args) {
    for (int i = 1; i <= 4; i++)
        if (args[i].tag != PV_INT)
            return PRPL_MSG_SHAPE_MISMATCH;
    int64_t axis = args[1].as.i, start = args[2].as.i, stop = args[3].as.i, step = args[4].as.i;
    if (axis < 0 || axis >= a->rank || !step)
        return PRPL_MSG_ARRAY_BOUNDS;
    int64_t n = pv_num_slice_len(a->shape[axis], start, stop, step);
    if (n < 0)
        return PRPL_MSG_ARRAY_BOUNDS;
    int64_t stride = a->step[axis], width = stride < 0 ? -stride : stride;
    if (width && (step > INT64_MAX / width || step < -(INT64_MAX / width)))
        return PRPL_MSG_ARRAY_BOUNDS;
    if (n && a->count)
        a->offset += start * stride;
    a->step[axis] = stride * step;
    a->shape[axis] = n;
    return pv_num_bounds(a) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static bool pv_num_contiguous(const pv_num_t *a) {
    if (!a->count)
        return true;
    int64_t stride = pv_packed_width(a->packing);
    for (int i = a->rank - 1; i >= 0; i--) {
        if (a->shape[i] > 1 && a->step[i] != stride)
            return false;
        stride *= a->shape[i];
    }
    return true;
}

static const char *pv_num_infer(pv_num_t *out) {
    int unknown = -1;
    int64_t product = 1;
    for (int i = 0; i < out->rank; i++) {
        int64_t n = out->shape[i];
        if (n == -1 && unknown < 0) {
            unknown = i;
            continue;
        }
        if (n < 0)
            return PRPL_MSG_SHAPE_MISMATCH;
        if (n && product > INT64_MAX / n)
            return PRPL_MSG_ARRAY_BOUNDS;
        product *= n;
    }
    if (unknown >= 0) {
        if (!product || out->count % product)
            return PRPL_MSG_SHAPE_MISMATCH;
        out->shape[unknown] = out->count / product;
    } else if (product != out->count)
        return PRPL_MSG_SHAPE_MISMATCH;
    int64_t stride = pv_packed_width(out->packing);
    for (int i = out->rank - 1; i >= 0; i--) {
        out->step[i] = stride;
        if (out->shape[i] && stride > INT64_MAX / out->shape[i])
            return PRPL_MSG_ARRAY_BOUNDS;
        stride *= out->shape[i];
    }
    return NULL;
}

static const char *pv_num_reshape(pv_num_t *a, const prpl_val_t *dims, int line, bool *copied) {
    pv_num_t out = *a;
    if (dims) {
        if (!pv_num_axes(*dims, out.shape))
            return PRPL_MSG_SHAPE_MISMATCH;
        out.rank = (int)dims->as.list->len;
    } else {
        out.rank = 1;
        out.shape[0] = a->count;
    }
    const char *err = pv_num_infer(&out);
    if (err)
        return err;
    *copied = !pv_num_contiguous(a);
    if (*copied) {
        out.offset = 0;
        out.data = pv_num_storage(a, a->count, line);
        if (!pv_num_list(out.data))
            return PRPL_MSG_ARRAY_BOUNDS;
        for (int64_t i = 0; i < a->count; i++)
            pv_num_put(out.data.as.list, i, pv_at(a->data.as.list, pv_num_slot(a, i)));
    }
    *a = out;
    return pv_num_bounds(a) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static const char *pv_num_selection_len(const pv_num_t *a, prpl_val_t input, bool mask,
                                        int64_t *n) {
    if (!pv_num_list(input))
        return PRPL_MSG_SHAPE_MISMATCH;
    if (mask && input.as.list->len != a->count)
        return PRPL_MSG_SHAPE_MISMATCH;
    *n = 0;
    for (int64_t i = 0; i < input.as.list->len; i++) {
        prpl_val_t v = pv_at(input.as.list, i);
        if (v.tag != (mask ? PV_BOOL : PV_INT))
            return PRPL_MSG_ARRAY_ELEMENTS;
        if (!mask && (v.as.i < -a->count || v.as.i >= a->count))
            return PRPL_MSG_ARRAY_BOUNDS;
        if (!mask || v.as.b)
            (*n)++;
    }
    return NULL;
}

static const char *pv_num_select(pv_num_t *a, prpl_val_t input, bool mask, int line) {
    int64_t n = 0;
    const char *err = pv_num_selection_len(a, input, mask, &n);
    if (err)
        return err;
    prpl_val_t out = pv_num_storage(a, n, line);
    if (!pv_num_list(out))
        return PRPL_MSG_ARRAY_BOUNDS;
    int64_t next = 0;
    for (int64_t i = 0; i < input.as.list->len; i++) {
        prpl_val_t v = pv_at(input.as.list, i);
        if (mask && !v.as.b)
            continue;
        int64_t index = mask ? i : v.as.i;
        if (index < 0)
            index += a->count;
        pv_num_put(out.as.list, next++, pv_at(a->data.as.list, pv_num_slot(a, index)));
    }
    a->data = out;
    a->rank = 1;
    a->shape[0] = a->count = n;
    a->step[0] = pv_packed_width(a->packing);
    a->offset = 0;
    return NULL;
}

static const char *pv_num_transform(pv_num_t *a, const char *op, int argc, const prpl_val_t *args) {
    if (!strcmp(op, "view") && argc == 4) {
        if (!pv_num_layout(a, args[1], args[2], args[3]))
            return PRPL_MSG_SHAPE_MISMATCH;
    } else if (!strcmp(op, "transpose") && argc == 1 && a->rank == 2) {
        int64_t n = a->shape[0], step = a->step[0];
        a->shape[0] = a->shape[1];
        a->shape[1] = n;
        a->step[0] = a->step[1];
        a->step[1] = step;
    } else if (!strcmp(op, "reverse") && argc == 2) {
        return pv_num_reverse(a, args[1]);
    } else if (!strcmp(op, "broadcast_to") && argc == 2) {
        const char *err = pv_num_broadcast(a, args[1]);
        if (err)
            return err;
    } else if (strcmp(op, "asarray") || argc != 1)
        return PRPL_MSG_SHAPE_MISMATCH;
    return pv_num_bounds(a) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static const char *pv_num_assign(pv_num_t *a, prpl_val_t items, int line) {
    if (!pv_num_unique(a))
        return PRPL_MSG_ARRAY_OVERLAP;
    if (!pv_num_list(items) || items.as.list->len != a->count)
        return PRPL_MSG_SHAPE_MISMATCH;
    if (!pv_num_kind(items.as.list, a))
        return PRPL_MSG_ARRAY_RANGE;
    prpl_vlist_t *src = a->data.as.list;
    prpl_val_t copy = pv_num_storage(a, src->len, line);
    if (!pv_num_list(copy))
        return PRPL_MSG_ARRAY_BOUNDS;
    for (int64_t i = 0; i < src->len; ++i)
        pv_num_put(copy.as.list, i, pv_at(src, i));
    for (int64_t i = 0; i < a->count; ++i)
        pv_num_put(copy.as.list, pv_num_slot(a, i), pv_at(items.as.list, i));
    a->data = copy;
    return NULL;
}

static uint64_t pv_sample_bits(uint64_t seed, uint64_t i) {
    uint64_t x = seed + (i + 1) * UINT64_C(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)) * UINT64_C(0x94d049bb133111eb);
    return x ^ (x >> 31);
}

static double pv_sample_uniform(uint64_t seed, uint64_t i) {
    return (double)(pv_sample_bits(seed, i) >> 11) * 0x1p-53;
}

static double pv_sample_normal(uint64_t seed, uint64_t i) {
    double u = pv_sample_uniform(seed, i * 2);
    double v = pv_sample_uniform(seed, i * 2 + 1);
    return sqrt(-2.0 * log(1.0 - u)) * cos(0x1.921fb54442d18p+2 * v);
}

static prpl_val_t pv_sample_batch(const char *op, const prpl_val_t *args, int line) {
    prpl_val_t source = pv_rec_get_field(args[0], "seed");
    if (source.tag != PV_INT || args[1].tag != PV_INT || args[2].tag != PV_INT ||
        args[1].as.i < 0 || args[2].as.i < 0 || args[1].as.i > INT64_MAX - args[2].as.i) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_WINDOW, line);
        return pv_null();
    }
    uint64_t seed = (uint64_t)source.as.i;
    uint64_t start = (uint64_t)args[1].as.i;
    bool words = !strcmp(op, "words"), unit = !strcmp(op, "uniform");
    prpl_val_t out = pv_num_alloc(words ? PV_INT : PV_FLOAT, args[2].as.i, line);
    if (!pv_num_list(out))
        return pv_null();
    for (int64_t j = 0; j < args[2].as.i; ++j) {
        uint64_t i = start + (uint64_t)j;
        if (words)
            out.as.list->integers->values[j] = (int64_t)(pv_sample_bits(seed, i) >> 32);
        else
            out.as.list->numbers[j] = unit ? pv_sample_uniform(seed, i) : pv_sample_normal(seed, i);
    }
    return out;
}

static const char *pv_num_apply(pv_num_t *a, const char *op, int argc, const prpl_val_t *args,
                                int line, bool *copied) {
    if (argc == 5 && !strcmp(op, "slice"))
        return pv_num_slice(a, args);
    if (argc == 2 && !strcmp(op, "assign"))
        return pv_num_assign(a, args[1], line);
    if ((argc == 1 && !strcmp(op, "ravel")) || (argc == 2 && !strcmp(op, "reshape")))
        return pv_num_reshape(a, argc == 2 ? args + 1 : NULL, line, copied);
    if (argc == 2 && (!strcmp(op, "take") || !strcmp(op, "mask"))) {
        *copied = true;
        return pv_num_select(a, args[1], !strcmp(op, "mask"), line);
    }
    return pv_num_transform(a, op, argc, args);
}

static prpl_val_t pv_num_dispatch(const char *op, int argc, const prpl_val_t *args, int line) {
    pv_num_t a = {0};
    const char *err = PRPL_MSG_SHAPE_MISMATCH;
    bool copied = !strcmp(op, "array") || !strcmp(op, "assign");
    if (argc == 1 && !strcmp(op, "array"))
        err = pv_num_array(&a, args[0], line);
    else if (argc > 0) {
        err = pv_num_read(&a, args[0]);
        if (!err && argc == 1 && !strcmp(op, "values")) {
            prpl_val_t result = pv_num_alloc(a.kind, a.count, line);
            if (!pv_num_list(result))
                return pv_null();
            for (int64_t i = 0; i < a.count; ++i)
                pv_num_put(result.as.list, i, pv_at(a.data.as.list, pv_num_slot(&a, i)));
            return result;
        }
        if (!err)
            err = pv_num_apply(&a, op, argc, args, line, &copied);
    }
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    return pv_num_record(&a, copied);
}

/* Every constructor validates the signed byte span before allocating. */
static const char *pv_num_dense(pv_num_t *a, int line) {
    int64_t width = pv_packed_width(a->packing);
    int64_t step = width;
    for (int i = a->rank - 1; i >= 0; i--) {
        int64_t len = a->shape[i];
        if (len < 0 || (len && step > INT64_MAX / len))
            return PRPL_MSG_ARRAY_BOUNDS;
        a->step[i] = step;
        step *= len;
    }
    a->count = step / width;
    a->data = pv_num_storage(a, a->count, line);
    return pv_num_list(a->data) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static const char *pv_num_arange(pv_num_t *a, const prpl_val_t *args, int line) {
    if (args[0].tag != PV_INT || args[1].tag != PV_INT || args[2].tag != PV_INT)
        return PRPL_MSG_ARRAY_ELEMENTS;
    int64_t value = args[0].as.i, end = args[1].as.i, step = args[2].as.i;
    if (!step)
        return PRPL_MSG_ARRAY_PARAMETERS;
    uint64_t distance = 0;
    if (step > 0 && end > value)
        distance = (uint64_t)end - (uint64_t)value;
    if (step < 0 && end < value)
        distance = (uint64_t)value - (uint64_t)end;
    uint64_t increment = step < 0 ? 0 - (uint64_t)step : (uint64_t)step;
    uint64_t count = distance ? 1 + (distance - 1) / increment : 0;
    if (count > INT64_MAX / 8)
        return PRPL_MSG_ARRAY_BOUNDS;
    a->rank = 1;
    a->shape[0] = (int64_t)count;
    a->kind = PV_INT;
    const char *err = pv_num_dense(a, line);
    if (err)
        return err;
    for (int64_t i = 0; i < a->count; i++) {
        a->data.as.list->integers->values[i] = value;
        if (i + 1 < a->count)
            value += step;
    }
    return NULL;
}

static double pv_num_point(double start, double end, int64_t index, int64_t intervals) {
    if (!index)
        return start;
    if (index == intervals)
        return end;
    double t = (double)index / (double)intervals;
    if (!!signbit(start) != !!signbit(end))
        return start * (1.0 - t) + end * t;
    return start + (end - start) * t;
}

static const char *pv_num_linspace(pv_num_t *a, const prpl_val_t *args, int line) {
    if (args[0].tag != PV_FLOAT || args[1].tag != PV_FLOAT || args[2].tag != PV_INT ||
        args[3].tag != PV_BOOL)
        return PRPL_MSG_ARRAY_ELEMENTS;
    double start = args[0].as.f, end = args[1].as.f;
    int64_t count = args[2].as.i;
    if (!isfinite(start) || !isfinite(end) || count < 0)
        return PRPL_MSG_ARRAY_PARAMETERS;
    a->rank = 1;
    a->shape[0] = count;
    a->kind = PV_FLOAT;
    const char *err = pv_num_dense(a, line);
    if (err)
        return err;
    int64_t intervals = count - (args[3].as.b ? 1 : 0);
    for (int64_t i = 0; i < count; i++)
        a->data.as.list->numbers[i] = pv_num_point(start, end, i, intervals);
    return NULL;
}

static const char *pv_num_zero(pv_num_t *a, int line) {
    const char *err = pv_num_dense(a, line);
    if (err)
        return err;
    prpl_val_t zero = a->kind == PV_INT ? pv_int(0) : pv_float(0.0);
    for (int64_t i = 0; i < a->count; i++)
        pv_num_put(a->data.as.list, i, zero);
    return NULL;
}

static const char *pv_num_eye(pv_num_t *a, const prpl_val_t *args, int line) {
    if (args[0].tag != PV_INT || args[1].tag != PV_INT)
        return PRPL_MSG_ARRAY_ELEMENTS;
    a->rank = 2;
    a->shape[0] = args[0].as.i;
    a->shape[1] = args[1].as.i;
    a->kind = PV_FLOAT;
    const char *err = pv_num_zero(a, line);
    if (err)
        return err;
    for (int64_t i = 0; i < a->shape[0] && i < a->shape[1]; i++)
        a->data.as.list->numbers[i * a->shape[1] + i] = 1.0;
    return NULL;
}

static const char *pv_num_diag(pv_num_t *a, const prpl_val_t *args, int line) {
    pv_num_t source = {0};
    const char *err = pv_num_read(&source, args[0]);
    if (err)
        return err;
    if (source.rank != 1 || args[1].tag != PV_INT)
        return PRPL_MSG_SHAPE_MISMATCH;
    int64_t offset = args[1].as.i;
    if (offset == INT64_MIN)
        return PRPL_MSG_ARRAY_BOUNDS;
    int64_t shift = offset < 0 ? -offset : offset;
    if (shift > INT64_MAX - source.count)
        return PRPL_MSG_ARRAY_BOUNDS;
    a->rank = 2;
    a->shape[0] = a->shape[1] = shift + source.count;
    a->kind = source.kind;
    a->packing = source.packing;
    err = pv_num_zero(a, line);
    if (err)
        return err;
    int64_t row = offset < 0 ? shift : 0, col = offset > 0 ? shift : 0;
    for (int64_t i = 0; i < source.count; i++)
        pv_num_put(a->data.as.list, (row + i) * a->shape[1] + col + i,
                   pv_at(source.data.as.list, pv_num_slot(&source, i)));
    return NULL;
}

static const char *pv_num_grid(pv_num_t *x, pv_num_t *y, const prpl_val_t *args) {
    const char *err = pv_num_read(x, args[0]);
    if (!err)
        err = pv_num_read(y, args[1]);
    if (err)
        return err;
    if (x->rank != 1 || y->rank != 1)
        return PRPL_MSG_SHAPE_MISMATCH;
    if (args[2].tag != PV_TEXT)
        return PRPL_MSG_ARRAY_PARAMETERS;
    bool xy = !strcmp(args[2].as.s, "xy");
    if (!xy && strcmp(args[2].as.s, "ij"))
        return PRPL_MSG_ARRAY_PARAMETERS;
    int j = xy ? 1 : 0;
    x->rank = y->rank = 2;
    x->shape[j] = y->shape[j] = x->count;
    x->shape[1 - j] = y->shape[1 - j] = y->count;
    x->step[j] = x->step[0];
    x->step[1 - j] = 0;
    y->step[1 - j] = y->step[0];
    y->step[j] = 0;
    return pv_num_bounds(x) && pv_num_bounds(y) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static prpl_val_t pv_num_meshgrid(const prpl_val_t *args, int line) {
    pv_num_t x = {0}, y = {0};
    const char *err = pv_num_grid(&x, &y, args);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "x", pv_num_record(&x, false));
    pv_rec_set_mut(result.as.rec, "y", pv_num_record(&y, false));
    return result;
}

static const char *pv_num_zeros(pv_num_t *a, prpl_val_t shape, int line) {
    if (!pv_num_axes(shape, a->shape))
        return PRPL_MSG_SHAPE_MISMATCH;
    a->kind = PV_FLOAT;
    a->rank = (int)shape.as.list->len;
    return pv_num_zero(a, line);
}

static const char *pv_num_fill(pv_num_t *a, int argc, const prpl_val_t *args, int line) {
    if (!pv_num_type(a, args[argc - 1]))
        return PRPL_MSG_ARRAY_ELEMENTS;
    prpl_val_t value = argc == 3 ? args[1] : (a->kind == PV_FLOAT ? pv_float(1.0) : pv_int(1));
    if (!pv_num_fits(a, value))
        return PRPL_MSG_ARRAY_RANGE;
    if (!pv_num_axes(args[0], a->shape))
        return PRPL_MSG_SHAPE_MISMATCH;
    a->rank = (int)args[0].as.list->len;
    const char *err = pv_num_dense(a, line);
    if (err)
        return err;
    for (int64_t i = 0; i < a->count; i++)
        pv_num_put(a->data.as.list, i, value);
    return NULL;
}

static const char *pv_num_cast(pv_num_t *out, const prpl_val_t *args, bool zeros, int line) {
    pv_num_t source = {0};
    const char *err = pv_num_read(&source, args[0]);
    if (err)
        return err;
    *out = source;
    out->offset = 0;
    if (zeros)
        return pv_num_zero(out, line);
    if (!pv_num_type(out, args[1]))
        return PRPL_MSG_ARRAY_ELEMENTS;
    if (out->kind != source.kind)
        return PRPL_MSG_ARRAY_RANGE;
    for (int64_t i = 0; i < source.count; i++) {
        prpl_val_t v = pv_at(source.data.as.list, pv_num_slot(&source, i));
        if (!pv_num_fits(out, v))
            return PRPL_MSG_ARRAY_RANGE;
    }
    err = pv_num_dense(out, line);
    if (err)
        return err;
    for (int64_t i = 0; i < out->count; i++)
        pv_num_put(out->data.as.list, i, pv_at(source.data.as.list, pv_num_slot(&source, i)));
    return NULL;
}

static prpl_val_t pv_num_typed(const char *op, int argc, const prpl_val_t *args, int line) {
    pv_num_t out = {0};
    const char *err;
    if ((argc == 2 && !strcmp(op, "ones")) || (argc == 3 && !strcmp(op, "full")))
        err = pv_num_fill(&out, argc, args, line);
    else if ((argc == 1 && !strcmp(op, "zeros_like")) || (argc == 2 && !strcmp(op, "astype")))
        err = pv_num_cast(&out, args, argc == 1, line);
    else
        return pv_num_dispatch(op, argc, args, line);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    return pv_num_record(&out, true);
}

static prpl_val_t pv_num_construct(const char *op, int argc, const prpl_val_t *args, int line) {
    pv_num_t out = {0};
    const char *err;
    if (argc == 3 && !strcmp(op, "meshgrid"))
        return pv_num_meshgrid(args, line);
    if (argc == 1 && !strcmp(op, "zeros"))
        err = pv_num_zeros(&out, args[0], line);
    else if (argc == 2 && !strcmp(op, "eye"))
        err = pv_num_eye(&out, args, line);
    else if (argc == 2 && !strcmp(op, "diag"))
        err = pv_num_diag(&out, args, line);
    else if (argc == 3 && !strcmp(op, "arange"))
        err = pv_num_arange(&out, args, line);
    else if (argc == 4 && !strcmp(op, "linspace"))
        err = pv_num_linspace(&out, args, line);
    else
        return pv_num_typed(op, argc, args, line);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    return pv_num_record(&out, true);
}

static prpl_val_t pv_num_calculate(const char *op, int argc, const prpl_val_t *args, int line);

static prpl_val_t pv_num_quantize(const prpl_val_t *args, int line);
static prpl_val_t pv_std_array(const char *op, int argc, const prpl_val_t *args, int line) {
    if (argc == 3 && !strcmp(op, "quantize_sq8"))
        return pv_num_quantize(args, line);
    if (argc == 1 && !strcmp(op, "default_rng") && args[0].tag == PV_INT) {
        prpl_val_t state = pv_rec_new();
        pv_rec_set_mut(state.as.rec, "seed", args[0]);
        return state;
    }
    if (argc == 3 && (!strcmp(op, "words") || !strcmp(op, "normal") || !strcmp(op, "uniform")))
        return pv_sample_batch(op, args, line);
    return pv_num_calculate(op, argc, args, line);
}

#endif
