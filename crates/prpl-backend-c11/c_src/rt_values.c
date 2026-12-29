// Construct and copy native scalar, list, record, and error values.
#if defined(__OPTIMIZE__) && (defined(__GNUC__) || defined(__clang__)) &&                          \
    !defined(PRPL_ADDRESS_SANITIZED) && !defined(__SANITIZE_ADDRESS__)
#define PRPL_INLINE static inline __attribute__((always_inline))
#ifdef __clang__
#define PRPL_MINSIZE __attribute__((minsize))
#else
#define PRPL_MINSIZE
#endif
#else
#define PRPL_INLINE static inline
#define PRPL_MINSIZE
#endif
PRPL_INLINE prpl_val_t pv_null(void) { return (prpl_val_t){.tag = PV_NULL}; }
PRPL_INLINE prpl_val_t pv_int(int64_t x) { return (prpl_val_t){.tag = PV_INT, .as.i = x}; }
PRPL_INLINE prpl_val_t pv_float(double x) { return (prpl_val_t){.tag = PV_FLOAT, .as.f = x}; }
PRPL_INLINE prpl_val_t pv_bool(bool x) { return (prpl_val_t){.tag = PV_BOOL, .as.b = x}; }
PRPL_INLINE prpl_val_t pv_text(const char *s) {
    return (prpl_val_t){.tag = PV_TEXT, .as.s = s ? s : ""};
}
static inline prpl_val_t pv_text_n(const char *s, size_t n) {
    // A zero length view may point into the middle of a non-terminated input buffer.
    if (n == 0)
        return pv_text("");
    if (n > UINT32_MAX)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, g_prpl_allocation_line);
    return (prpl_val_t){.tag = PV_TEXT, .text_bytes = (uint32_t)n, .as.s = s ? s : ""};
}
static inline size_t pv_text_bytes(prpl_val_t value) {
    return value.text_bytes ? (size_t)value.text_bytes : strlen(value.as.s);
}
static prpl_val_t pv_text_segment(const char *p, size_t n) {
    char *seg = (char *)prpl_rt_alloc(n + 1);
    memcpy(seg, p, n);
    seg[n] = '\0';
    return pv_text_n(seg, n);
}
static inline bool pv_contains_zero(prpl_val_t v) {
    return v.tag == PV_TEXT && v.text_bytes &&
           prpl_memchr_simd((const uint8_t *)v.as.s, v.text_bytes, 0) != NULL;
}
static inline prpl_utext_t pv_text_view(prpl_val_t value) {
    if (value.tag != PV_TEXT)
        return (prpl_utext_t){"", 0};
    return (prpl_utext_t){value.as.s, (int64_t)pv_text_bytes(value)};
}
static size_t pv_text_scalars(prpl_val_t value) {
    if (!value.text_bytes)
        return prpl_utf8_len(value.as.s);
    size_t count = 0;
    for (size_t i = 0; i < value.text_bytes; ++i)
        count += ((unsigned char)value.as.s[i] & 0xC0u) != 0x80u;
    return count;
}
static inline int pv_text_compare(prpl_val_t a, prpl_val_t b) {
    if (!a.text_bytes && !b.text_bytes)
        return strcmp(a.as.s, b.as.s);
    size_t na = pv_text_bytes(a), nb = pv_text_bytes(b);
    int prefix = memcmp(a.as.s, b.as.s, na < nb ? na : nb);
    return prefix ? prefix : (na > nb) - (na < nb);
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
#ifdef PRPL_PACKAGE_COUNT
    v.as.cl.package = prpl_package_id;
#endif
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
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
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
    v.as.list = pv_list_alloc(0);
    return v;
}

#if !defined(PRPL_EMBEDDED_NO_STD)
static prpl_val_t pv_str_pool_at(const prpl_vlist_t *l, int64_t i);
static prpl_val_t pv_col_list_at(const prpl_vlist_t *l, int64_t i);
static uint8_t pv_pack_kind_for_int(int64_t x);
static bool pv_packed_list_push(prpl_vlist_t *l, prpl_val_t item);
static bool pv_packed_list_set(prpl_vlist_t *l, int64_t at, prpl_val_t val);
static bool pv_str_pool_push(prpl_vlist_t *l, prpl_val_t item);
static bool pv_col_list_push(prpl_vlist_t *l, prpl_val_t item);
static bool pv_col_try_promote(prpl_vlist_t *l, prpl_val_t next);

static int64_t pv_packed_width(uint8_t kind) {
    static const uint8_t widths[] = {8, 1, 1, 2, 2, 4, 4, 4, 1, 8};
    return widths[kind];
}

static prpl_val_t pv_packed_at(const prpl_vlist_t *list, int64_t i) {
    switch (list->packing) {
    case PRPL_PACK_I8:
        return pv_int(((const int8_t *)list->packed)[i]);
    case PRPL_PACK_U8:
        return pv_int(((const uint8_t *)list->packed)[i]);
    case PRPL_PACK_I16:
        return pv_int(((const int16_t *)list->packed)[i]);
    case PRPL_PACK_U16:
        return pv_int(((const uint16_t *)list->packed)[i]);
    case PRPL_PACK_I32:
        return pv_int(((const int32_t *)list->packed)[i]);
    case PRPL_PACK_U32:
        return pv_int(((const uint32_t *)list->packed)[i]);
    case PRPL_PACK_F32:
        return pv_float(((const float *)list->packed)[i]);
    case PRPL_PACK_BOOL:
        return pv_bool(((const uint8_t *)list->packed)[i] != 0);
    default:
        return pv_null();
    }
}
#endif

PRPL_INLINE bool pv_list_wide(const prpl_vlist_t *list) {
#if defined(PRPL_EMBEDDED_NO_STD)
    (void)list;
    return true;
#else
    return !list->packing;
#endif
}

PRPL_INLINE prpl_val_t pv_at(const prpl_vlist_t *list, int64_t i) {
#if !defined(PRPL_EMBEDDED_NO_STD)
    if (list->packing)
        return pv_packed_at(list, i);
    if (list->str_pool)
        return pv_str_pool_at(list, i);
    if (list->cols)
        return pv_col_list_at(list, i);
#endif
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
#ifndef PRPL_EMBEDDED_NO_STD
        prpl_mark_bytes -= spare->capacity;
#endif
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
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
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
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return pv_null();
    }
    prpl_int_buffer *data = prpl_rt_alloc_raw(sizeof(*data) + count * sizeof(int64_t));
    data->len = data->capacity = (int64_t)count;
    for (int64_t i = 0; i < data->len; ++i)
        data->values[i] = start + i;
    prpl_vlist_t *list = pv_list_alloc(0);
    list->integers = data;
    list->len = data->len;
    list->cap = data->capacity;
    list->shared = false;
    return (prpl_val_t){.tag = PV_LIST, .as.list = list};
}

PRPL_INLINE prpl_val_t pv_share(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list && !v.as.list->shared)
        v.as.list->shared = true;
    if (v.tag == PV_REC && v.as.rec) {
        if (!v.as.rec->shared)
            v.as.rec->shared = true;
        if (v.as.rec->map && !v.as.rec->map->shared)
            v.as.rec->map->shared = true;
    }
    return v;
}

#ifdef PRPL_RESIZABLE_OWNER
/* The unique list occupied the very end of this page. Reuse its first bytes
 * for the owner and return the rest to the bump allocator. A refused charge
 * or failed allocation leaves both the list and the old page intact. */
static bool pv_move_tail(prpl_tree_pg_t *page, prpl_vlist_t *list, size_t old, size_t next) {
    size_t handle = (sizeof(prpl_owner) + 15u) & ~(size_t)15u;
    if (list->indexed || next < PRPL_TREE_PAGE_BYTES || old < handle)
        return false;
    size_t reclaimed = old - handle;
    prpl_charge_raw(next - reclaimed);
    prpl_owner fresh = {0};
    void *data = prpl_owner_resize(&fresh, next);
    if (!data) {
        pv_mem_release((int64_t)(next - reclaimed));
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        return false;
    }
    memcpy(data, list->items, (size_t)list->len * sizeof(*list->items));
    if (g_prpl_spill_forbid)
        prpl_volatile_zero_rt(list->items, old);
    prpl_owner *owner = (prpl_owner *)(void *)list->items;
    memset(owner, 0, sizeof(*owner));
    owner->next = prpl_owners;
    owner->mapped = fresh.mapped;
    owner->growing = true;
    owner->bytes = data;
    owner->capacity = next;
    prpl_owners = owner;
    prpl_owned_bytes += (int64_t)next;
    page->used -= reclaimed;
    ASAN_POISON_MEMORY_REGION(page->data + page->used, reclaimed);
    prpl_slots_drop(reclaimed);
    prpl_slots_take(next);
    list->buffer = owner;
    list->items = data;
    return true;
}
#endif

// Consecutive builder appends can extend the last allocation in the current page.
// A saved slice forces copy-on-write before reaching this point.
static bool pv_list_extend(prpl_vlist_t *list, int64_t capacity) {
#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_tree_pg_t *page = g_prpl_tree_head;
    if (!page || !list->items || list->shared)
        return false;
    size_t old = ((size_t)list->cap * sizeof(prpl_val_t) + 15u) & ~(size_t)15u;
    size_t next = ((size_t)capacity * sizeof(prpl_val_t) + 15u) & ~(size_t)15u;
    if ((uint8_t *)list->items + old != page->data + page->used)
        return false;
    if (next - old > page->cap - page->used) {
#ifdef PRPL_RESIZABLE_OWNER
        if (pv_move_tail(page, list, old, next)) {
            list->cap = capacity;
            return true;
        }
#endif
        return false;
    }
    if (next != old) {
        prpl_charge_raw(next - old);
        ASAN_UNPOISON_MEMORY_REGION(page->data + page->used, next - old);
        page->used += next - old;
        prpl_slots_take(next - old);
    }
    list->cap = capacity;
    return true;
#else
    (void)list;
    (void)capacity;
    return false;
#endif
}

static void pv_list_materialize_items(prpl_vlist_t *l);

static bool pv_list_has_compact_storage(const prpl_vlist_t *l) {
    return (pv_list_wide(l) && l->integers) || l->numbers || l->packing || l->str_pool || l->cols;
}

static void pv_list_reserve(prpl_vlist_t *l, int64_t minimum) {
    if (!l->items && pv_list_has_compact_storage(l))
        pv_list_materialize_items(l);
    if (l->cap > INT64_MAX / 2) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    int64_t ncap = l->cap == 0 ? 4 : l->cap * 2;
    if (ncap < minimum)
        ncap = minimum;
    if ((uint64_t)ncap > (SIZE_MAX - 15u) / sizeof(prpl_val_t)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return;
    }
#ifdef PRPL_RESIZABLE_OWNER
    if (!l->indexed && l->buffer) {
        size_t bytes = ((size_t)ncap * sizeof(*l->items) + 15u) & ~(size_t)15u;
        void *larger = prpl_owner_grow(&l->buffer, bytes);
        if (larger) {
            l->items = larger;
            l->cap = ncap;
        }
        return;
    }
#endif
    if (pv_list_extend(l, ncap))
        return;
    prpl_val_t *next = prpl_rt_alloc_raw((size_t)ncap * sizeof(prpl_val_t));
    if (l->len > 0)
        memcpy(next, l->items, (size_t)l->len * sizeof(prpl_val_t));
    l->items = next;
    l->cap = ncap;
}

static void pv_invalidate_index(prpl_vlist_t *list) {
    if (list->indexed) {
        list->indexed = false;
        list->buffer = NULL;
    }
}

static void pv_list_materialize_items(prpl_vlist_t *l) {
    if (l->items)
        return;
    int64_t ncap = l->len > 4 ? l->len : 4;
    prpl_val_t *items = (prpl_val_t *)prpl_rt_alloc_raw((size_t)ncap * sizeof(prpl_val_t));
    for (int64_t i = 0; i < l->len; ++i)
        items[i] = pv_at(l, i);
    l->items = items;
    l->integers = NULL;
    l->numbers = NULL;
    l->marks = NULL;
    l->singles = NULL;
    l->signed_bytes = NULL;
    l->str_pool = NULL;
    l->cols = NULL;
    l->packing = 0;
    l->buffer = NULL;
    l->cap = ncap;
}

PRPL_INLINE prpl_val_t *pv_list_items(prpl_vlist_t *l) {
    if (l && !l->items)
        pv_list_materialize_items(l);
    return l ? l->items : NULL;
}

static int64_t pv_compact_next_cap(int64_t cap, int64_t minimum) {
    int64_t ncap =
        cap == 0
            ? 8
            : (cap < 1048576 ? cap * 2 : (cap <= INT64_MAX - cap / 4 ? cap + cap / 4 : INT64_MAX));
    return ncap < minimum ? minimum : ncap;
}

static bool pv_raw_extend(void *ptr, size_t old_bytes, size_t new_bytes) {
#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_tree_pg_t *page = g_prpl_tree_head;
    if (!page || !ptr)
        return false;
    size_t old = (old_bytes + 15u) & ~(size_t)15u;
    size_t next = (new_bytes + 15u) & ~(size_t)15u;
    if ((uint8_t *)ptr + old != page->data + page->used || next - old > page->cap - page->used)
        return false;
    if (next != old) {
        prpl_charge_raw(next - old);
        ASAN_UNPOISON_MEMORY_REGION(page->data + page->used, next - old);
        page->used += next - old;
        prpl_slots_take(next - old);
    }
    return true;
#else
    (void)ptr;
    (void)old_bytes;
    (void)new_bytes;
    return false;
#endif
}

#ifdef PRPL_RESIZABLE_OWNER
static bool pv_can_owner_grow(const prpl_vlist_t *l, size_t bytes) {
    return !l->indexed && !l->shared && bytes >= PRPL_TREE_PAGE_BYTES;
}
#endif

static void pv_int_list_grow(prpl_vlist_t *l, int64_t minimum) {
    int64_t ncap = pv_compact_next_cap(l->cap, minimum);
    size_t bytes = 0;
    if (!pv_checked_list_bytes(ncap, sizeof(prpl_int_buffer), sizeof(int64_t), &bytes))
        return;
    if (l->integers && !l->buffer && !l->shared &&
        pv_raw_extend(l->integers, sizeof(prpl_int_buffer) + (size_t)l->cap * sizeof(int64_t),
                      bytes)) {
        l->integers->capacity = ncap;
        l->cap = ncap;
        return;
    }
#ifdef PRPL_RESIZABLE_OWNER
    if (pv_can_owner_grow(l, bytes)) {
        bool had_owner = l->buffer != NULL;
        void *mem = prpl_owner_grow(&l->buffer, bytes);
        if (mem) {
            prpl_int_buffer *buf = (prpl_int_buffer *)mem;
            if (!had_owner) {
                buf->len = l->len;
                if (l->integers && l->len > 0)
                    memcpy(buf->values, l->integers->values, (size_t)l->len * sizeof(int64_t));
            }
            buf->capacity = ncap;
            l->integers = buf;
            l->cap = ncap;
            return;
        }
    }
#endif
    prpl_int_buffer *next = (prpl_int_buffer *)prpl_rt_alloc_raw(bytes);
    next->len = l->len;
    next->capacity = ncap;
    if (l->integers && l->len > 0)
        memcpy(next->values, l->integers->values, (size_t)l->len * sizeof(int64_t));
    l->integers = next;
    l->cap = ncap;
}

static void pv_float_list_grow(prpl_vlist_t *l, int64_t minimum) {
    int64_t ncap = pv_compact_next_cap(l->cap, minimum);
    size_t bytes = 0;
    if (!pv_checked_list_bytes(ncap, 0u, sizeof(double), &bytes))
        return;
    if (l->numbers && !l->buffer && !l->shared &&
        pv_raw_extend(l->numbers, (size_t)l->cap * sizeof(double), bytes)) {
        l->cap = ncap;
        return;
    }
#ifdef PRPL_RESIZABLE_OWNER
    if (pv_can_owner_grow(l, bytes)) {
        bool had_owner = l->buffer != NULL;
        void *mem = prpl_owner_grow(&l->buffer, bytes);
        if (mem) {
            if (!had_owner && l->numbers && l->len > 0)
                memcpy(mem, l->numbers, (size_t)l->len * sizeof(double));
            l->numbers = (double *)mem;
            l->cap = ncap;
            return;
        }
    }
#endif
    double *next = (double *)prpl_rt_alloc_raw(bytes);
    if (l->numbers && l->len > 0)
        memcpy(next, l->numbers, (size_t)l->len * sizeof(double));
    l->numbers = next;
    l->cap = ncap;
}

static bool pv_list_is_compact_eligible(const prpl_vlist_t *l) {
#if defined(PRPL_FIXED_SLAB) || defined(__wasm__)
    (void)l;
    return false;
#else
    return !l->items && !l->indexed && !l->marks && !l->singles && !l->signed_bytes;
#endif
}

#if !defined(PRPL_EMBEDDED_NO_STD)
static bool pv_list_push_specialized(prpl_vlist_t *l, prpl_val_t item) {
    if (l->packing)
        return pv_packed_list_push(l, item);
    if (l->str_pool)
        return pv_str_pool_push(l, item);
    if (l->cols)
        return pv_col_list_push(l, item);
    if (l->len != 0 || l->integers || l->numbers)
        return false;
    if (item.tag == PV_INT) {
        uint8_t pk = pv_pack_kind_for_int(item.as.i);
        if (pk == PRPL_WIDE)
            return false;
        l->packing = pk;
        return pv_packed_list_push(l, item);
    }
    if (item.tag == PV_BOOL) {
        l->packing = PRPL_PACK_BOOL;
        return pv_packed_list_push(l, item);
    }
    if (item.tag == PV_TEXT && item.origin == PRPL_PLAIN_TEXT)
        return pv_str_pool_push(l, item);
    return false;
}
#endif

static bool pv_list_push_numeric(prpl_vlist_t *l, prpl_val_t item) {
    if (item.tag == PV_INT && !l->numbers) {
        if (!l->integers || l->len >= l->cap)
            pv_int_list_grow(l, l->len + 1);
        l->integers->values[l->len++] = item.as.i;
        l->integers->len = l->len;
        return true;
    }
    if (item.tag == PV_FLOAT && !l->integers) {
        if (!l->numbers || l->len >= l->cap)
            pv_float_list_grow(l, l->len + 1);
        l->numbers[l->len++] = item.as.f;
        return true;
    }
    if (l->integers || l->numbers)
        pv_list_materialize_items(l);
    return false;
}

static bool pv_list_push_compact(prpl_vlist_t *l, prpl_val_t item) {
    if (!pv_list_is_compact_eligible(l))
        return false;
#if !defined(PRPL_EMBEDDED_NO_STD)
    if (pv_list_push_specialized(l, item))
        return true;
    if (l->items)
        return false;
#endif
    return pv_list_push_numeric(l, item);
}

static void pv_list_push_boxed(prpl_vlist_t *l, prpl_val_t item) {
#if !defined(PRPL_EMBEDDED_NO_STD)
    if (l->len == 8 && item.tag == PV_REC && pv_col_try_promote(l, item))
        return;
#endif
    if (l->len >= l->cap)
        pv_list_reserve(l, l->len + 1);
    l->items[l->len++] = item;
}

PRPL_INLINE void pv_list_push_mut(prpl_vlist_t *l, prpl_val_t item) {
    if (pv_list_wide(l) && l->integers && item.tag == PV_INT && l->len < l->cap) {
        l->integers->values[l->len++] = item.as.i;
        l->integers->len = l->len;
        return;
    }
    if (l->numbers && item.tag == PV_FLOAT && l->len < l->cap) {
        l->numbers[l->len++] = item.as.f;
        return;
    }
    pv_share(item);
    pv_invalidate_index(l);
    if (l->items) {
        pv_list_push_boxed(l, item);
        return;
    }
    if (pv_list_push_compact(l, item))
        return;
    if (l->len > 0)
        pv_list_materialize_items(l);
    if (l->len >= l->cap)
        pv_list_reserve(l, l->len + 1);
    l->items[l->len++] = item;
}

static void pv_list_spread_mut(prpl_vlist_t *l, prpl_val_t src) {
    if (src.tag != PV_LIST || !src.as.list || !src.as.list->len)
        return;
    const prpl_vlist_t *source = src.as.list;
    int64_t count = source->len;
    pv_invalidate_index(l);
    if (count > INT64_MAX - l->len) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    if (source->items) {
        if (!l->items)
            pv_list_materialize_items(l);
        if (l->len + count > l->cap)
            pv_list_reserve(l, l->len + count);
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
        size_t stride = pv_rec_stride(cap);
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / stride)) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, g_prpl_allocation_line);
            return r;
        }
        r->entries = (prpl_kv_t *)prpl_rt_alloc((size_t)cap * stride);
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
    if (r->map) {
        pv_map_write(r, key, strlen(key), val);
        return;
    }
    int64_t existing = pv_rec_position(r, key);
    if (existing >= 0) {
        r->entries[existing].val = val;
        return;
    }
    if (r->len >= r->cap) {
        if (r->cap > INT64_MAX / 2) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, g_prpl_allocation_line);
            return;
        }
        int64_t ncap = r->cap == 0 ? 4 : r->cap * 2;
        size_t stride = pv_rec_stride(ncap);
        if ((uint64_t)ncap > (uint64_t)(SIZE_MAX / stride)) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, g_prpl_allocation_line);
            return;
        }
        prpl_vrec_t prior = *r;
        r->entries = (prpl_kv_t *)prpl_rt_alloc((size_t)ncap * stride);
        r->cap = ncap;
        pv_rec_copy_entries(r, &prior);
    }
    r->entries[r->len].key = literal ? key : prpl_rt_strdup(key);
    r->entries[r->len].val = val;
    pv_rec_index_append(r, (size_t)r->len);
    r->len++;
}

static void pv_rec_set_mut(prpl_vrec_t *r, const char *key, prpl_val_t val) {
    pv_rec_write(r, key, val, false);
}

// JSON object keys may contain zero bytes. In that case reuse the ordered
// map layout with explicit key lengths, keeping ordinary records compact.
static void pv_rec_set_mut_n(prpl_vrec_t *r, const char *key, size_t n, prpl_val_t val) {
    if (!r->map && !prpl_memchr_simd((const uint8_t *)key, n, 0)) {
        pv_rec_set_mut(r, key, val);
        return;
    }
    if (!r->map) {
        prpl_vrec_t old = *r;
        r->len = r->cap = 0;
        r->entries = NULL;
        r->map = prpl_rt_alloc(sizeof(*r->map));
        if (!pv_map_reserve(r, old.len + 1))
            return;
        for (int64_t i = 0; i < old.len; ++i)
            pv_map_write(r, old.entries[i].key, strlen(old.entries[i].key), old.entries[i].val);
    }
    pv_share(val);
    pv_map_write(r, key, n, val);
}

static void pv_rec_spread_mut(prpl_vrec_t *r, prpl_val_t src) {
    if (src.tag != PV_REC || !src.as.rec || !src.as.rec->len)
        return;
    const prpl_vrec_t *s = src.as.rec;
    if (r->len == 0 && !r->map && !s->map) {
        prpl_vrec_t *copy = pv_rec_alloc(s->len + 4);
        r->entries = copy->entries;
        r->cap = copy->cap;
        r->len = s->len;
        pv_rec_copy_entries(r, s);
        for (int64_t i = 0; i < r->len; ++i)
            pv_share(r->entries[i].val);
        return;
    }
    for (int64_t i = 0; i < s->len; ++i)
        pv_rec_set_mut_n(r, s->entries[i].key, pv_map_key_size(s, (size_t)i), s->entries[i].val);
}

// Receiving defaults must never change the source record.
static prpl_vrec_t *pv_record_binding(const prpl_vrec_t *src) {
    prpl_vrec_t *volatile copy = pv_rec_alloc(src->len);
    copy->len = src->len;
    pv_rec_copy_entries(copy, src);
    return copy;
}

PRPL_INLINE prpl_val_t pv_bind_rec_for_defaults(prpl_val_t v) {
    if (v.tag == PV_REC && v.as.rec && !v.as.rec->map)
        v.as.rec = pv_record_binding(v.as.rec);
    return pv_share(v);
}

// Keep numbers in registers. Lists and records detach on the first write through a shared binding.
PRPL_INLINE prpl_val_t pv_bind(prpl_val_t v) { return pv_share(v); }

#if !defined(PRPL_EMBEDDED_NO_STD)
static prpl_vlist_t *pv_clone_compact_list(const prpl_vlist_t *src);
#else
static prpl_vlist_t *pv_clone_compact_list(const prpl_vlist_t *src) {
    (void)src;
    return NULL;
}
#endif
static prpl_vrec_t *pv_rec_shallow_clone(const prpl_vrec_t *src);

static prpl_val_t pv_clone(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list) {
        const prpl_vlist_t *src = v.as.list;
        prpl_val_t out = {.tag = PV_LIST, .array_rank = v.array_rank};
        prpl_vlist_t *compact = pv_clone_compact_list(src);
        if (compact) {
            out.as.list = compact;
            return out;
        }
        prpl_vlist_t *nl = pv_list_alloc(src->len > 0 ? src->len : 4);
        for (int64_t i = 0; i < src->len; ++i)
            nl->items[i] = pv_share(pv_clone(pv_at(src, i)));
        nl->len = src->len;
        out.as.list = nl;
        return out;
    }
    if (v.tag == PV_REC && v.as.rec) {
        prpl_vrec_t *nr = pv_rec_alloc(v.as.rec->len > 0 ? v.as.rec->len : 4);
        nr->wire_type = v.as.rec->wire_type;
        for (int64_t i = 0; i < v.as.rec->len; ++i)
            pv_rec_set_mut_n(nr, v.as.rec->entries[i].key, pv_map_key_size(v.as.rec, (size_t)i),
                             pv_clone(v.as.rec->entries[i].val));
        return (prpl_val_t){.tag = PV_REC, .as.rec = nr};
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
        volatile double first = qv * (double)la[i], second = qv * (double)lb[i];
        sx += first;
        sy += second;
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
    if (tier >= PV_VNNI && n >= 64) {
        pv_signed_pair_vnni(query, left, right, n, &x->as.i, &y->as.i);
        return true;
    }
    if (tier >= PV_AVX512) {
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
    if (pv_list_wide(src) && src->integers) {
        for (int64_t i = 0; i < src->len; ++i) {
            int64_t v = src->integers->values[i];
            if (v < INT8_MIN || v > INT8_MAX)
                return false;
        }
        return src->len > 0;
    }
    for (int64_t i = 0; i < src->len; ++i) {
        prpl_val_t item = pv_at(src, i);
        if (item.tag != PV_INT || item.as.i < INT8_MIN || item.as.i > INT8_MAX)
            return false;
    }
    return src->len > 0;
}

static void pv_narrow_packed_bytes(prpl_vlist_t *list) {
    int64_t len = list->len;
    if (list->packing == PRPL_PACK_I8 && list->packed && !list->buffer) {
        int8_t *bytes = (int8_t *)list->packed;
        *list = (prpl_vlist_t){.signed_bytes = bytes, .len = len, .shared = true};
        return;
    }
    int8_t *bytes = (int8_t *)prpl_rt_alloc_raw((size_t)len);
    if (!bytes)
        return;
    for (int64_t i = 0; i < len; ++i)
        bytes[i] = (int8_t)pv_at(list, i).as.i;
    *list = (prpl_vlist_t){.signed_bytes = bytes, .len = len, .shared = true};
}

static void pv_finish_comprehension(prpl_val_t result) {
    if (result.tag != PV_LIST || !result.as.list)
        return;
    prpl_vlist_t *list = result.as.list;
    if (list->shared || !pv_fits_bytes(list))
        return;
    if (list->items) {
        int8_t *bytes = (int8_t *)list->items;
        for (int64_t i = 0; i < list->len; ++i)
            bytes[i] = (int8_t)list->items[i].as.i;
        *list = (prpl_vlist_t){.signed_bytes = bytes, .len = list->len, .shared = true};
    } else if (pv_list_wide(list) && list->integers && !list->buffer) {
        int8_t *bytes = (int8_t *)list->integers;
        for (int64_t i = 0; i < list->len; ++i)
            bytes[i] = (int8_t)list->integers->values[i];
        *list = (prpl_vlist_t){.signed_bytes = bytes, .len = list->len, .shared = true};
    } else if ((list->packing && list->packed) || list->buffer) {
        pv_narrow_packed_bytes(list);
    }
}
