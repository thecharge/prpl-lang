// An ordered map stores the entries, their byte lengths and a half-full probe table
// in a single allocation. Slots hold one-based indices so zero means empty.
static uint32_t *pv_map_lengths(const prpl_vrec_t *r) { return (uint32_t *)(r->entries + r->cap); }

static uint32_t *pv_map_slots(const prpl_vrec_t *r) { return pv_map_lengths(r) + r->cap; }

static size_t pv_map_key_size(const prpl_vrec_t *r, size_t i) {
    return r->map ? pv_map_lengths(r)[i] : strlen(r->entries[i].key);
}

static uint32_t pv_map_hash(const char *key, size_t bytes) {
    uint32_t hash = UINT32_C(2166136261);
    for (size_t i = 0; i < bytes; ++i)
        hash = (hash ^ (uint8_t)key[i]) * UINT32_C(16777619);
    hash ^= hash >> 16;
    hash *= UINT32_C(0x7feb352d);
    return hash ^ (hash >> 15);
}

static size_t pv_map_slot(const prpl_vrec_t *r, const char *key, size_t bytes) {
    size_t mask = (size_t)r->cap * 2u - 1u;
    size_t at = pv_map_hash(key, bytes) & mask;
    const uint32_t *slots = pv_map_slots(r);
    while (slots[at]) {
        size_t i = slots[at] - 1u;
        if (pv_map_lengths(r)[i] == bytes && !memcmp(r->entries[i].key, key, bytes))
            break;
        at = (at + 1u) & mask;
    }
    return at;
}

static int64_t pv_map_position(const prpl_vrec_t *r, const char *key, size_t bytes) {
    if (!r->len)
        return -1;
    return (int64_t)pv_map_slots(r)[pv_map_slot(r, key, bytes)] - 1;
}

static void pv_map_reindex(prpl_vrec_t *r) {
    uint32_t *slots = pv_map_slots(r);
    memset(slots, 0, (size_t)r->cap * 2u * sizeof(*slots));
    for (uint32_t i = 0; i < (uint32_t)r->len; ++i) {
        size_t at = pv_map_slot(r, r->entries[i].key, pv_map_lengths(r)[i]);
        slots[at] = i + 1u;
    }
}

static prpl_kv_t *pv_map_buffer(prpl_vrec_t *r, size_t bytes, size_t cap) {
    prpl_kv_t *data;
#ifdef PRPL_RESIZABLE_OWNER
    if (r->map->buffer) {
        data = prpl_owner_grow(&r->map->buffer, bytes);
        if (data)
            memmove(data + cap, data + r->cap, (size_t)r->len * sizeof(uint32_t));
        return data;
    }
    if (bytes >= PRPL_TREE_PAGE_BYTES)
        data = prpl_owner_grow(&r->map->buffer, bytes);
    else
#endif
        data = prpl_rt_alloc_raw(bytes);
    if (data && r->len) {
        memcpy(data, r->entries, (size_t)r->len * sizeof(*data));
        memcpy(data + cap, pv_map_lengths(r), (size_t)r->len * sizeof(uint32_t));
    }
    return data;
}

static bool pv_map_reserve(prpl_vrec_t *r, int64_t needed) {
    if (needed <= r->cap)
        return true;
    const size_t stride = sizeof(prpl_kv_t) + 3u * sizeof(uint32_t);
    uint64_t cap = r->cap ? (uint64_t)r->cap : 4;
    while (cap < (uint64_t)needed && cap <= UINT32_MAX)
        cap *= 2u;
    if (cap > UINT32_MAX || cap > (SIZE_MAX - 15u) / stride) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_RECORD_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    prpl_kv_t *data = pv_map_buffer(r, (size_t)cap * stride, (size_t)cap);
    if (!data)
        return false;
    r->cap = (int64_t)cap;
    r->entries = data;
    pv_map_reindex(r);
    return true;
}

static void pv_map_write(prpl_vrec_t *r, const char *key, size_t bytes, prpl_val_t val) {
    int64_t index = pv_map_position(r, key, bytes);
    if (index >= 0) {
        r->entries[index].val = val;
        return;
    }
    if (bytes >= SIZE_MAX || bytes > UINT32_MAX) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    if (!pv_map_reserve(r, r->len + 1))
        return;
    char *saved = prpl_rt_alloc_raw(bytes + 1);
    if (!saved)
        return;
    memcpy(saved, key, bytes);
    saved[bytes] = 0;
    size_t at = pv_map_slot(r, saved, bytes);
    r->entries[r->len] = (prpl_kv_t){.key = saved, .val = val};
    pv_map_lengths(r)[r->len] = (uint32_t)bytes;
    r->len++;
    pv_map_slots(r)[at] = (uint32_t)r->len;
}
