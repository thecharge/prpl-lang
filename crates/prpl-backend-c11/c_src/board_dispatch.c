static void pv_board_store(prpl_vboard_t *b, const char *key, prpl_val_t val) {
    prpl_board_write(b);
    prpl_board_slot *slot = pv_board_assign(&b->table, key);
    pv_board_place(b->table, slot, val);
    pv_index_row(b->table, slot);
    PRPL_OBSERVE_STORAGE(put, slot->sequence, pv_board_count(b->table));
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (prpl_trace_storage && b->table->policy == PRPL_STORAGE_SHARED)
        ++prpl_cow_writes;
    if (prpl_trace_storage && b->table->policy == PRPL_STORAGE_INTERN && val.tag == PV_TEXT) {
        ++prpl_intern_writes;
        if (b->table->pool->blocks[slot->val.as.intern.id - 1].references > 1)
            ++prpl_intern_hits;
    }
#endif
}

static prpl_val_t pv_board_view(const prpl_board_map *map, const prpl_board_slot *slot,
                                bool pinned) {
    if (map->policy == PRPL_STORAGE_SHARED && slot->owner && slot->owner->self_contained) {
        if (!pinned)
            prpl_borrow_owner(slot->owner);
        return slot->val;
    }
    return pv_board_read(slot, pinned);
}

static prpl_val_t pv_board_key_operation(prpl_vboard_t *b, const char *method, const char *key,
                                         const prpl_val_t *value) {
    prpl_check_isolation(b);
    if ((strcmp(method, "put") == 0 || strcmp(method, "set") == 0) && value) {
        pv_board_store(b, key, *value);
        return pv_null();
    }
    if (!strcmp(method, "delete")) {
        prpl_board_write(b);
        bool removed = pv_board_remove(&b->table, key);
        PRPL_OBSERVE_STORAGE(remove, removed, pv_board_count(b->table));
        return pv_bool(removed);
    }
    const prpl_board_slot *slot = prpl_board_find(b->table, key);
    bool pinned = b->depth < prpl_depth || !slot;
    if (!slot)
        slot = pv_board_lookup(b->table->base, key);
    else if (slot->deleted)
        slot = NULL;
    if (!strcmp(method, "get"))
        return slot ? pv_board_view(b->table, slot, pinned) : pv_null();
    if (value && !strcmp(method, "get_or_make")) {
        if (slot)
            return pv_board_view(b->table, slot, pinned);
        prpl_val_t made = pv_call_val(*value, 0, NULL);
        pv_board_store(b, key, made);
        return made;
    }
    return pv_null();
}

static prpl_val_t pv_std_board(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "open") == 0) {
        prpl_vboard_t *b = (prpl_vboard_t *)prpl_rt_alloc(sizeof(prpl_vboard_t));
        b->depth = prpl_depth;
        b->table = pv_board_map_new(8);
        b->table->policy = pv_storage_policy(argc, argv);
        prpl_val_t out;
        memset(&out, 0, sizeof(out));
        out.tag = PV_BOARD;
        out.as.board = b;
        return out;
    }
    if (argc < 1 || argv[0].tag != PV_BOARD || !argv[0].as.board)
        return pv_null();
    prpl_vboard_t *b = argv[0].as.board;
    prpl_check_isolation(b);
    if (strcmp(method, "len") == 0) {
        return pv_int((int64_t)pv_board_count(b->table));
    }
    if (strcmp(method, "keys") == 0) {
        return pv_board_keys(b->table);
    }
    if (argc >= 2)
        return pv_board_key_operation(b, method, pv_board_key(argv[1]),
                                      argc >= 3 ? &argv[2] : NULL);
    return pv_null();
}

PRPL_INLINE prpl_vlist_t *pv_pinned_row(const prpl_board_map *map, uint64_t index) {
    size_t width = map->inherited_rows ? map->inherited_rows : map->capacity;
    if (!map->rows || index >= width)
        return NULL;
    prpl_vlist_t *row = map->rows[index];
#if defined(__GNUC__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (row && row->signed_bytes)
        __builtin_prefetch(row->signed_bytes, 0, 1);
#endif
    return row;
}

// A published dense row is immutable for the duration of a reader or child scope.
// Only sparse keys, overlays and unpinned reads require general Board semantics.
PRPL_INLINE prpl_val_t pv_indexed_get(prpl_val_t handle, prpl_val_t key) {
    if (handle.tag == PV_BOARD && key.tag == PV_INT && handle.as.board) {
        const prpl_vboard_t *board = handle.as.board;
        prpl_check_isolation(board);
        const prpl_board_map *map = board->table;
        while (map->base && !map->count)
            map = map->base;
        bool pinned = map != board->table || board->depth < prpl_depth;
        prpl_vlist_t *row = pinned ? pv_pinned_row(map, (uint64_t)key.as.i) : NULL;
        if (row)
            return (prpl_val_t){.tag = PV_LIST, .as.list = row};
        if (map->policy == PRPL_STORAGE_DENSE && (uint64_t)key.as.i < map->capacity / 2) {
            const prpl_board_slot *slot = &map->slots[key.as.i];
            if (slot->sequence)
                return slot->deleted ? pv_null() : pv_board_read(slot, pinned);
            if (!map->base)
                return pv_null();
        }
    }
    return pv_std_board("get", 2, (prpl_val_t[]){handle, key});
}
