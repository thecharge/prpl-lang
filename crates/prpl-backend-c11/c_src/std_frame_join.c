#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    int64_t left, right;
} pv_frame_pair;
typedef struct {
    int64_t start, end;
} pv_match_range;
typedef struct {
    pv_frame_t left, right;
    pv_frame_t left_keys, right_keys;
    bool indexed, reverse, inner, outer;
    int64_t count;
    pv_frame_pair *pairs;
} pv_join_plan;

static void pv_join_index(pv_frame_t *keys, const pv_frame_t *t, int line) {
    *keys = *t;
    keys->cols = prpl_rt_alloc(sizeof(pv_column_t));
    keys->width = 1;
    prpl_val_t bits = pv_frame_bits(t->rows, line);
    for (int64_t i = 0; i < t->rows; i++)
        pv_frame_mark(bits, i);
    bool text = t->rows && pv_at(t->index.as.list, 0).tag == PV_TEXT;
    keys->cols[0] = (pv_column_t){pv_text(""), pv_text(text ? "text" : "i64"), t->index, bits};
}
static const char *pv_join_keys(pv_join_plan *p, const prpl_val_t *args, int line) {
    if (p->indexed) {
        pv_join_index(&p->left_keys, &p->left, line);
        pv_join_index(&p->right_keys, &p->right, line);
    } else {
        p->left_keys = p->left;
        p->right_keys = p->right;
        const char *err = pv_frame_project(&p->left_keys, args[2]);
        if (!err)
            err = pv_frame_project(&p->right_keys, args[2]);
        if (err)
            return err;
        if (!p->left_keys.width)
            return PRPL_MSG_FRAME_SCHEMA;
    }
    for (int64_t i = 0; i < p->left.width; i++) {
        prpl_val_t name = p->left.cols[i].name;
        if (pv_frame_slot(&p->right, name) >= 0 &&
            (p->indexed || pv_frame_slot(&p->left_keys, name) < 0))
            return PRPL_MSG_FRAME_LABEL;
    }
    if (p->indexed && (!p->left.rows || !p->right.rows))
        return NULL;
    for (int64_t i = 0; i < p->left_keys.width; i++)
        if (!pv_eq_raw(p->left_keys.cols[i].dtype, p->right_keys.cols[i].dtype))
            return PRPL_MSG_FRAME_SCHEMA;
    return NULL;
}
static const char *pv_join_read(pv_join_plan *p, const char *op, const prpl_val_t *args, int line) {
    p->indexed = !strcmp(op, "join");
    prpl_val_t how = args[p->indexed ? 2 : 3];
    if (how.tag != PV_TEXT)
        return PRPL_MSG_FRAME_SCHEMA;
    p->reverse = !strcmp(how.as.s, "right");
    p->inner = !strcmp(how.as.s, "inner");
    p->outer = !strcmp(how.as.s, "outer");
    if (!p->reverse && !p->inner && !p->outer && strcmp(how.as.s, "left"))
        return PRPL_MSG_FRAME_SCHEMA;
    const char *err = pv_frame_open(&p->left, "copy", args);
    if (!err)
        err = pv_frame_open(&p->right, "copy", args + 1);
    if (err)
        return err;
    return pv_join_keys(p, args, line);
}

static int pv_join_order(const pv_frame_t *lookup, int64_t j, const pv_frame_t *outer, int64_t i) {
    for (int64_t k = 0; k < lookup->width; k++) {
        pv_column_t a = lookup->cols[k], b = outer->cols[k];
        bool left = pv_frame_present(a, j), right = pv_frame_present(b, i);
        if (left != right)
            return left ? -1 : 1;
        if (!left)
            continue;
        int cmp = pv_frame_compare(pv_at(a.data.as.list, j), pv_at(b.data.as.list, i));
        if (cmp)
            return cmp;
    }
    return 0;
}
static int64_t pv_join_bound(const pv_frame_t *lookup, const int64_t *order,
                             const pv_frame_t *outer, int64_t row, bool upper) {
    int64_t lo = 0, hi = lookup->rows;
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        int cmp = pv_join_order(lookup, order[mid], outer, row);
        if (cmp < 0 || (upper && !cmp))
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo;
}
static bool pv_join_ascending(const pv_frame_t *keys) {
    for (int64_t i = 1; i < keys->rows; ++i)
        if (pv_join_order(keys, i - 1, keys, i) > 0)
            return false;
    return true;
}

/* Preserve the entire equal range for each repeated outer key. */
static void pv_join_scan(const pv_frame_t *lookup, const pv_frame_t *outer,
                         pv_match_range *ranges) {
    int64_t cursor = 0;
    for (int64_t i = 0; i < outer->rows; ++i) {
        if (i > 0 && pv_join_order(outer, i - 1, outer, i) == 0) {
            ranges[i] = ranges[i - 1];
            continue;
        }
        while (cursor < lookup->rows && pv_join_order(lookup, cursor, outer, i) < 0)
            ++cursor;
        int64_t first = cursor;
        while (cursor < lookup->rows && pv_join_order(lookup, cursor, outer, i) == 0)
            ++cursor;
        ranges[i] = (pv_match_range){first, cursor};
    }
}
static int64_t *pv_join_ranges(const pv_frame_t *lookup, const pv_frame_t *outer,
                               pv_match_range *ranges) {
    if (!lookup->rows) {
        for (int64_t i = 0; i < outer->rows; ++i)
            ranges[i] = (pv_match_range){0, 0};
        return NULL;
    }
    if (pv_join_ascending(outer) && pv_join_ascending(lookup)) {
        int64_t *order = prpl_rt_alloc_raw((size_t)lookup->rows * sizeof(*order));
        for (int64_t j = 0; j < lookup->rows; ++j)
            order[j] = j;
        pv_join_scan(lookup, outer, ranges);
        return order;
    }
    pv_frame_keys keys = {lookup->cols, lookup->width, true};
    int64_t *order = pv_frame_permutation(keys, lookup->rows);
    for (int64_t i = 0; i < outer->rows; ++i) {
        int64_t lo = pv_join_bound(lookup, order, outer, i, false);
        int64_t hi = pv_join_bound(lookup, order, outer, i, true);
        ranges[i] = (pv_match_range){lo, hi};
    }
    return order;
}
static void pv_join_emit(pv_join_plan *p, int64_t i, int64_t j) {
    p->pairs[p->count++] = p->reverse ? (pv_frame_pair){j, i} : (pv_frame_pair){i, j};
}
static int64_t pv_join_size(pv_join_plan *p, const pv_frame_t *lookup, const pv_frame_t *outer,
                            const int64_t *order, pv_match_range *ranges, uint8_t *hit) {
    int64_t n = p->outer ? lookup->rows : 0;
    for (int64_t i = 0; i < outer->rows; i++) {
        int64_t lo = ranges[i].start, hi = ranges[i].end;
        if (hit && lo < hi && !hit[order[lo]]) {
            for (int64_t j = lo; j < hi; j++)
                hit[order[j]] = 1;
            n -= hi - lo;
        }
        int64_t add = hi == lo ? !p->inner : hi - lo;
        if (add > INT64_MAX - n)
            return -1;
        n += add;
    }

    return n;
}
static void pv_join_fill(pv_join_plan *p, const pv_frame_t *lookup, const pv_frame_t *outer,
                         const int64_t *order, pv_match_range *ranges, uint8_t *hit) {
    for (int64_t i = 0; i < outer->rows; i++) {
        pv_match_range r = ranges[i];
        if (!p->inner && r.start == r.end)
            pv_join_emit(p, i, -1);
        for (int64_t j = r.start; j < r.end; j++)
            pv_join_emit(p, i, order[j]);
    }
    if (hit)
        for (int64_t j = 0; j < lookup->rows; j++)
            if (!hit[j])
                pv_join_emit(p, -1, j);
}
static const char *pv_join_pairs(pv_join_plan *p) {
    const pv_frame_t *lookup = p->reverse ? &p->left_keys : &p->right_keys;
    const pv_frame_t *outer = p->reverse ? &p->right_keys : &p->left_keys;
    if ((uint64_t)outer->rows > SIZE_MAX / sizeof(pv_match_range) ||
        (uint64_t)lookup->rows > SIZE_MAX / sizeof(int64_t))
        return PRPL_MSG_FRAME_SCHEMA;
    uint8_t *hit = p->outer && lookup->rows ? prpl_rt_alloc((size_t)lookup->rows) : NULL;
    pv_match_range *ranges =
        outer->rows ? prpl_rt_alloc_raw((size_t)outer->rows * sizeof(*ranges)) : NULL;
    int64_t *order = pv_join_ranges(lookup, outer, ranges);
    int64_t n = pv_join_size(p, lookup, outer, order, ranges, hit);
    if ((uint64_t)n > SIZE_MAX / sizeof(prpl_val_t) ||
        (uint64_t)n > SIZE_MAX / sizeof(pv_frame_pair))
        return PRPL_MSG_FRAME_SCHEMA;
    if (n)
        p->pairs = prpl_rt_alloc_raw((size_t)n * sizeof(*p->pairs));
    pv_join_fill(p, lookup, outer, order, ranges, hit);
    return p->count == n ? NULL : PRPL_MSG_FRAME_SCHEMA;
}

static prpl_val_t pv_join_column(const pv_join_plan *p, const pv_column_t *a, const pv_column_t *b,
                                 int line) {
    pv_column_t out = a ? *a : *b;
    out.data = pv_frame_list(p->count);
    out.bits = pv_frame_bits(p->count, line);
    prpl_val_t empty = pv_frame_placeholder(out.dtype);
    for (int64_t i = 0; i < p->count; i++) {
        pv_frame_pair pair = p->pairs[i];
        bool left = a && pair.left >= 0;
        const pv_column_t *src = left ? a : b;
        int64_t row = left ? pair.left : pair.right;
        prpl_val_t value = empty;
        if (src && row >= 0) {
            if (pv_frame_present(*src, row))
                pv_frame_mark(out.bits, i);
            value = pv_at(src->data.as.list, row);
        }
        pv_list_push_mut(out.data.as.list, value);
    }
    return pv_frame_record(out);
}
static prpl_val_t pv_join_labels(const pv_join_plan *p) {
    prpl_val_t labels = pv_frame_list(p->count);
    for (int64_t i = 0; i < p->count; i++) {
        pv_frame_pair pair = p->pairs[i];
        prpl_val_t label = pv_int(i);
        if (p->indexed)
            label = pair.left >= 0 ? pv_at(p->left.index.as.list, pair.left)
                                   : pv_at(p->right.index.as.list, pair.right);
        pv_list_push_mut(labels.as.list, label);
    }
    return labels;
}
static prpl_val_t pv_frame_join(const char *op, const prpl_val_t *args, int line) {
    pv_join_plan p = {0};
    const char *err = pv_join_read(&p, op, args, line);
    if (!err)
        err = pv_join_pairs(&p);
    if (err)
        return pv_frame_fail(err, line);
    prpl_val_t names = pv_list_new(), cols = pv_list_new();
    for (int64_t i = 0; i < p.left.width; i++) {
        pv_column_t *a = &p.left.cols[i];
        int64_t j = pv_frame_slot(&p.right, a->name);
        pv_list_push_mut(names.as.list, a->name);
        pv_list_push_mut(cols.as.list,
                         pv_join_column(&p, a, j < 0 ? NULL : &p.right.cols[j], line));
    }
    for (int64_t i = 0; i < p.right.width; i++) {
        pv_column_t *b = &p.right.cols[i];
        if (pv_frame_slot(&p.left, b->name) >= 0)
            continue;
        pv_list_push_mut(names.as.list, b->name);
        pv_list_push_mut(cols.as.list, pv_join_column(&p, NULL, b, line));
    }
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "index", pv_join_labels(&p));
    pv_rec_set_mut(out.as.rec, "names", names);
    pv_rec_set_mut(out.as.rec, "columns", cols);
    pv_rec_set_mut(out.as.rec, "rows", pv_int(p.count));
    return out;
}
#endif
