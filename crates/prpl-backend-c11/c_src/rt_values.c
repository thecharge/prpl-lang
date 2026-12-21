// Construct and copy native scalar, list, record, and error values.
#if defined(__OPTIMIZE__) && (defined(__GNUC__) || defined(__clang__)) &&                          \
    !defined(PRPL_ADDRESS_SANITIZED) && !defined(__SANITIZE_ADDRESS__)
#define PRPL_INLINE static inline __attribute__((always_inline))
#else
#define PRPL_INLINE static inline
#endif
PRPL_INLINE prpl_val_t pv_null(void) { return (prpl_val_t){.tag = PV_NULL}; }
PRPL_INLINE prpl_val_t pv_int(int64_t x) { return (prpl_val_t){.tag = PV_INT, .as.i = x}; }
PRPL_INLINE prpl_val_t pv_float(double x) { return (prpl_val_t){.tag = PV_FLOAT, .as.f = x}; }
PRPL_INLINE prpl_val_t pv_bool(bool x) { return (prpl_val_t){.tag = PV_BOOL, .as.b = x}; }
PRPL_INLINE prpl_val_t pv_text(const char *s) {
    return (prpl_val_t){.tag = PV_TEXT, .as.s = s ? s : ""};
}
static prpl_val_t pv_qty(double x, int8_t m, int8_t s, int8_t kg, int8_t a, int8_t rad) {
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    if (m == 0 && s == 0 && kg == 0 && a == 0 && rad == 0) {
        v.tag = PV_FLOAT;
        v.as.f = x;
        return v;
    }
    v.tag = PV_QTY;
    v.as.qty.val = x;
    v.as.qty.m = m;
    v.as.qty.s = s;
    v.as.qty.kg = kg;
    v.as.qty.a = a;
    v.as.qty.rad = rad;
    return v;
}
static prpl_val_t pv_fn(prpl_closure_fn_t fn, prpl_vrec_t *env) {
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_FN;
    v.as.cl.fn = fn;
    v.as.cl.env = env;
    return v;
}
static prpl_val_t pv_err_path(const char *kind, const char *msg, const char *path) {
    prpl_verr_t *e = (prpl_verr_t *)prpl_rt_alloc(sizeof(prpl_verr_t));
    e->kind = kind ? kind : "Error";
    e->msg = msg ? prpl_rt_strdup(msg) : "";
    e->path = path ? prpl_rt_strdup(path) : "";
    e->fields = NULL;
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_ERR;
    v.as.err = e;
    return v;
}
static prpl_val_t pv_err(const char *kind, const char *msg) { return pv_err_path(kind, msg, ""); }

static prpl_vlist_t *pv_list_alloc(int64_t cap) {
    prpl_vlist_t *l = (prpl_vlist_t *)prpl_rt_alloc(sizeof(prpl_vlist_t));
    if (cap > 0) {
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_val_t))) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
            return l;
        }
        l->items = (prpl_val_t *)prpl_rt_alloc((size_t)cap * sizeof(prpl_val_t));
        l->cap = cap;
    }
    return l;
}

static prpl_val_t pv_list_new(void) {
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_LIST;
    v.as.list = pv_list_alloc(4);
    return v;
}

PRPL_INLINE prpl_val_t pv_at(const prpl_vlist_t *list, int64_t i) {
    if (list->marks)
        return pv_bool(list->marks->values[i] == list->marks->generation);
    if (list->singles)
        return pv_float((double)list->singles[i]);
    if (list->signed_bytes)
        return pv_int(list->signed_bytes[i]);
    if (list->numbers)
        return pv_float(list->numbers[i]);
    return list->integers ? pv_int(list->integers->values[i]) : list->items[i];
}

static prpl_marks *pv_new_marks(size_t bytes) {
    size_t size = (bytes + 15u) & ~(size_t)15u;
    prpl_owner *owner = NULL;
    // Round large growing ranges to page boundaries, charging the full reservation.
    if (size >= PRPL_TREE_PAGE_BYTES && size <= 64u * PRPL_TREE_PAGE_BYTES)
        size = (size + PRPL_TREE_PAGE_BYTES - 1u) & ~(size_t)(PRPL_TREE_PAGE_BYTES - 1u);
    else if (size >= 256u && size < PRPL_TREE_PAGE_BYTES) {
        size_t rounded = 256u;
        while (rounded < size)
            rounded *= 2;
        size = rounded;
    }
    prpl_owner *spare = prpl_find_marks(size);
    if (spare) {
        owner = prpl_rt_alloc(sizeof(*owner));
        prpl_charge_raw(spare->capacity);
        prpl_mark_bytes -= spare->capacity;
        *owner = *spare;
        *spare = (prpl_owner){0};
        owner->next = prpl_owners;
        prpl_owners = owner;
        prpl_owned_bytes += (int64_t)owner->capacity;
        ASAN_UNPOISON_MEMORY_REGION(owner->bytes, owner->capacity);
    } else {
        prpl_owner_reserve(&owner, size);
        owner->marks = true;
        ((prpl_marks *)owner->bytes)->generation = UINT32_MAX;
    }
    prpl_marks *marks = owner->bytes;
    if (++marks->generation == 0) {
        memset(marks, 0, owner->capacity);
        marks->generation = 1;
    }
    return marks;
}

static prpl_val_t pv_false_range(int64_t end) {
    if (end <= 0)
        return pv_list_new();
    if ((uint64_t)end > (SIZE_MAX - sizeof(prpl_marks) - 15u) / sizeof(uint32_t)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
        return pv_null();
    }
    prpl_vlist_t *list = pv_list_alloc(0);
    list->marks = pv_new_marks(sizeof(prpl_marks) + (size_t)end * sizeof(uint32_t));
    list->len = end;
    return (prpl_val_t){.tag = PV_LIST, .as.list = list};
}

static prpl_val_t pv_int_range(int64_t start, int64_t end) {
    uint64_t count = end > start ? (uint64_t)end - (uint64_t)start : 0;
    if (count > (SIZE_MAX - sizeof(prpl_int_buffer)) / sizeof(int64_t) ||
        count > (INT64_MAX - sizeof(prpl_int_buffer)) / sizeof(int64_t)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return pv_null();
    }
    prpl_int_buffer *data = prpl_rt_alloc_raw(sizeof(*data) + count * sizeof(int64_t));
    data->len = data->capacity = (int64_t)count;
    for (int64_t i = 0; i < data->len; ++i)
        data->values[i] = start + i;
    prpl_vlist_t *list = pv_list_alloc(0);
    list->integers = data;
    list->len = data->len;
    list->shared = true;
    return (prpl_val_t){.tag = PV_LIST, .as.list = list};
}

PRPL_INLINE prpl_val_t pv_share(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list && !v.as.list->shared)
        v.as.list->shared = true;
    return v;
}

// Consecutive builder appends can extend the last allocation in the current page.
// A saved slice forces copy-on-write before reaching this point.
static bool pv_list_extend(prpl_vlist_t *list, int64_t capacity) {
#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_tree_pg_t *page = g_prpl_tree_head;
    if (!page || !list->items || list->shared)
        return false;
    size_t old = ((size_t)list->cap * sizeof(prpl_val_t) + 15u) & ~(size_t)15u;
    size_t next = ((size_t)capacity * sizeof(prpl_val_t) + 15u) & ~(size_t)15u;
    if ((uint8_t *)list->items + old != page->data + page->used ||
        next - old > page->cap - page->used)
        return false;
    if (next != old) {
        prpl_charge_raw(next - old);
        ASAN_UNPOISON_MEMORY_REGION(page->data + page->used, next - old);
        page->used += next - old;
    }
    list->cap = capacity;
    return true;
#else
    (void)list;
    (void)capacity;
    return false;
#endif
}

static void pv_list_reserve(prpl_vlist_t *l, int64_t minimum) {
    if (l->cap > INT64_MAX / 2) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
        return;
    }
    int64_t ncap = l->cap == 0 ? 4 : l->cap * 2;
    if (ncap < minimum)
        ncap = minimum;
    if ((uint64_t)ncap > (SIZE_MAX - 15u) / sizeof(prpl_val_t)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
        return;
    }
    if (pv_list_extend(l, ncap))
        return;
    prpl_val_t *next = prpl_rt_alloc_raw((size_t)ncap * sizeof(prpl_val_t));
    if (l->len > 0)
        memcpy(next, l->items, (size_t)l->len * sizeof(prpl_val_t));
    l->items = next;
    l->cap = ncap;
}

PRPL_INLINE void pv_list_push_mut(prpl_vlist_t *l, prpl_val_t item) {
    pv_share(item);
    if (l->len >= l->cap)
        pv_list_reserve(l, l->len);
    l->items[l->len++] = item;
}

static void pv_list_spread_mut(prpl_vlist_t *l, prpl_val_t src) {
    if (src.tag != PV_LIST || !src.as.list || !src.as.list->len)
        return;
    const prpl_vlist_t *source = src.as.list;
    int64_t count = source->len;
    if (count > INT64_MAX - l->len) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
        return;
    }
    if (l->len + count > l->cap)
        pv_list_reserve(l, l->len + count);
    if (source->items) {
        // List insertion already marked nested lists as shared. Preserve that invariant.
        memcpy(l->items + l->len, source->items, (size_t)count * sizeof(*l->items));
        l->len += count;
    } else {
        for (int64_t i = 0; i < count; ++i)
            pv_list_push_mut(l, pv_at(source, i));
    }
}

static prpl_vrec_t *pv_rec_alloc(int64_t cap) {
    prpl_vrec_t *r = (prpl_vrec_t *)prpl_rt_alloc(sizeof(prpl_vrec_t));
    if (cap > 0) {
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_kv_t))) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, 0);
            return r;
        }
        r->entries = (prpl_kv_t *)prpl_rt_alloc((size_t)cap * sizeof(prpl_kv_t));
        r->cap = cap;
    }
    return r;
}

static prpl_val_t pv_rec_new(void) {
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_REC;
    v.as.rec = pv_rec_alloc(4);
    return v;
}

static void pv_rec_write(prpl_vrec_t *r, const char *key, prpl_val_t val, bool literal) {
    pv_share(val);
    for (int64_t i = 0; i < r->len; ++i) {
        if (strcmp(r->entries[i].key, key) == 0) {
            r->entries[i].val = val;
            return;
        }
    }
    if (r->len >= r->cap) {
        if (r->cap > INT64_MAX / 2) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, 0);
            return;
        }
        int64_t ncap = r->cap == 0 ? 4 : r->cap * 2;
        if ((uint64_t)ncap > (uint64_t)(SIZE_MAX / sizeof(prpl_kv_t))) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, 0);
            return;
        }
        prpl_kv_t *ne = (prpl_kv_t *)prpl_rt_alloc((size_t)ncap * sizeof(prpl_kv_t));
        if (r->len > 0)
            memcpy(ne, r->entries, (size_t)r->len * sizeof(prpl_kv_t));
        r->entries = ne;
        r->cap = ncap;
    }
    r->entries[r->len].key = literal ? key : prpl_rt_strdup(key);
    r->entries[r->len].val = val;
    r->len++;
}

static void pv_rec_set_mut(prpl_vrec_t *r, const char *key, prpl_val_t val) {
    pv_rec_write(r, key, val, false);
}

static void pv_rec_spread_mut(prpl_vrec_t *r, prpl_val_t src) {
    if (src.tag == PV_REC && src.as.rec) {
        for (int64_t i = 0; i < src.as.rec->len; ++i) {
            pv_rec_set_mut(r, src.as.rec->entries[i].key, src.as.rec->entries[i].val);
        }
    }
}

// Receiving defaults must never change the source record.
static prpl_vrec_t *pv_record_binding(const prpl_vrec_t *src) {
    prpl_vrec_t *volatile copy = pv_rec_alloc(src->len);
    copy->len = src->len;
    if (copy->len)
        memcpy(copy->entries, src->entries, (size_t)copy->len * sizeof(prpl_kv_t));
    return copy;
}

// Keep numbers in registers. Lists detach on the first write through a shared binding.
PRPL_INLINE prpl_val_t pv_bind(prpl_val_t v) {
    if (v.tag == PV_REC && v.as.rec)
        v.as.rec = pv_record_binding(v.as.rec);
    return pv_share(v);
}

static prpl_val_t pv_clone(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list) {
        prpl_vlist_t *nl = pv_list_alloc(v.as.list->len > 0 ? v.as.list->len : 4);
        for (int64_t i = 0; i < v.as.list->len; ++i)
            pv_list_push_mut(nl, pv_clone(pv_at(v.as.list, i)));
        prpl_val_t out;
        memset(&out, 0, sizeof(out));
        out.tag = PV_LIST;
        out.as.list = nl;
        return out;
    }
    if (v.tag == PV_REC && v.as.rec) {
        prpl_vrec_t *nr = pv_rec_alloc(v.as.rec->len > 0 ? v.as.rec->len : 4);
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            pv_rec_set_mut(nr, v.as.rec->entries[i].key, pv_clone(v.as.rec->entries[i].val));
        }
        prpl_val_t out;
        memset(&out, 0, sizeof(out));
        out.tag = PV_REC;
        out.as.rec = nr;
        return out;
    }
    return v;
}

PRPL_INLINE bool pv_truthy(prpl_val_t v) {
    switch (v.tag) {
    case PV_BOOL:
        return v.as.b;
    case PV_NULL:
        return false;
    case PV_INT:
        return v.as.i != 0;
    case PV_ERR:
        return false;
    default:
        return true;
    }
}

static bool pv_is_fail(prpl_val_t v) {
    if (v.tag == PV_NULL || v.tag == PV_ERR)
        return true;
    if (v.tag == PV_ENUM && v.as.en && v.as.en->enum_name) {
        size_t l = strlen(v.as.en->enum_name);
        if (l >= 5 && strcmp(v.as.en->enum_name + l - 5, "Error") == 0)
            return true;
    }
    return false;
}

static prpl_val_t pv_enum_new(const char *ename, const char *variant, int argc,
                              const prpl_val_t *argv) {
    prpl_venum_t *en = (prpl_venum_t *)prpl_rt_alloc(sizeof(prpl_venum_t));
    en->enum_name = ename;
    en->variant = variant;
    en->fields = pv_list_alloc(argc > 0 ? argc : 1);
    for (int i = 0; i < argc; ++i)
        pv_list_push_mut(en->fields, argv[i]);
    prpl_val_t v;
    memset(&v, 0, sizeof(v));
    v.tag = PV_ENUM;
    v.as.en = en;
    return v;
}

// A signed byte product has magnitude at most 16384. Bound every prefix, not just the sum.
// Fall back to the checked loop before changing the accumulator on any uncertain input.
static inline bool pv_try_packed_sum(prpl_val_t *total, prpl_val_t a, prpl_val_t b, int64_t n) {
    if (n <= 0 || n > INT64_MAX / 16384)
        return false;
    if (a.tag != PV_LIST || b.tag != PV_LIST || !a.as.list || !b.as.list)
        return false;
    if (a.as.list->len < n || b.as.list->len < n)
        return false;
    if (total->tag == PV_FLOAT)
        return pv_float_product(total, a.as.list, b.as.list, n);
    if (total->tag != PV_INT)
        return false;
    const int8_t *left = a.as.list->signed_bytes;
    const int8_t *right = b.as.list->signed_bytes;
    if (!left || !right)
        return false;
    int64_t bound = n * 16384;
    if (total->as.i > INT64_MAX - bound || total->as.i < INT64_MIN + bound)
        return false;
    total->as.i += pv_signed_product(left, right, n);
    return true;
}

static bool pv_pair_operand(prpl_val_t v, int64_t n) {
    return v.tag == PV_LIST && v.as.list && v.as.list->len >= n && v.as.list->signed_bytes;
}

static bool pv_pair_bound(prpl_val_t value, int64_t bound) {
    return value.tag == PV_INT && value.as.i >= INT64_MIN + bound &&
           value.as.i <= INT64_MAX - bound;
}

static bool pv_try_float_pair(prpl_val_t *x, prpl_val_t *y, prpl_val_t q, prpl_val_t a,
                              prpl_val_t b, int64_t n) {
    if (q.tag != PV_LIST || !q.as.list || q.as.list->len < n)
        return false;
    if (!q.as.list->singles && !q.as.list->numbers)
        return false;
    if (!pv_pair_operand(a, n) || !pv_pair_operand(b, n))
        return false;
#ifdef PRPL_WIDE_PRODUCTS
    if (n >= 8 && pv_wide_available()) {
        pv_float_signed_pair(q.as.list, a.as.list->signed_bytes, b.as.list->signed_bytes, n,
                             &x->as.f, &y->as.f);
        return true;
    }
#endif
    const int8_t *la = a.as.list->signed_bytes, *lb = b.as.list->signed_bytes;
    double sx = x->as.f, sy = y->as.f;
    for (int64_t i = 0; i < n; ++i) {
        double qv = q.as.list->singles ? (double)q.as.list->singles[i] : q.as.list->numbers[i];
        sx += qv * (double)la[i];
        sy += qv * (double)lb[i];
    }
    x->as.f = sx, y->as.f = sy;
    return true;
}

static inline bool pv_try_packed_pair(prpl_val_t *x, prpl_val_t *y, prpl_val_t q, prpl_val_t a,
                                      prpl_val_t b, int64_t n) {
    if (n <= 0 || n > 65536 || x == y)
        return false;
    if (x->tag == PV_FLOAT && y->tag == PV_FLOAT)
        return pv_try_float_pair(x, y, q, a, b, n);
    if (!pv_pair_bound(*x, n * 16384) || !pv_pair_bound(*y, n * 16384))
        return false;
    if (!pv_pair_operand(q, n) || !pv_pair_operand(a, n) || !pv_pair_operand(b, n))
        return false;
    const int8_t *query = q.as.list->signed_bytes;
    const int8_t *left = a.as.list->signed_bytes;
    const int8_t *right = b.as.list->signed_bytes;
#ifdef PRPL_WIDE_PRODUCTS
    int tier = pv_simd_tier();
    if (tier >= 2 && n >= 64) {
        pv_signed_pair_vnni(query, left, right, n, &x->as.i, &y->as.i);
        return true;
    }
    if (tier >= 1) {
        pv_signed_pair(query, left, right, n, &x->as.i, &y->as.i);
        return true;
    }
#endif
    x->as.i += pv_signed_product(query, left, n);
    y->as.i += pv_signed_product(query, right, n);
    return true;
}

// Full dot products require equal lengths. Prefix reductions permit longer operands.
static inline bool pv_equal_byte_pair(prpl_val_t *x, prpl_val_t *y, prpl_val_t q, prpl_val_t a,
                                      prpl_val_t b) {
    if (!pv_pair_operand(q, 0) || !pv_pair_operand(a, 0) || !pv_pair_operand(b, 0))
        return false;
    int64_t n = q.as.list->len;
    return a.as.list->len == n && b.as.list->len == n && pv_try_packed_pair(x, y, q, a, b, n);
}

static bool pv_fits_bytes(const prpl_vlist_t *src) {
    if (src->signed_bytes)
        return true;
    for (int64_t i = 0; i < src->len; ++i) {
        prpl_val_t item = pv_at(src, i);
        if (item.tag != PV_INT || item.as.i < INT8_MIN || item.as.i > INT8_MAX)
            return false;
    }
    return src->len > 0;
}

// A completed comprehension owns its fresh storage. Narrow only after validating every value.
// The byte at i precedes the next unread boxed value. No extra allocation or alias is needed.
static void pv_finish_comprehension(prpl_val_t result) {
    if (result.tag != PV_LIST || !result.as.list)
        return;
    prpl_vlist_t *list = result.as.list;
    if (list->shared || !list->items || !pv_fits_bytes(list))
        return;
    int8_t *bytes = (int8_t *)list->items;
    for (int64_t i = 0; i < list->len; ++i)
        bytes[i] = (int8_t)list->items[i].as.i;
    *list = (prpl_vlist_t){.signed_bytes = bytes, .len = list->len, .shared = true};
}
