// Stage 7 compact storage: adaptive range-sized integers/bools (R17),
// packed text pools (R23), and columnar declared record lists (R22).

static prpl_vlist_t *pv_clone_compact_list(const prpl_vlist_t *src) {
    if (src->len <= 0)
        return NULL;
    if (src->packing && src->packed) {
        size_t w = (size_t)pv_packed_width(src->packing);
        void *buf = prpl_rt_alloc_raw(((size_t)src->len * w + 15u) & ~(size_t)15u);
        if (!buf)
            return NULL;
        memcpy(buf, src->packed, (size_t)src->len * w);
        prpl_vlist_t *nl = pv_list_alloc(0);
        nl->packing = src->packing;
        nl->packed = buf;
        nl->len = nl->cap = src->len;
        return nl;
    }
    if (src->signed_bytes) {
        int8_t *buf = (int8_t *)prpl_rt_alloc_raw(((size_t)src->len + 15u) & ~(size_t)15u);
        if (!buf)
            return NULL;
        memcpy(buf, src->signed_bytes, (size_t)src->len);
        prpl_vlist_t *nl = pv_list_alloc(0);
        nl->signed_bytes = buf;
        nl->len = nl->cap = src->len;
        return nl;
    }
    if (pv_list_wide(src) && src->integers) {
        size_t bytes =
            ((sizeof(prpl_int_buffer) + (size_t)src->len * sizeof(int64_t)) + 15u) & ~(size_t)15u;
        prpl_int_buffer *buf = (prpl_int_buffer *)prpl_rt_alloc_raw(bytes);
        if (!buf)
            return NULL;
        buf->len = buf->capacity = src->len;
        memcpy(buf->values, src->integers->values, (size_t)src->len * sizeof(int64_t));
        prpl_vlist_t *nl = pv_list_alloc(0);
        nl->integers = buf;
        nl->len = nl->cap = src->len;
        return nl;
    }
    if (src->numbers) {
        double *buf = (double *)prpl_rt_alloc_raw((size_t)src->len * sizeof(double));
        if (!buf)
            return NULL;
        memcpy(buf, src->numbers, (size_t)src->len * sizeof(double));
        prpl_vlist_t *nl = pv_list_alloc(0);
        nl->numbers = buf;
        nl->len = nl->cap = src->len;
        return nl;
    }
    return NULL;
}

#if !defined(PRPL_EMBEDDED_NO_STD)
struct prpl_str_pool {
    char *buf;
    uint32_t *offsets;
    prpl_owner *buf_owner;
    prpl_owner *off_owner;
    int64_t byte_len;
    int64_t byte_cap;
};

struct prpl_col_list {
    const char *wire_type;
    int nfields;
    const char **names;
    uint8_t *packings;
    void **data;
    prpl_owner **owners;
};
#endif

static void *pv_compact_buf_grow(prpl_owner **owner_slot, void *old_ptr, size_t old_bytes,
                                 size_t new_bytes) {
    size_t aligned = (new_bytes + 15u) & ~(size_t)15u;
    if (old_ptr && !*owner_slot && pv_raw_extend(old_ptr, old_bytes, aligned))
        return old_ptr;
#ifdef PRPL_RESIZABLE_OWNER
    if (aligned >= PRPL_TREE_PAGE_BYTES) {
        bool had = *owner_slot != NULL;
        void *mem;
        if (had) {
            mem = prpl_owner_grow(owner_slot, aligned);
        } else {
            prpl_owner *owner = (prpl_owner *)prpl_rt_alloc(sizeof(prpl_owner));
            mem = prpl_owner_resize(owner, aligned);
            if (mem) {
                owner->next = prpl_owners;
                owner->growing = true;
                owner->bytes = mem;
                owner->capacity = aligned;
                prpl_owners = owner;
                prpl_owned_bytes += (int64_t)aligned;
                prpl_charge_raw(aligned);
                prpl_slots_take(aligned);
                *owner_slot = owner;
            }
        }
        if (mem) {
            if (!had && old_ptr && old_bytes > 0)
                memcpy(mem, old_ptr, old_bytes);
            return mem;
        }
    }
#else
    (void)owner_slot;
#endif
    void *next = prpl_rt_alloc_raw(aligned);
    if (old_ptr && old_bytes > 0)
        memcpy(next, old_ptr, old_bytes);
    return next;
}

static uint8_t pv_pack_kind_for_int(int64_t x) {
    if (x >= 0 && x <= 255)
        return PRPL_PACK_U8;
    if (x >= -128 && x <= 127)
        return PRPL_PACK_I8;
    if (x >= 0 && x <= 65535)
        return PRPL_PACK_U16;
    if (x >= -32768 && x <= 32767)
        return PRPL_PACK_I16;
    if (x >= 0 && x <= UINT32_MAX)
        return PRPL_PACK_U32;
    if (x >= INT32_MIN && x <= INT32_MAX)
        return PRPL_PACK_I32;
    return PRPL_WIDE;
}

static bool pv_pack_fits(uint8_t kind, int64_t x) {
    switch (kind) {
    case PRPL_PACK_U8:
        return x >= 0 && x <= 255;
    case PRPL_PACK_I8:
        return x >= -128 && x <= 127;
    case PRPL_PACK_U16:
        return x >= 0 && x <= 65535;
    case PRPL_PACK_I16:
        return x >= -32768 && x <= 32767;
    case PRPL_PACK_U32:
        return x >= 0 && x <= UINT32_MAX;
    case PRPL_PACK_I32:
        return x >= INT32_MIN && x <= INT32_MAX;
    default:
        return kind == PRPL_WIDE;
    }
}

static uint8_t pv_pack_range_kind(int64_t lo, int64_t hi) {
    if (lo >= 0) {
        if (hi <= 255)
            return PRPL_PACK_U8;
        if (hi <= 65535)
            return PRPL_PACK_U16;
        return hi <= (int64_t)UINT32_MAX ? PRPL_PACK_U32 : PRPL_WIDE;
    }
    if (lo >= -128 && hi <= 127)
        return PRPL_PACK_I8;
    if (lo >= -32768 && hi <= 32767)
        return PRPL_PACK_I16;
    return (lo >= INT32_MIN && hi <= INT32_MAX) ? PRPL_PACK_I32 : PRPL_WIDE;
}

static uint8_t pv_pack_widen_kind(uint8_t cur, int64_t x) {
    static const int64_t lo_tbl[] = {INT64_MIN, -128, 0, -32768, 0, INT32_MIN, 0};
    static const int64_t hi_tbl[] = {INT64_MAX, 127, 255, 32767, 65535, INT32_MAX, UINT32_MAX};
    if (pv_pack_fits(cur, x))
        return cur;
    int64_t lo = cur < 7 ? lo_tbl[cur] : INT64_MIN;
    int64_t hi = cur < 7 ? hi_tbl[cur] : INT64_MAX;
    return pv_pack_range_kind(x < lo ? x : lo, x > hi ? x : hi);
}

static void pv_pack_write_slot(void *buf, uint8_t kind, int64_t i, int64_t x) {
    switch (kind) {
    case PRPL_PACK_I8:
        ((int8_t *)buf)[i] = (int8_t)x;
        break;
    case PRPL_PACK_U8:
    case PRPL_PACK_BOOL:
        ((uint8_t *)buf)[i] = (uint8_t)x;
        break;
    case PRPL_PACK_I16:
        ((int16_t *)buf)[i] = (int16_t)x;
        break;
    case PRPL_PACK_U16:
        ((uint16_t *)buf)[i] = (uint16_t)x;
        break;
    case PRPL_PACK_I32:
        ((int32_t *)buf)[i] = (int32_t)x;
        break;
    case PRPL_PACK_U32:
        ((uint32_t *)buf)[i] = (uint32_t)x;
        break;
    default:
        ((int64_t *)buf)[i] = x;
        break;
    }
}

static int64_t pv_pack_read_int(const void *buf, uint8_t kind, int64_t i) {
    switch (kind) {
    case PRPL_PACK_I8:
        return ((const int8_t *)buf)[i];
    case PRPL_PACK_U8:
    case PRPL_PACK_BOOL:
        return ((const uint8_t *)buf)[i];
    case PRPL_PACK_I16:
        return ((const int16_t *)buf)[i];
    case PRPL_PACK_U16:
        return ((const uint16_t *)buf)[i];
    case PRPL_PACK_I32:
        return ((const int32_t *)buf)[i];
    case PRPL_PACK_U32:
        return ((const uint32_t *)buf)[i];
    default:
        return ((const int64_t *)buf)[i];
    }
}

static void pv_packed_list_grow(prpl_vlist_t *l, int64_t minimum) {
    int64_t ncap = pv_compact_next_cap(l->cap, minimum);
    size_t w = (size_t)pv_packed_width(l->packing);
    size_t old_bytes = (size_t)l->cap * w;
    size_t new_bytes = (size_t)ncap * w;
    prpl_owner *owner = (!l->indexed && !l->shared) ? l->buffer : NULL;
    void *next = pv_compact_buf_grow(&owner, l->packed, old_bytes, new_bytes);
    if (!l->indexed && !l->shared)
        l->buffer = owner;
    l->packed = next;
    l->cap = ncap;
}

static void pv_packed_list_widen(prpl_vlist_t *l, uint8_t target) {
    int64_t n = l->len;
    int64_t ncap = l->cap > n ? l->cap : (n > 8 ? n : 8);
    if (target == PRPL_WIDE) {
        size_t bytes =
            ((sizeof(prpl_int_buffer) + (size_t)ncap * sizeof(int64_t)) + 15u) & ~(size_t)15u;
        prpl_int_buffer *buf = (prpl_int_buffer *)prpl_rt_alloc_raw(bytes);
        buf->len = n;
        buf->capacity = ncap;
        for (int64_t i = 0; i < n; ++i)
            buf->values[i] = pv_pack_read_int(l->packed, l->packing, i);
        l->packing = PRPL_WIDE;
        l->integers = buf;
        l->buffer = NULL;
        l->cap = ncap;
        return;
    }
    size_t w = (size_t)pv_packed_width(target);
    void *next = prpl_rt_alloc_raw(((size_t)ncap * w + 15u) & ~(size_t)15u);
    for (int64_t i = 0; i < n; ++i)
        pv_pack_write_slot(next, target, i, pv_pack_read_int(l->packed, l->packing, i));
    l->packing = target;
    l->packed = next;
    l->buffer = NULL;
    l->cap = ncap;
}

static bool pv_packed_list_push(prpl_vlist_t *l, prpl_val_t item) {
    if (l->packing == PRPL_PACK_BOOL) {
        if (item.tag != PV_BOOL) {
            pv_list_materialize_items(l);
            return false;
        }
        if (l->len >= l->cap)
            pv_packed_list_grow(l, l->len + 1);
        ((uint8_t *)l->packed)[l->len++] = item.as.b ? 1u : 0u;
        return true;
    }
    if (item.tag != PV_INT) {
        pv_list_materialize_items(l);
        return false;
    }
    if (!pv_pack_fits(l->packing, item.as.i)) {
        uint8_t next = pv_pack_widen_kind(l->packing, item.as.i);
        pv_packed_list_widen(l, next);
        if (l->packing == PRPL_WIDE) {
            if (l->len >= l->cap)
                pv_int_list_grow(l, l->len + 1);
            l->integers->values[l->len++] = item.as.i;
            l->integers->len = l->len;
            return true;
        }
    }
    if (l->len >= l->cap)
        pv_packed_list_grow(l, l->len + 1);
    pv_pack_write_slot(l->packed, l->packing, l->len++, item.as.i);
    return true;
}

#if !defined(PRPL_EMBEDDED_NO_STD)
static bool pv_packed_list_set(prpl_vlist_t *l, int64_t at, prpl_val_t val) {
    if (l->packing == PRPL_PACK_BOOL && val.tag == PV_BOOL) {
        ((uint8_t *)l->packed)[at] = val.as.b ? 1u : 0u;
        return true;
    }
    if (l->packing != PRPL_PACK_BOOL && val.tag == PV_INT) {
        if (!pv_pack_fits(l->packing, val.as.i)) {
            uint8_t next = pv_pack_widen_kind(l->packing, val.as.i);
            pv_packed_list_widen(l, next);
            if (l->packing == PRPL_WIDE) {
                l->integers->values[at] = val.as.i;
                return true;
            }
        }
        pv_pack_write_slot(l->packed, l->packing, at, val.as.i);
        return true;
    }
    return false;
}

// --- Compact packed text pool (R23) ---

static prpl_val_t pv_str_pool_at(const prpl_vlist_t *l, int64_t i) {
    const prpl_str_pool_t *p = l->str_pool;
    uint32_t start = p->offsets[i];
    uint32_t end = p->offsets[i + 1];
    return pv_text_n(p->buf + start, (size_t)(end - start - 1u));
}

#if defined(__GNUC__) && !defined(__clang__)
__attribute__((noipa))
#endif
static bool
pv_str_pool_push(prpl_vlist_t *l, prpl_val_t item) {
    if (item.tag != PV_TEXT || item.origin != PRPL_PLAIN_TEXT || !item.as.s) {
        pv_list_materialize_items(l);
        return false;
    }
    const char *src = item.as.s;
    size_t n = pv_text_bytes(item);
    prpl_str_pool_t *p = l->str_pool;
    if (!p) {
        p = (prpl_str_pool_t *)prpl_rt_alloc(sizeof(prpl_str_pool_t));
        p->byte_cap = n + 1u > 64u ? (int64_t)(n + 1u) : 64;
        p->buf = (char *)prpl_rt_alloc_raw((size_t)p->byte_cap);
        l->cap = 8;
        p->offsets = (uint32_t *)prpl_rt_alloc_raw((size_t)(l->cap + 1) * sizeof(uint32_t));
        p->offsets[0] = 0;
        l->str_pool = p;
    }
    if ((uint64_t)p->byte_len + n + 1u > (uint64_t)UINT32_MAX) {
        pv_list_materialize_items(l);
        return false;
    }
    if (l->len + 1 > l->cap) {
        int64_t ncap = pv_compact_next_cap(l->cap, l->len + 1);
        p->offsets = (uint32_t *)pv_compact_buf_grow(&p->off_owner, p->offsets,
                                                     (size_t)(l->cap + 1) * sizeof(uint32_t),
                                                     (size_t)(ncap + 1) * sizeof(uint32_t));
        l->cap = ncap;
    }
    int64_t needed = p->byte_len + (int64_t)n + 1;
    if (needed > p->byte_cap) {
        int64_t nbcap = pv_compact_next_cap(p->byte_cap, needed);
        p->buf =
            (char *)pv_compact_buf_grow(&p->buf_owner, p->buf, (size_t)p->byte_cap, (size_t)nbcap);
        p->byte_cap = nbcap;
    }
    if (n > 0)
        memcpy(p->buf + p->byte_len, src, n);
    p->buf[p->byte_len + (int64_t)n] = '\0';
    p->byte_len = needed;
    p->offsets[l->len + 1] = (uint32_t)p->byte_len;
    l->len++;
    return true;
}

// --- Columnar declared record lists (R22) ---

static bool pv_col_list_field_at(const prpl_vlist_t *l, int64_t i, const char *field,
                                 prpl_val_t *out) {
    const prpl_col_list_t *c = l->cols;
    for (int f = 0; f < c->nfields; ++f) {
        if (c->names[f] == field || strcmp(c->names[f], field) == 0) {
            uint8_t pk = c->packings[f];
            if (pk == PRPL_PACK_F64)
                *out = pv_float(((const double *)c->data[f])[i]);
            else if (pk == PRPL_PACK_BOOL)
                *out = pv_bool(((const uint8_t *)c->data[f])[i] != 0);
            else
                *out = pv_int(pv_pack_read_int(c->data[f], pk, i));
            return true;
        }
    }
    return false;
}

static prpl_val_t pv_col_list_at(const prpl_vlist_t *l, int64_t i) {
    const prpl_col_list_t *c = l->cols;
    prpl_vrec_t *r = pv_rec_alloc(c->nfields);
    r->wire_type = c->wire_type;
    r->len = c->nfields;
    for (int f = 0; f < c->nfields; ++f) {
        r->entries[f].key = c->names[f];
        uint8_t pk = c->packings[f];
        if (pk == PRPL_PACK_F64)
            r->entries[f].val = pv_float(((const double *)c->data[f])[i]);
        else if (pk == PRPL_PACK_BOOL)
            r->entries[f].val = pv_bool(((const uint8_t *)c->data[f])[i] != 0);
        else
            r->entries[f].val = pv_int(pv_pack_read_int(c->data[f], pk, i));
    }
    return (prpl_val_t){.tag = PV_REC, .as.rec = r};
}

static bool pv_col_rec_eligible(const prpl_vrec_t *r) {
    if (!r || r->map || r->len <= 0 || r->len > 16)
        return false;
    for (int64_t f = 0; f < r->len; ++f) {
        prpl_tag_t t = r->entries[f].val.tag;
        if (t != PV_INT && t != PV_FLOAT && t != PV_BOOL)
            return false;
    }
    return true;
}

static void *pv_col_alloc_aligned32(size_t bytes) {
    /* Task 16.2: 32-byte aligned contiguous SoA columns for AVX2/AVX-512 auto-vectorization. */
    size_t padded = (bytes + 31u) & ~(size_t)31u;
    uintptr_t raw = (uintptr_t)prpl_rt_alloc_raw(padded + 32u);
    if (!raw)
        return NULL;
    return (void *)((raw + 31u) & ~(uintptr_t)31u);
}

static bool pv_col_init(prpl_vlist_t *l, const prpl_vrec_t *r) {
    if (!pv_col_rec_eligible(r))
        return false;
    int nf = (int)r->len;
    size_t sz_hdr = (sizeof(prpl_col_list_t) + 7u) & ~(size_t)7u;
    size_t sz_ptrs = (size_t)nf * sizeof(void *);
    char *mem = (char *)prpl_rt_alloc(sz_hdr + sz_ptrs * 3u + (size_t)nf);
    prpl_col_list_t *c = (prpl_col_list_t *)mem;
    c->wire_type = r->wire_type;
    c->nfields = nf;
    c->names = (const char **)(mem + sz_hdr);
    c->data = (void **)(mem + sz_hdr + sz_ptrs);
    c->owners = (prpl_owner **)(mem + sz_hdr + sz_ptrs * 2u);
    c->packings = (uint8_t *)(mem + sz_hdr + sz_ptrs * 3u);
    l->cap = 4;
    for (int f = 0; f < nf; ++f) {
        c->names[f] = r->entries[f].key;
        prpl_val_t v = r->entries[f].val;
        uint8_t pk = v.tag == PV_FLOAT
                         ? PRPL_PACK_F64
                         : (v.tag == PV_BOOL ? PRPL_PACK_BOOL : pv_pack_kind_for_int(v.as.i));
        c->packings[f] = pk;
        size_t w = (size_t)pv_packed_width(pk);
        c->data[f] = pv_col_alloc_aligned32((size_t)l->cap * w);
    }
    l->cols = c;
    return true;
}

static bool pv_col_matches(const prpl_col_list_t *c, const prpl_vrec_t *r) {
    if (!r || r->map || r->len != c->nfields)
        return false;
    for (int f = 0; f < c->nfields; ++f) {
        const char *k = r->entries[f].key;
        if (k != c->names[f] && strcmp(k, c->names[f]) != 0)
            return false;
        uint8_t pk = c->packings[f];
        prpl_tag_t t = r->entries[f].val.tag;
        if (pk == PRPL_PACK_F64 ? t != PV_FLOAT
                                : (pk == PRPL_PACK_BOOL ? t != PV_BOOL : t != PV_INT))
            return false;
    }
    return true;
}

static void pv_col_widen_field(prpl_col_list_t *c, int f, int64_t len, int64_t cap,
                               uint8_t target) {
    size_t w = (size_t)pv_packed_width(target);
    void *next = pv_col_alloc_aligned32((size_t)cap * w);
    for (int64_t i = 0; i < len; ++i)
        pv_pack_write_slot(next, target, i, pv_pack_read_int(c->data[f], c->packings[f], i));
    c->packings[f] = target;
    c->data[f] = next;
    c->owners[f] = NULL;
}

static bool pv_col_list_push(prpl_vlist_t *l, prpl_val_t item) {
    if (item.tag != PV_REC || !item.as.rec) {
        pv_list_materialize_items(l);
        return false;
    }
    const prpl_vrec_t *r = item.as.rec;
    if (!l->cols && !pv_col_init(l, r))
        return false;
    prpl_col_list_t *c = l->cols;
    if (!pv_col_matches(c, r)) {
        pv_list_materialize_items(l);
        return false;
    }
    if (l->len >= l->cap) {
        int64_t ncap = pv_compact_next_cap(l->cap, l->len + 1);
        for (int f = 0; f < c->nfields; ++f) {
            size_t w = (size_t)pv_packed_width(c->packings[f]);
            c->data[f] = pv_compact_buf_grow(&c->owners[f], c->data[f], (size_t)l->cap * w,
                                             (size_t)ncap * w);
        }
        l->cap = ncap;
    }
    for (int f = 0; f < c->nfields; ++f) {
        prpl_val_t v = r->entries[f].val;
        uint8_t pk = c->packings[f];
        if (pk == PRPL_PACK_F64) {
            ((double *)c->data[f])[l->len] = v.as.f;
        } else if (pk == PRPL_PACK_BOOL) {
            ((uint8_t *)c->data[f])[l->len] = v.as.b ? 1u : 0u;
        } else {
            if (!pv_pack_fits(pk, v.as.i)) {
                uint8_t target = pv_pack_widen_kind(pk, v.as.i);
                pv_col_widen_field(c, f, l->len, l->cap, target);
                pk = target;
            }
            pv_pack_write_slot(c->data[f], pk, l->len, v.as.i);
        }
    }
    l->len++;
    return true;
}

static bool pv_col_try_promote(prpl_vlist_t *l, prpl_val_t next) {
    if (l->cols || !l->items || l->len < 8 || next.tag != PV_REC || !next.as.rec)
        return false;
    prpl_val_t *old = l->items;
    int64_t n = l->len;
    for (int64_t i = 0; i < n; ++i) {
        if (old[i].tag != PV_REC || !pv_col_rec_eligible(old[i].as.rec))
            return false;
    }
    if (!pv_col_init(l, old[0].as.rec))
        return false;
    l->items = NULL;
    l->len = 0;
    for (int64_t i = 0; i < n; ++i) {
        if (!pv_col_list_push(l, old[i]))
            return false;
    }
    return pv_col_list_push(l, next);
}

#endif
