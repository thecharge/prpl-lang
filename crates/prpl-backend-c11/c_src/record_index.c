// Keep fields in declaration order. Wide records store a sorted permutation
// after the entries in the same allocation. Readers never mutate a shared record.
enum { PRPL_RECORD_INDEX_MIN = 16 };

static size_t pv_rec_stride(int64_t cap) {
    return sizeof(prpl_kv_t) + (cap >= PRPL_RECORD_INDEX_MIN ? sizeof(size_t) : 0u);
}

static size_t *pv_rec_order(const prpl_vrec_t *r) { return (size_t *)(r->entries + r->cap); }

static size_t pv_rec_lower_bound(const prpl_vrec_t *r, const char *key, size_t count) {
    const size_t *order = pv_rec_order(r);
    size_t lo = 0;
    while (lo < count) {
        size_t mid = lo + (count - lo) / 2;
        if (strcmp(r->entries[order[mid]].key, key) < 0)
            lo = mid + 1;
        else
            count = mid;
    }
    return lo;
}

static int64_t pv_rec_position(const prpl_vrec_t *r, const char *key) {
    if (!r || !key)
        return -1;
    if (r->map)
        return pv_map_position(r, key, strlen(key));
    if (r->cap >= PRPL_RECORD_INDEX_MIN) {
        size_t at = pv_rec_lower_bound(r, key, (size_t)r->len);
        if (at == (size_t)r->len)
            return -1;
        size_t index = pv_rec_order(r)[at];
        return !strcmp(r->entries[index].key, key) ? (int64_t)index : -1;
    }
    for (int64_t i = 0; i < r->len; ++i) {
        const char *candidate = r->entries[i].key;
        if (candidate == key || (*candidate == *key && !strcmp(candidate, key)))
            return i;
    }
    return -1;
}

static void pv_rec_index_append(prpl_vrec_t *r, size_t index) {
    if (r->cap < PRPL_RECORD_INDEX_MIN)
        return;
    size_t *order = pv_rec_order(r);
    size_t at = pv_rec_lower_bound(r, r->entries[index].key, index);
    if (at < index)
        memmove(order + at + 1, order + at, (index - at) * sizeof(*order));
    order[at] = index;
}

static void pv_rec_reindex(prpl_vrec_t *r) {
    if (r->cap >= PRPL_RECORD_INDEX_MIN)
        for (size_t i = 0; i < (size_t)r->len; ++i)
            pv_rec_index_append(r, i);
}

static void pv_rec_copy_entries(prpl_vrec_t *dst, const prpl_vrec_t *src) {
    if (!src->len)
        return;
    size_t count = (size_t)src->len;
    memcpy(dst->entries, src->entries, count * sizeof(prpl_kv_t));
    if (!src->map && dst->cap >= PRPL_RECORD_INDEX_MIN && src->cap >= PRPL_RECORD_INDEX_MIN)
        memcpy(pv_rec_order(dst), pv_rec_order(src), count * sizeof(size_t));
    else
        pv_rec_reindex(dst);
}
