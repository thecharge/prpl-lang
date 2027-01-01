static int64_t pv_resolve_bound(int64_t idx, int64_t len) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0)
        return 0;
    if (r > len)
        return len;
    return r;
}

static prpl_val_t pv_record_index_value(prpl_val_t base, prpl_val_t idx, int line) {
    if (idx.tag != PV_TEXT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_TEXT, line);
        return pv_null();
    }
    if (base.as.rec && base.as.rec->map) {
        int64_t i = pv_map_position(base.as.rec, idx.as.s, pv_text_bytes(idx));
        return i < 0 ? pv_null() : base.as.rec->entries[i].val;
    }
    const prpl_val_t *field =
        pv_contains_zero(idx) ? NULL : pv_record_lookup(base.as.rec, idx.as.s);
    return field ? *field : pv_null();
}

static prpl_val_t pv_index_slow(prpl_val_t base, prpl_val_t idx, int line) {
    if (base.tag == PV_NULL)
        return pv_null();
    if (base.tag == PV_REC)
        return pv_record_index_value(base, idx, line);
    if (idx.tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_INT, line);
        return pv_null();
    }
    if (base.tag == PV_LIST && base.as.list) {
        int64_t u = pv_resolve_idx(idx.as.i, base.as.list->len, line);
        return u < 0 ? pv_null() : pv_at(base.as.list, u);
    }
    if (base.tag == PV_TEXT) {
        int64_t len = (int64_t)pv_text_scalars(base);
        int64_t u = pv_resolve_idx(idx.as.i, len, line);
        if (u < 0)
            return pv_null();
        const unsigned char *p = (const unsigned char *)base.as.s;
        int64_t cur = 0;
        while (cur < len) {
            const unsigned char *start = p;
            p++;
            while ((*p & 0xC0u) == 0x80u)
                p++;
            if (cur == u) {
                size_t clen = (size_t)(p - start);
                char *out = (char *)prpl_rt_alloc(clen + 1);
                memcpy(out, start, clen);
                out[clen] = '\0';
                return pv_text_n(out, clen);
            }
            cur++;
        }
    }
    return pv_null();
}

PRPL_INLINE prpl_val_t pv_index(prpl_val_t base, prpl_val_t idx, int line) {
    if (base.tag == PV_LIST && idx.tag == PV_INT &&
        (uint64_t)idx.as.i < (uint64_t)base.as.list->len)
        return pv_at(base.as.list, idx.as.i);
    return pv_index_slow(base, idx, line);
}

/* Task 9.3: PCO-proved bounds-check-elided indexing (`0..len(arr)` with immutable `arr`). */
PRPL_INLINE prpl_val_t pv_index_unchecked(prpl_val_t base, prpl_val_t idx, int line) {
    if (base.tag == PV_LIST && idx.tag == PV_INT)
        return pv_at(base.as.list, idx.as.i);
    return pv_index_slow(base, idx, line);
}

PRPL_INLINE int64_t pv_unbox_i64(prpl_val_t v) {
    if (v.tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_UNSUPPORTED_OPERANDS, g_prpl_allocation_line);
        return 0;
    }
    return v.as.i;
}

PRPL_INLINE double pv_unbox_f64(prpl_val_t v) {
    if (v.tag == PV_FLOAT)
        return v.as.f;
    if (v.tag == PV_INT)
        return (double)v.as.i;
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_UNSUPPORTED_OPERANDS, g_prpl_allocation_line);
    return 0.0;
}

PRPL_INLINE bool pv_unbox_bool(prpl_val_t v) {
    if (v.tag != PV_BOOL) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_UNSUPPORTED_OPERANDS, g_prpl_allocation_line);
        return false;
    }
    return v.as.b;
}

PRPL_INLINE prpl_utext_t pv_unbox_text(prpl_val_t v) {
    if (v.tag != PV_TEXT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_UNSUPPORTED_OPERANDS, g_prpl_allocation_line);
        return (prpl_utext_t){"", 0};
    }
    return pv_text_view(v);
}

typedef struct {
    int64_t start, stop, step;
} pv_slice_range;

static int64_t pv_saturating_endpoint(int64_t end, bool inclusive, int direction) {
    if (!inclusive)
        return end;
    if (direction > 0)
        return end == INT64_MAX ? end : end + 1;
    return end == INT64_MIN ? end : end - 1;
}

static int64_t pv_slice_endpoint(int64_t index, int64_t len) {
    return index < 0 ? len + index : index;
}

static int64_t pv_clamp_i64(int64_t value, int64_t minimum, int64_t maximum) {
    if (value < minimum)
        return minimum;
    return value > maximum ? maximum : value;
}

static pv_slice_range pv_slice_bounds(int64_t len, prpl_val_t lo, prpl_val_t hi, prpl_val_t stride,
                                      bool inclusive) {
    bool has_start = lo.tag == PV_INT, has_end = hi.tag == PV_INT;
    int64_t start = has_start ? pv_slice_endpoint(lo.as.i, len) : 0;
    int64_t end = has_end ? pv_slice_endpoint(hi.as.i, len) : len;
    int64_t step = stride.tag == PV_INT ? stride.as.i : 1;
    if (stride.tag != PV_INT && has_start && has_end && start > end)
        step = -1;
    if (step > 0) {
        end = pv_saturating_endpoint(end, has_end && inclusive, 1);
        return (pv_slice_range){pv_clamp_i64(start, 0, len), pv_clamp_i64(end, 0, len), step};
    }
    end = pv_saturating_endpoint(end, inclusive, -1);
    return (pv_slice_range){has_start ? pv_clamp_i64(start, -1, len - 1) : len - 1,
                            has_end ? pv_clamp_i64(end, -1, len) : -1, step};
}

static const unsigned char **pv_scalar_offsets(const char *text, int64_t len) {
    const unsigned char **offsets = prpl_rt_alloc(((size_t)len + 1) * sizeof(*offsets));
    const unsigned char *p = (const unsigned char *)text;
    for (int64_t i = 0; i < len; ++i) {
        offsets[i] = p++;
        while ((*p & 0xC0u) == 0x80u)
            ++p;
    }
    offsets[len] = p;
    return offsets;
}

static const unsigned char *pv_advance_scalars(const unsigned char *text,
                                               const unsigned char *limit, int64_t count) {
    while (count-- > 0 && text < limit) {
        ++text;
        while (text < limit && (*text & 0xC0u) == 0x80u)
            ++text;
    }
    return text;
}

static prpl_val_t pv_contiguous_text(prpl_val_t text, int64_t scalars, pv_slice_range range) {
    if (range.stop <= range.start)
        return pv_text("");
    size_t bytes = pv_text_bytes(text);
    if ((uint64_t)scalars == bytes)
        return pv_text_segment(text.as.s + range.start, (size_t)(range.stop - range.start));
    const unsigned char *base = (const unsigned char *)text.as.s;
    const unsigned char *first = pv_advance_scalars(base, base + bytes, range.start);
    const unsigned char *end = pv_advance_scalars(first, base + bytes, range.stop - range.start);
    if (end <= first)
        return pv_text("");
    size_t size = (size_t)(end - first);
    if (size >= (size_t)INT64_MAX)
        return pv_text("");
    return pv_text_segment((const char *)first, size);
}

/* Text methods always go forward. Only bracket slices infer a negative stride. */
static prpl_val_t pv_text_method_slice(prpl_val_t text, prpl_val_t lo, prpl_val_t hi) {
    int64_t len = (int64_t)pv_text_scalars(text);
    pv_slice_range bounds = pv_slice_bounds(len, lo, hi, pv_int(1), false);
    return pv_contiguous_text(text, len, bounds);
}

// A contiguous slice pins its original backing storage until the first write.
static prpl_val_t pv_list_view(prpl_val_t base, pv_slice_range range) {
    prpl_vlist_t *view = pv_list_alloc(0);
    view->shared = true;
    if (range.stop > range.start) {
        pv_share(base);
        view->len = range.stop - range.start;
        if (base.as.list->singles)
            view->singles = base.as.list->singles + range.start;
        else if (base.as.list->numbers)
            view->numbers = base.as.list->numbers + range.start;
        else if (base.as.list->signed_bytes)
            view->signed_bytes = base.as.list->signed_bytes + range.start;
        else
            view->items = base.as.list->items + range.start;
    }
    return (prpl_val_t){.tag = PV_LIST, .as.list = view};
}

static bool pv_list_can_slice(const prpl_vlist_t *list) {
    return pv_list_wide(list) && !list->integers && !list->marks && !list->str_pool && !list->cols;
}

static prpl_val_t pv_slice_integers(const prpl_vlist_t *src, pv_slice_range range) {
    int64_t n = range.stop - range.start;
    prpl_vlist_t *copy = pv_list_alloc(0);
    size_t bytes = sizeof(prpl_int_buffer) + (size_t)n * sizeof(int64_t);
    copy->integers = (prpl_int_buffer *)prpl_rt_alloc_raw(bytes);
    copy->integers->len = copy->integers->capacity = n;
    memcpy(copy->integers->values, src->integers->values + range.start,
           (size_t)n * sizeof(int64_t));
    copy->len = copy->cap = n;
    return (prpl_val_t){.tag = PV_LIST, .as.list = copy};
}

static bool pv_can_slice_integers(prpl_val_t base, bool list, pv_slice_range range) {
    return list && range.step == 1 && pv_list_wide(base.as.list) && base.as.list->integers &&
           range.stop > range.start;
}

static prpl_val_t pv_copy_slice(prpl_val_t base, bool list, int64_t len, pv_slice_range range) {
    if (list && range.step == 1 && pv_list_can_slice(base.as.list))
        return pv_list_view(base, range);
    if (pv_can_slice_integers(base, list, range))
        return pv_slice_integers(base.as.list, range);
    if (!list && range.step == 1)
        return pv_contiguous_text(base, len, range);
    prpl_val_t result = list ? pv_list_new() : pv_null();
    const unsigned char **offsets = list ? NULL : pv_scalar_offsets(base.as.s, len);
    prpl_sbuf_t text = {NULL, 0, 0};
    for (int64_t i = range.start; range.step > 0 ? i < range.stop : i > range.stop;) {
        if (list)
            pv_list_push_mut(result.as.list, pv_at(base.as.list, i));
        else
            sb_append_n(&text, (const char *)offsets[i], (size_t)(offsets[i + 1] - offsets[i]));
        if (range.step > INT64_MAX - i)
            break;
        i += range.step;
    }
    return list ? result : pv_text_n(text.data, text.len);
}

static prpl_val_t pv_slice_step(prpl_val_t base, bool has_lo, prpl_val_t lo, bool has_hi,
                                prpl_val_t hi, bool has_step, prpl_val_t step, bool inclusive,
                                int line) {
    bool list = base.tag == PV_LIST && base.as.list;
    if (!list && !(base.tag == PV_TEXT && base.as.s))
        return pv_null();
    int64_t len = list ? base.as.list->len : (int64_t)pv_text_scalars(base);
    pv_slice_range range = pv_slice_bounds(len, has_lo ? lo : pv_null(), has_hi ? hi : pv_null(),
                                           has_step ? step : pv_null(), inclusive);
    if (!range.step) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_SLICE_STEP_CANNOT_BE_ZERO, line);
        return pv_null();
    }
    return pv_copy_slice(base, list, len, range);
}

static prpl_val_t pv_slice_ex(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi,
                              prpl_val_t hi_v, bool inclusive) {
    return pv_slice_step(base, has_lo, lo_v, has_hi, hi_v, false, pv_int(1), inclusive, 0);
}

static prpl_val_t pv_slice(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi,
                           prpl_val_t hi_v) {
    return pv_slice_ex(base, has_lo, lo_v, has_hi, hi_v, false);
}

static const char *pv_skip_ascii_space(const char *text) {
    while (*text == ' ' || (*text >= '\t' && *text <= '\r'))
        ++text;
    return text;
}

static uint64_t pv_budget_multiplier(const char *text) {
    static const struct {
        const char *name;
        uint64_t bytes;
    } units[] = {PRPL_BUDGET_UNITS};
    text = pv_skip_ascii_space(text);
    if (!*text)
        return 1;
    for (size_t i = 0; i < sizeof(units) / sizeof(units[0]); ++i) {
        size_t length = strlen(units[i].name);
        if (!strncmp(text, units[i].name, length) && !*pv_skip_ascii_space(text + length))
            return units[i].bytes;
    }
    return 0;
}

static int64_t pv_parse_mem_bytes(prpl_val_t v) {
    if (v.tag == PV_INT)
        return v.as.i >= 0 ? v.as.i : PRPL_DEFAULT_BUDGET;
    if (v.tag != PV_TEXT || !v.as.s)
        return PRPL_DEFAULT_BUDGET;
    const char *p = pv_skip_ascii_space(v.as.s);
    uint64_t n = 0;
    while ((*p >= '0' && *p <= '9') || *p == '_') {
        char c = *p++;
        if (c == '_')
            continue;
        unsigned digit = (unsigned)(c - '0');
        if (n > (UINT64_MAX - digit) / 10u)
            return PRPL_DEFAULT_BUDGET;
        n = n * 10u + digit;
    }
    uint64_t multiplier = pv_budget_multiplier(p);
    if (!n || !multiplier || n > UINT64_MAX / multiplier)
        return PRPL_DEFAULT_BUDGET;
    uint64_t bytes = n * multiplier;
    return bytes > INT64_MAX ? INT64_MAX : (int64_t)bytes;
}

PRPL_INLINE bool pv_write_unshared(prpl_vlist_t *list, int64_t at, prpl_val_t val) {
#if !defined(PRPL_EMBEDDED_NO_STD)
    if (list->packing)
        return pv_packed_list_set(list, at, val);
#endif
    if (pv_list_wide(list) && list->integers && val.tag == PV_INT)
        list->integers->values[at] = val.as.i;
    else if (list->numbers && val.tag == PV_FLOAT)
        list->numbers[at] = val.as.f;
    else if (list->marks && val.tag == PV_BOOL)
        list->marks->values[at] = pv_truthy(val) ? list->marks->generation : 0;
    else if (list->items && val.tag != PV_LIST) {
        pv_invalidate_index(list);
        list->items[at] = pv_share(val);
    } else
        return false;
    return true;
}

/* Only called on a deep pv_clone. Every cloned list has tagged slots. */
static void pv_store_cloned(prpl_val_t base, prpl_val_t key, prpl_val_t value, int line) {
    if (base.tag == PV_REC && key.tag == PV_TEXT &&
        pv_record_lookup_n(base.as.rec, key.as.s, pv_text_bytes(key))) {
        pv_rec_set_mut_n(base.as.rec, key.as.s, pv_text_bytes(key), value);
    } else if (base.tag == PV_LIST && key.tag == PV_INT) {
        int64_t i = pv_resolve_idx(key.as.i, base.as.list->len, line);
        if (i < 0)
            return;
        if (!pv_write_unshared(base.as.list, i, value)) {
            pv_share(value);
            pv_list_items(base.as.list)[i] = value;
        }
    } else if (base.tag == PV_LIST) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_INT, line);
    } else if (base.tag == PV_REC && key.tag != PV_TEXT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_TEXT, line);
    } else {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_OUT_OF_BOUNDS, line);
    }
}

static prpl_vrec_t *pv_rec_shallow_clone(const prpl_vrec_t *src) {
    prpl_vrec_t *nr = pv_rec_alloc(src->len > 0 ? src->len : 4);
    nr->wire_type = src->wire_type;
    for (int64_t i = 0; i < src->len; ++i)
        pv_rec_set_mut_n(nr, src->entries[i].key, pv_map_key_size(src, (size_t)i),
                         pv_share(src->entries[i].val));
    return nr;
}

static prpl_val_t pv_set_index_slow(prpl_val_t base, prpl_val_t idx, prpl_val_t val, int line) {
    if (base.tag == PV_REC && base.as.rec) {
        if (idx.tag != PV_TEXT) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_TEXT, line);
            return base;
        }
        prpl_val_t cloned;
        memset(&cloned, 0, sizeof(cloned));
        cloned.tag = PV_REC;
        cloned.as.rec = pv_rec_shallow_clone(base.as.rec);
        pv_rec_set_mut_n(cloned.as.rec, idx.as.s, pv_text_bytes(idx), val);
        return cloned;
    }
    prpl_val_t cloned = pv_clone(base);
    pv_store_cloned(cloned, idx, val, line);
    return cloned;
}

PRPL_INLINE prpl_val_t pv_set_index(prpl_val_t base, prpl_val_t idx, prpl_val_t val, int line) {
    if (base.tag == PV_LIST && base.as.list && idx.tag == PV_INT && !base.as.list->shared) {
        prpl_vlist_t *list = base.as.list;
        int64_t at = (uint64_t)idx.as.i < (uint64_t)list->len
                         ? idx.as.i
                         : pv_resolve_idx(idx.as.i, list->len, line);
        if (at < 0 || pv_write_unshared(list, at, val))
            return base;
    }
    if (base.tag == PV_REC && base.as.rec && idx.tag == PV_TEXT && !base.as.rec->shared &&
        !base.as.rec->map) {
        pv_rec_set_mut_n(base.as.rec, idx.as.s, pv_text_bytes(idx), val);
        return base;
    }
    return pv_set_index_slow(base, idx, val, line);
}

typedef struct {
    const void *packed, *integers, *numbers, *items;
    uint8_t packing;
} prpl_list_backing_t;

PRPL_INLINE prpl_list_backing_t pv_list_backing(prpl_val_t v) {
    prpl_list_backing_t b = {NULL, NULL, NULL, NULL, 0};
    if (v.tag == PV_LIST && v.as.list) {
        b.packed = v.as.list->packed;
        b.integers = v.as.list->integers;
        b.numbers = v.as.list->numbers;
        b.items = v.as.list->items;
        b.packing = v.as.list->packing;
    }
    return b;
}

PRPL_INLINE bool pv_list_backing_changed(prpl_list_backing_t a, prpl_val_t v) {
    if (v.tag != PV_LIST || !v.as.list)
        return false;
    prpl_list_backing_t b = pv_list_backing(v);
    return a.packing != b.packing || a.packed != b.packed || a.integers != b.integers ||
           a.numbers != b.numbers || a.items != b.items;
}

// Only an in-place scalar update without backing reallocation can leave the file
// iteration's watermark intact. A detached owner, widened/rebacked list buffer, or
// retained pointer must survive the next rewind, including on skip.
PRPL_INLINE prpl_val_t pv_set_index_scoped(prpl_val_t base, prpl_val_t idx, prpl_val_t val,
                                           int line, prpl_arena_mark_t *mark) {
    prpl_list_backing_t prev = pv_list_backing(base);
    prpl_val_t result = pv_set_index(base, idx, val, line);
    bool scalar = val.tag == PV_INT || val.tag == PV_FLOAT || val.tag == PV_BOOL;
    if (!scalar || base.tag != PV_LIST || result.as.list != base.as.list ||
        pv_list_backing_changed(prev, result))
        *mark = prpl_arena_save();
    return result;
}

// Fuse a read followed by a true assignment only for unaliased generation marks.
PRPL_INLINE bool pv_test_and_mark(prpl_val_t *flags, prpl_val_t key) {
    prpl_vlist_t *list = flags->tag == PV_LIST ? flags->as.list : NULL;
    if (list && !list->shared && list->marks && key.tag == PV_INT &&
        (uint64_t)key.as.i < (uint64_t)list->len) {
        uint32_t *mark = &list->marks->values[key.as.i];
        if (*mark == list->marks->generation)
            return true;
        *mark = list->marks->generation;
        return false;
    }
    if (pv_truthy(pv_index(*flags, key, 0)))
        return true;
    *flags = pv_set_index(*flags, key, pv_bool(true), 0);
    return false;
}

static prpl_val_t pv_rec_get_field(prpl_val_t v, const char *key) {
    if (v.tag == PV_REC && v.as.rec) {
        const prpl_val_t *field = pv_record_lookup(v.as.rec, key);
        return field ? *field : pv_null();
    }
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(key, "message") == 0)
            return pv_text(v.as.err->msg);
    }
    return pv_null();
}

static prpl_val_t pv_rec_rest(prpl_val_t v, int nskip, const char *const *skip) {
    prpl_val_t out = pv_rec_new();
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            bool omit = false;
            for (int j = 0; j < nskip; ++j) {
                if (strcmp(v.as.rec->entries[i].key, skip[j]) == 0) {
                    omit = true;
                    break;
                }
            }
            if (!omit)
                pv_rec_set_mut(out.as.rec, v.as.rec->entries[i].key, v.as.rec->entries[i].val);
        }
    }
    return out;
}

static prpl_val_t pv_list_get_opt(prpl_val_t v, int64_t idx) {
    if (v.tag == PV_LIST && v.as.list && idx >= 0 && idx < v.as.list->len) {
        return pv_at(v.as.list, idx);
    }
    return pv_null();
}

static prpl_val_t pv_list_rest_mid(prpl_val_t v, int64_t start, int64_t suffix_len) {
    prpl_val_t out = pv_list_new();
    if (v.tag == PV_LIST && v.as.list) {
        int64_t end = v.as.list->len - suffix_len;
        if (end < start)
            end = start;
        if (end > v.as.list->len)
            end = v.as.list->len;
        for (int64_t i = start; i < end; ++i)
            pv_list_push_mut(out.as.list, pv_at(v.as.list, i));
    }
    return out;
}

static prpl_val_t pv_rec_attribute(prpl_val_t v, const char *field) {

    const prpl_val_t *entry = pv_record_lookup(v.as.rec, field);
    if (entry)
        return *entry;
    if (strcmp(field, "len") == 0)
        return pv_int(v.as.rec->len);
    if (strcmp(field, "keys") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < v.as.rec->len; ++i)
            pv_list_push_mut(out.as.list, pv_text(v.as.rec->entries[i].key));
        return out;
    }
    if (strcmp(field, "values") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < v.as.rec->len; ++i)
            pv_list_push_mut(out.as.list, v.as.rec->entries[i].val);
        return out;
    }
    return pv_null();
}

static prpl_val_t pv_list_attribute(prpl_val_t v, const char *field) {

    if (strcmp(field, "len") == 0)
        return pv_int(v.as.list->len);
    if (strcmp(field, "is_empty") == 0)
        return pv_bool(v.as.list->len == 0);
    if (strcmp(field, "first") == 0)
        return v.as.list->len > 0 ? pv_at(v.as.list, 0) : pv_null();
    if (strcmp(field, "last") == 0)
        return v.as.list->len > 0 ? pv_at(v.as.list, v.as.list->len - 1) : pv_null();
    return pv_null();
}

static prpl_val_t pv_text_lines(prpl_val_t v) {
    prpl_val_t out = pv_list_new();
    const char *p = v.as.s;
    const char *end = p + pv_text_bytes(v);
    while (p < end) {
        const char *nl =
            (const char *)prpl_memchr_simd((const uint8_t *)p, (size_t)(end - p), '\n');
        const char *line_end = (nl && nl >= p && nl <= end) ? nl : end;
        size_t n = (size_t)(line_end - p);
        size_t trim_n = (n > 0 && p[n - 1] == '\r') ? (n - 1) : n;
        if (trim_n >= (size_t)INT64_MAX)
            break;
        char *seg = (char *)prpl_rt_alloc(trim_n + 1);
        if (trim_n > 0)
            memcpy(seg, p, trim_n);
        seg[trim_n] = '\0';
        pv_list_push_mut(out.as.list, pv_text_n(seg, trim_n));
        if (!nl)
            break;
        p = nl + 1;
    }
    return out;
}

static prpl_val_t pv_text_attribute(prpl_val_t v, const char *field) {
    if (strcmp(field, "len") == 0)
        return pv_int((int64_t)pv_text_scalars(v));
    if (strcmp(field, "byte_len") == 0)
        return pv_int((int64_t)pv_text_bytes(v));
    if (strcmp(field, "is_empty") == 0)
        return pv_bool(pv_text_bytes(v) == 0);
    if (strcmp(field, "chars") == 0) {
        prpl_val_t out = pv_list_new();
        const unsigned char *p = (const unsigned char *)v.as.s;
        const unsigned char *end = p + pv_text_bytes(v);
        while (p < end) {
            size_t clen = prpl_utf8_width(p);
            char *ch = (char *)prpl_rt_alloc(5);
            if (ch)
                memcpy(ch, p, clen);
            pv_list_push_mut(out.as.list, pv_text_n(ch, clen));
            p += clen;
        }
        return out;
    }
    if (strcmp(field, "lines") == 0)
        return pv_text_lines(v);
    return pv_null();
}

static prpl_val_t pv_int_attribute(prpl_val_t v, const char *field, int line) {

    if (strcmp(field, "abs") == 0)
        return pv_int(prpl_abs_i64(v.as.i, line));
    if (strcmp(field, "is_even") == 0)
        return pv_bool((v.as.i % 2) == 0);
    if (strcmp(field, "is_odd") == 0)
        return pv_bool((v.as.i % 2) != 0);
    if (strcmp(field, "sign") == 0)
        return pv_int(v.as.i > 0 ? 1 : (v.as.i < 0 ? -1 : 0));
    return pv_null();
}

static prpl_val_t pv_float_attribute(prpl_val_t v, const char *field) {

    if (strcmp(field, "abs") == 0)
        return pv_float(fabs(v.as.f));
    if (strcmp(field, "floor") == 0)
        return pv_int((int64_t)floor(v.as.f));
    if (strcmp(field, "ceil") == 0)
        return pv_int((int64_t)ceil(v.as.f));
    if (strcmp(field, "round") == 0)
        return pv_int((int64_t)llround(v.as.f));
    if (strcmp(field, "is_finite") == 0)
        return pv_bool(!(v.as.f != v.as.f) && ((v.as.f - v.as.f) == 0.0));
    if (strcmp(field, "is_nan") == 0)
        return pv_bool(v.as.f != v.as.f);
    return pv_null();
}

static prpl_val_t pv_error_attribute(prpl_val_t v, const char *field) {
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(field, "message") == 0)
            return pv_text(v.as.err->msg);
        if (strcmp(field, "path") == 0)
            return pv_text(v.as.err->path ? v.as.err->path : "");
    }
    if (v.tag == PV_ENUM && v.as.en && strcmp(field, "message") == 0 &&
        strcmp(v.as.en->enum_name, "MemoryError") == 0 && v.as.en->fields &&
        v.as.en->fields->len >= 2) {
        char buf[160];
        snprintf(buf, sizeof(buf), PRPL_MSG_MEMORY_FULL, (long long)pv_at(v.as.en->fields, 0).as.i,
                 (long long)pv_at(v.as.en->fields, 1).as.i);
        return pv_text(prpl_rt_strdup(buf));
    }
    return pv_null();
}

static prpl_val_t pv_attr_slow(prpl_val_t v, const char *field, int line) {
    if (v.tag == PV_REC && v.as.rec)
        return pv_rec_attribute(v, field);
    if (v.tag == PV_LIST && v.as.list)
        return pv_list_attribute(v, field);
    if (v.tag == PV_TEXT)
        return pv_text_attribute(v, field);
    if (v.tag == PV_INT)
        return pv_int_attribute(v, field, line);
    if (v.tag == PV_FLOAT)
        return pv_float_attribute(v, field);
    return pv_error_attribute(v, field);
}

// Keep length and stored fields inline. Computed properties use the common dispatcher.
PRPL_INLINE prpl_val_t pv_attr_at(prpl_val_t v, const char *field, int line) {
    if (v.tag == PV_LIST && !strcmp(field, "len"))
        return pv_int(v.as.list->len);
    if (v.tag == PV_REC) {
        const prpl_val_t *entry = pv_record_lookup(v.as.rec, field);
        if (entry)
            return *entry;
    }
    return pv_attr_slow(v, field, line);
}

PRPL_INLINE prpl_val_t pv_attr(prpl_val_t v, const char *field) { return pv_attr_at(v, field, 0); }

PRPL_INLINE prpl_val_t pv_index_field(prpl_val_t base, prpl_val_t idx, const char *field,
                                      int idx_line, int field_line) {
#if !defined(PRPL_EMBEDDED_NO_STD)
    if (base.tag == PV_LIST && base.as.list && base.as.list->cols && idx.tag == PV_INT &&
        (uint64_t)idx.as.i < (uint64_t)base.as.list->len) {
        prpl_val_t out;
        if (pv_col_list_field_at(base.as.list, idx.as.i, field, &out))
            return out;
    }
#endif
    return pv_attr_at(pv_index(base, idx, idx_line), field, field_line);
}

static prpl_val_t pv_call_val(prpl_val_t callee, int argc, const prpl_val_t *argv) {
    if (callee.tag == PV_FN && callee.as.cl.fn) {
#ifdef PRPL_PACKAGE_COUNT
        size_t caller = prpl_package_id;
        prpl_package_id = callee.as.cl.package;
#endif
        prpl_val_t result = callee.as.cl.fn(callee.as.cl.env, argc, argv);
#ifdef PRPL_PACKAGE_COUNT
        prpl_package_id = caller;
#endif
        return result;
    }
    return pv_null();
}

static prpl_val_t pv_sort_list(prpl_val_t v) {
    prpl_val_t out = pv_clone(v);
    if (out.tag != PV_LIST || !out.as.list)
        return out;
    pv_list_materialize_items(out.as.list);
    int64_t n = out.as.list->len;
    for (int64_t i = 1; i < n; ++i) {
        prpl_val_t key = pv_at(out.as.list, i);
        int64_t j = i - 1;
        while (j >= 0 && pv_cmp_raw(pv_at(out.as.list, j), key) > 0) {
            out.as.list->items[j + 1] = pv_at(out.as.list, j);
            j--;
        }
        out.as.list->items[j + 1] = key;
    }
    return out;
}

static bool pv_blank_text(prpl_val_t value) {
    return value.tag == PV_TEXT && !*pv_skip_ascii_space(value.as.s);
}

static uint64_t pv_decimal_limit(bool negative, bool allow_unsigned) {
    if (negative)
        return (uint64_t)INT64_MAX + 1u;
    return allow_unsigned ? UINT64_MAX : INT64_MAX;
}

static prpl_val_t pv_decimal_value(const char *text, bool allow_unsigned) {
    text = pv_skip_ascii_space(text);
    bool negative = *text == '-';
    if (negative || *text == '+')
        ++text;
    if (*text < '0' || *text > '9')
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_INT);
    const uint64_t limit = pv_decimal_limit(negative, allow_unsigned);
    uint64_t magnitude = 0;
    while (*text >= '0' && *text <= '9') {
        unsigned digit = (unsigned)(*text++ - '0');
        if (magnitude > (limit - digit) / 10u)
            return pv_err("ValidationError", PRPL_MSG_INT_OUT_OF_RANGE);
        magnitude = magnitude * 10u + digit;
    }
    text = pv_skip_ascii_space(text);
    if (*text)
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_INT);
    if (negative && magnitude == limit)
        return pv_int(INT64_MIN);
    if (!negative && magnitude > INT64_MAX)
        return (prpl_val_t){.tag = PV_UINT, .as.u = magnitude};
    return pv_int(negative ? -(int64_t)magnitude : (int64_t)magnitude);
}

static prpl_val_t pv_parse_decimal_int(const char *text) { return pv_decimal_value(text, false); }

static bool pv_is_uint64(prpl_val_t v) {
    return v.tag == PV_UINT || (v.tag == PV_INT && v.as.i >= 0);
}

static prpl_val_t pv_as_float(prpl_val_t v) {
    if (v.tag == PV_FLOAT)
        return v;
    if (v.tag == PV_INT)
        return pv_float((double)v.as.i);
    if (v.tag == PV_TEXT) {
        char *end = NULL;
        double parsed = strtod(v.as.s, &end);
        if (end && end != v.as.s && (size_t)(end - v.as.s) == pv_text_bytes(v))
            return pv_float(parsed);
        return pv_err("ValidationError", PRPL_MSG_NOT_A_VALID_FLOAT);
    }
    return pv_err("ValidationError", PRPL_MSG_EXPECTED_FLOAT);
}

static prpl_val_t pv_as_int(prpl_val_t v) {
    if (v.tag == PV_INT)
        return v;
    if (v.tag == PV_TEXT && v.origin == PRPL_PLAIN_TEXT && !pv_contains_zero(v))
        return pv_parse_decimal_int(v.as.s);
    return pv_err("ValidationError", PRPL_MSG_EXPECTED_INT);
}

static prpl_val_t pv_parse_decimal_word(const char *text, unsigned width, bool sign) {
    text = pv_skip_ascii_space(text);
    bool negative = false;
    if (*text == '-') {
        negative = true;
        ++text;
    } else if (*text == '+') {
        ++text;
    }
    if (*text < '0' || *text > '9')
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_INT);
    prpl_word mag = word_zero(512, false);
    bool overflow = false;
    while (*text >= '0' && *text <= '9') {
        uint64_t carry = (uint64_t)(*text++ - '0');
        if (!overflow) {
            for (unsigned i = 0; i < 16u; ++i) {
                uint64_t acc = (uint64_t)mag.limb[i] * 10u + carry;
                mag.limb[i] = (uint32_t)acc;
                carry = acc >> 32;
            }
            if (carry != 0)
                overflow = true;
        }
    }
    text = pv_skip_ascii_space(text);
    if (*text)
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_INT);
    prpl_word resized;
    if (overflow || !word_fit_magnitude(mag, negative, width, sign, &resized))
        return pv_err("ValidationError", PRPL_MSG_INT_OUT_OF_RANGE);
    return pv_word_value(resized);
}

static prpl_val_t pv_as_word(prpl_val_t value, unsigned width, bool sign, bool member) {
    if (!pv_integer_tag(value.tag)) {
        if (member)
            return pv_err("ValidationError", PRPL_MSG_NO_MATCHING_UNION_MEMBER);
        if (width >= 64u && value.tag == PV_TEXT && value.origin == PRPL_PLAIN_TEXT &&
            !pv_contains_zero(value))
            return pv_parse_decimal_word(value.as.s, width, sign);
        value = pv_as_int(value);
        if (value.tag == PV_ERR)
            return value;
    }
    return pv_word_fits(value, width, sign) ? value
                                            : pv_err("ValidationError", PRPL_MSG_INT_OUT_OF_RANGE);
}

static prpl_val_t pv_as_bool(prpl_val_t v) {
    if (v.tag == PV_BOOL)
        return v;
    if (v.tag == PV_TEXT) {
        if (strcmp(v.as.s, "true") == 0)
            return pv_bool(true);
        if (strcmp(v.as.s, "false") == 0)
            return pv_bool(false);
    }
    return pv_err("ValidationError", PRPL_MSG_EXPECTED_BOOL);
}

static prpl_val_t pv_as_cast(prpl_val_t v, const char *target) {
    if (v.tag == PV_ERR)
        return v;
    if (strcmp(target, "null") == 0)
        return v.tag == PV_NULL ? v : pv_err("ValidationError", PRPL_MSG_EXPECTED_NULL);
    if (strcmp(target, "uint64") == 0)
        return pv_is_uint64(v) ? v : pv_err("ValidationError", PRPL_MSG_EXPECTED_UINT64);
    if (strcmp(target, "int") == 0)
        return pv_as_int(v);
    if (strcmp(target, "float") == 0)
        return pv_as_float(v);
    if (strcmp(target, "decimal") == 0 || strcmp(target, "Decimal") == 0)
        return pv_dec_val_cast(v, 0, false);
    if (strcmp(target, "text") == 0) {
        if (v.tag != PV_TEXT)
            return pv_text(pv_to_str(v));
        v.origin = PRPL_PLAIN_TEXT;
        return v;
    }
    if (pv_contains_zero(v) && strcmp(target, "bool") == 0)
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_BOOL);
    if (strcmp(target, "bool") == 0)
        return pv_as_bool(v);
    return v;
}

static bool pv_matrix_width(prpl_vlist_t *matrix, int64_t *width, int line, const char *jagged) {
    *width = 0;
    for (int64_t i = 0; i < matrix->len; ++i) {
        prpl_val_t row = pv_at(matrix, i);
        if (row.tag != PV_LIST || !row.as.list) {
            prpl_fault(PRPL_CODE_F009, PRPL_MSG_MATMUL_EXPECTED_MATRIX, line);
            return false;
        }
        if (i && row.as.list->len != *width) {
            prpl_fault(PRPL_CODE_F009, jagged, line);
            return false;
        }
        *width = row.as.list->len;
    }
    return true;
}

static prpl_val_t pv_builtin_matmul(int argc, const prpl_val_t *argv, int line) {
    if (argc < 2 || argv[0].tag != PV_LIST || argv[1].tag != PV_LIST) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_MATMUL_EXPECTS_2D_MATRICES, line);
        return pv_null();
    }
    prpl_vlist_t *a = argv[0].as.list, *b = argv[1].as.list;
    int64_t rows = a->len, inner, cols;
    if (!pv_matrix_width(a, &inner, line, PRPL_MSG_MATMUL_JAGGED_LEFT_MATRIX) ||
        !pv_matrix_width(b, &cols, line, PRPL_MSG_MATMUL_JAGGED_RIGHT_MATRIX))
        return pv_null();
    if (inner != b->len) {
        char message[160];
        snprintf(message, sizeof(message), PRPL_MSG_MATMUL_SHAPE, (long long)rows, (long long)inner,
                 (long long)b->len, (long long)cols);
        prpl_fault(PRPL_CODE_F009, message, line);
        return pv_null();
    }
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < rows; ++i) {
        prpl_val_t row = pv_list_new();
        for (int64_t j = 0; j < cols; ++j) {
            double acc = 0.0;
            for (int64_t k = 0; k < inner; ++k) {
                prpl_val_t av = pv_at(pv_at(a, i).as.list, k);
                prpl_val_t bv = pv_at(pv_at(b, k).as.list, j);
                acc += pv_numeric_value(av) * pv_numeric_value(bv);
            }
            pv_list_push_mut(row.as.list, pv_float(acc));
        }
        pv_list_push_mut(out.as.list, row);
    }
    return out;
}

static prpl_val_t pv_builtin_read(int argc, const prpl_val_t *argv) {
    if (argc < 1)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
#ifdef PRPL_WASM_NO_FS
    (void)argv;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    const char *path = pv_to_str(argv[0]);
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    long sz = fseek(fp, 0, SEEK_END) == 0 ? ftell(fp) : -1;
    if (sz < 0 || fseek(fp, 0, SEEK_SET) != 0) {
        fclose(fp);
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    }
    char *buf = (char *)prpl_rt_alloc((size_t)sz + 1);
    size_t got = fread(buf, 1, (size_t)sz, fp);
    bool complete = !ferror(fp) && got == (size_t)sz;
    if (fclose(fp) || !complete)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    buf[got] = '\0';
    prpl_val_t data = pv_text_n(buf, got);
    const char *extension = strrchr(path, '.');
    if (extension && !strcmp(extension, ".json"))
        data.origin = PRPL_JSON_SOURCE;
    if (extension && !strcmp(extension, ".csv")) {
        if (prpl_memchr_simd((const uint8_t *)buf, got, 0))
            return pv_err("ValidationError", PRPL_MSG_EMBEDDED_NUL_IN_SCALAR);
        data.tag = PV_CSV;
    }
    return data;
#endif
}

typedef enum { SOP_FILTER = 1, SOP_MAP = 2, SOP_TAKE = 3 } prpl_sop_kind_t;

typedef struct prpl_stream_op {
    prpl_sop_kind_t kind;
    prpl_val_t fn;
    int64_t remaining;
    struct prpl_stream_op *next;
} prpl_stream_op_t;

struct prpl_vstream {
    void *frame;
    size_t frame_bytes;
    void (*promote_fields)(void *);
    prpl_step_val_fn_t step;
    prpl_stream_op_t *ops_head;
    prpl_stream_op_t *ops_tail;
};

static prpl_val_t pv_stream_new(void *frame, size_t bytes, void (*promote)(void *),
                                prpl_step_val_fn_t step) {
    prpl_vstream_t *st = (prpl_vstream_t *)prpl_rt_alloc(sizeof(prpl_vstream_t));
    st->frame = frame;
    st->frame_bytes = bytes;
    st->promote_fields = promote;
    st->step = step;
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_STREAM;
    v.as.stream = st;
    return v;
}
