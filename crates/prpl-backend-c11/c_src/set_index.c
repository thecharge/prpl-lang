/* Keep set members in their original list order. A table contains their one-based
 * positions, never pointers into storage that may move. Ordinary lists and clones
 * start without an index. Ordinary list mutations invalidate an existing index. */
static bool pv_set_same_display(prpl_val_t a, prpl_val_t b) {
    prpl_arena_mark_t mark = prpl_arena_save();
    const char *x = pv_to_str(a);
    const char *y = pv_to_str(b);
    bool same = strcmp(x, y) == 0;
    prpl_arena_rewind(mark);
    return same;
}

static bool pv_coll_eq(prpl_val_t a, prpl_val_t b) {
    if (a.tag != b.tag)
        return false;
    switch (a.tag) {
    case PV_NULL:
        return true;
    case PV_BOOL:
        return a.as.b == b.as.b;
    case PV_INT:
        return a.as.i == b.as.i;
    case PV_UINT:
        return a.as.u == b.as.u;
    case PV_FLOAT:
        return a.as.f == b.as.f || (a.as.f != a.as.f && b.as.f != b.as.f);
    case PV_TEXT:
        return pv_text_compare(a, b) == 0;
    default:
        return pv_set_same_display(a, b);
    }
}

static uint32_t pv_set_display_hash(prpl_val_t v) {
    prpl_arena_mark_t mark = prpl_arena_save();
    const char *text = pv_to_str(v);
    uint32_t hash = pv_map_hash(text, strlen(text));
    prpl_arena_rewind(mark);
    return hash;
}

static uint32_t pv_set_hash(prpl_val_t v) {
    switch (v.tag) {
    case PV_NULL:
        return 0;
    case PV_BOOL:
        return (uint32_t)v.as.b;
    case PV_INT:
        return pv_map_hash((const char *)&v.as.i, sizeof v.as.i);
    case PV_UINT:
        return pv_map_hash((const char *)&v.as.u, sizeof v.as.u);
    case PV_FLOAT:
        /* Both signed zeros compare equal. NaN payloads print as one value. */
        if (v.as.f == 0.0 || v.as.f != v.as.f)
            return 0;
        return pv_map_hash((const char *)&v.as.f, sizeof v.as.f);
    case PV_TEXT:
        return pv_map_hash(v.as.s, pv_text_bytes(v));
    default:
        return pv_set_display_hash(v);
    }
}

static size_t pv_set_slot(const prpl_vlist_t *list, prpl_val_t value) {
    size_t mask = (size_t)list->cap * 2u - 1u;
    size_t at = pv_set_hash(value) & mask;
    while (list->set_slots[at]) {
        size_t pos = list->set_slots[at] - 1u;
        if (pv_coll_eq(list->items[pos], value))
            break;
        at = (at + 1u) & mask;
    }
    return at;
}

static bool pv_set_contains(const prpl_vlist_t *list, prpl_val_t target) {
    if (!list)
        return false;
    if (list->indexed)
        return list->set_slots[pv_set_slot(list, target)] != 0;
    for (int64_t i = 0; i < list->len; i++) {
        if (pv_coll_eq(pv_at(list, i), target))
            return true;
    }
    return false;
}

/* Only set builders starting at capacity four enter here. Keep the table
 * at most half full and rebuild it only at a power-of-two growth boundary. */
static bool pv_set_grow(prpl_vlist_t *list) {
    if ((uint64_t)list->len >= UINT32_MAX ||
        (uint64_t)list->cap > SIZE_MAX / (4u * sizeof(uint32_t))) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    if (!list->items)
        pv_list_materialize_items(list);
    if (list->len == list->cap)
        pv_list_reserve(list, list->len);
    if (list->len >= list->cap)
        return false;
    list->set_slots = prpl_rt_alloc((size_t)list->cap * 2u * sizeof(uint32_t));
    if (!list->set_slots)
        return false;
    list->indexed = true;
    for (int64_t i = 0; i < list->len; i++) {
        size_t at = pv_set_slot(list, list->items[i]);
        list->set_slots[at] = (uint32_t)i + 1u;
    }
    return true;
}

static void pv_set_insert(prpl_vlist_t *list, prpl_val_t item) {
    size_t at = list->indexed ? pv_set_slot(list, item) : 0;
    if (list->indexed && list->set_slots[at])
        return;
    if (!list->indexed || list->len == list->cap) {
        if (!pv_set_grow(list))
            return;
        at = pv_set_slot(list, item);
    }
    list->items[list->len++] = pv_share(item);
    list->set_slots[at] = (uint32_t)list->len;
}
