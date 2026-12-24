static prpl_board_map *pv_board_map_new(size_t capacity) {
    if (capacity > SIZE_MAX / sizeof(prpl_board_slot)) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return NULL;
    }
    prpl_board_map *map = prpl_rt_alloc(sizeof(*map));
    map->slots = prpl_rt_alloc(capacity * sizeof(*map->slots));
    map->capacity = capacity;
    return map;
}

// Rows borrow the immutable list owned by the slot. Refresh only after a successful write.
static void pv_index_row(prpl_board_map *map, const prpl_board_slot *slot) {
    size_t width = map->inherited_rows ? map->inherited_rows : map->capacity;
    size_t index = prpl_board_index(slot->key, width);
    if (index >= width)
        return;
    prpl_vlist_t *row = !slot->deleted && slot->val.tag == PV_LIST ? slot->val.as.list : NULL;
    if (!map->rows && row)
        map->rows = prpl_rt_alloc(map->capacity * sizeof(*map->rows));
    if (map->rows)
        map->rows[index] = row;
}

// A detached writer borrows immutable lists and owns its lookup directory.
// Preserve tombstones and replacements when its sparse edit table expands.
static void pv_inherit_rows(prpl_board_map *dst, const prpl_board_map *src) {
    if (!src->rows || src->policy != PRPL_STORAGE_DENSE)
        return;
    size_t width = src->inherited_rows ? src->inherited_rows : src->capacity;
    dst->inherited_rows = width > dst->capacity ? width : dst->capacity;
    dst->rows = prpl_rt_alloc(dst->inherited_rows * sizeof(*dst->rows));
    memcpy(dst->rows, src->rows, width * sizeof(*src->rows));
}

static prpl_board_map *pv_board_copy(const prpl_board_map *old, size_t capacity, bool promote) {
    prpl_board_map *copy = pv_board_map_new(capacity);
    copy->base = old->base;
    copy->policy = old->policy;
    if (!promote)
        copy->pool = old->pool;
    copy->visible = old->visible;
    if (!promote && old->inherited_rows)
        pv_inherit_rows(copy, old);
    for (size_t i = 0; i < old->capacity; ++i) {
        const prpl_board_slot *slot = &old->slots[i];
        if (!slot->sequence)
            continue;
        prpl_board_slot *dst = prpl_board_entry(copy, slot->key);
        if (promote)
            pv_board_place(copy, dst, slot->val);
        else {
            dst->val = slot->val;
            dst->owner = slot->owner;
            prpl_owner_reset(slot->key_storage);
        }
        dst->deleted = slot->deleted;
        dst->sequence = slot->sequence;
        pv_index_row(copy, dst);
    }
    copy->last = old->last;
    return copy;
}

// A scope logs only changed keys. Its parent stays immutable until commit.
// A deleted entry with a sequence masks an inherited key until reinsertion.
static size_t pv_board_count(const prpl_board_map *map) {
    return map->base ? map->visible : map->count;
}

static prpl_board_map *pv_board_snapshot(const prpl_board_map *parent) {
    prpl_board_map *map = pv_board_map_new(8);
    map->base = parent;
    map->policy = parent->policy;
    map->visible = pv_board_count(parent);
    map->last = parent->last;
    return map;
}

static const prpl_board_slot *pv_board_lookup(const prpl_board_map *map, const char *key) {
    for (; map; map = map->base) {
        const prpl_board_slot *slot = prpl_board_find(map, key);
        if (slot)
            return slot->deleted ? NULL : slot;
    }
    return NULL;
}

static prpl_board_slot *pv_board_edit(prpl_board_map **table, const char *key) {
    prpl_board_map *map = *table;
    size_t position = prpl_board_position(map, key);
    if (position == map->capacity ||
        (!map->slots[position].sequence && map->count >= map->capacity - map->capacity / 4))
        *table = map = pv_board_copy(map, map->capacity * 2, false);
    return prpl_board_entry(map, key);
}

static prpl_board_slot *pv_board_assign(prpl_board_map **table, const char *key) {
    const prpl_board_slot *prior = pv_board_lookup(*table, key);
    size_t order = prior ? prior->sequence : 0;
    prpl_board_slot *slot = pv_board_edit(table, key);
    if (slot->deleted) {
        slot->deleted = false;
        slot->sequence = ++(*table)->last;
    }
    if (order)
        slot->sequence = order;
    else if ((*table)->base)
        ++(*table)->visible;
    return slot;
}

static bool pv_board_remove(prpl_board_map **table, const char *key) {
    if ((*table)->policy == PRPL_STORAGE_SHARED) {
        size_t at = prpl_board_position(*table, key);
        if (at < (*table)->capacity)
            pv_board_detach(*table, &(*table)->slots[at]);
    }
    if ((*table)->pool) {
        const prpl_board_slot *current = prpl_board_find(*table, key);
        if (current)
            pv_intern_release(*table, current);
    }
    if (!(*table)->base)
        return prpl_board_erase(*table, key);
    if (!pv_board_lookup(*table, key))
        return false;
    --(*table)->visible;
    if (!pv_board_lookup((*table)->base, key))
        return prpl_board_erase(*table, key);
    prpl_board_slot *slot = pv_board_edit(table, key);
    pv_board_replace(slot, pv_null());
    slot->deleted = true;
    pv_index_row(*table, slot);
    return true;
}

// The shared Board core uses terminated keys. Encode 0 and 1 as 1,1 and
// 1,2. This preserves prefix order, so strcmp is also UTF-8 byte order.
// Common keys pass through without allocating.
static const char *pv_board_key(prpl_val_t value) {
    if (value.tag != PV_TEXT)
        return pv_to_str(value);
    const char *key = value.as.s;
    size_t n = pv_text_bytes(value);
    size_t start = 0;
    while (start < n && (uint8_t)key[start] > 1)
        ++start;
    if (start == n)
        return key;
    prpl_sbuf_t result = {0};
    sb_append_n(&result, key, start);
    for (size_t i = start; i < n; ++i) {
        uint8_t c = (uint8_t)key[i];
        if (c <= 1) {
            sb_append_n(&result, "\1", 1);
            ++c;
        }
        sb_append_n(&result, (const char *)&c, 1);
    }
    return result.data;
}

static prpl_val_t pv_board_key_text(const char *key) {
    char *result = prpl_rt_strdup(key);
    size_t n = 0;
    for (size_t i = 0; key[i]; ++i) {
        if (key[i] == 1 && (key[i + 1] == 1 || key[i + 1] == 2))
            result[n++] = (char)(key[++i] - 1);
        else
            result[n++] = key[i];
    }
    result[n] = 0;
    return pv_text_n(result, n);
}

static int pv_key_order(const void *left, const void *right) {
    const prpl_board_slot *a = *(const prpl_board_slot *const *)left;
    const prpl_board_slot *b = *(const prpl_board_slot *const *)right;
    return strcmp(a->key, b->key);
}

static prpl_val_t pv_board_keys(const prpl_board_map *map) {
    prpl_val_t out = pv_list_new();
    size_t count = pv_board_count(map);
    if (!count)
        return out;
    const prpl_board_slot **ordered = prpl_rt_alloc_raw(count * sizeof(*ordered));
    size_t n = 0;
    for (const prpl_board_map *layer = map; layer; layer = layer->base) {
        for (size_t i = 0; i < layer->capacity; ++i) {
            const prpl_board_slot *slot = &layer->slots[i];
            if (slot->sequence && pv_board_lookup(map, slot->key) == slot)
                ordered[n++] = slot;
        }
    }
    qsort(ordered, n, sizeof(*ordered), pv_key_order);
    for (size_t i = 0; i < n; ++i)
        pv_list_push_mut(out.as.list, pv_board_key_text(ordered[i]->key));
    return out;
}

static prpl_board_map *pv_board_commit(prpl_board_map *dst, const prpl_board_map *src) {
    for (size_t i = 0; i < src->capacity; ++i) {
        const prpl_board_slot *slot = &src->slots[i];
        if (!slot->sequence)
            continue;
        if (slot->deleted) {
            pv_board_remove(&dst, slot->key);
            continue;
        }
        prpl_board_slot *target = pv_board_assign(&dst, slot->key);
        pv_board_detach(dst, target);
        if (dst->policy == PRPL_STORAGE_INTERN)
            pv_board_place(dst, target, slot->val);
        else
            pv_board_adopt(target, slot);
        pv_index_row(dst, target);
        target->sequence = slot->sequence;
    }
    dst->last = src->last;
    return dst;
}
