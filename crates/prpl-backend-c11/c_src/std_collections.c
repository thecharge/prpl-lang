/* Pure-MIT ISO C11 std/map and std/set runtime: freestanding-safe ordered collections
 * backed by PRPL scoped arenas (O(1) reset, zero libc heap leaks). */

static prpl_val_t pv_map_clone(const prpl_vrec_t *src, int64_t skip) {
    prpl_vrec_t *r = pv_rec_alloc(0);
    r->map = prpl_rt_alloc(sizeof(*r->map));
    prpl_val_t out = {.tag = PV_REC, .as.rec = r};
    if (!src || !pv_map_reserve(r, src->len - (skip >= 0)))
        return out;
    // The source is already unique by key. Copy the ordered entries once, then index.
    for (int64_t i = 0; i < src->len; ++i) {
        if (i == skip)
            continue;
        r->entries[r->len] = src->entries[i];
        pv_share(r->entries[r->len].val);
        pv_map_lengths(r)[r->len++] = (uint32_t)pv_map_key_size(src, (size_t)i);
    }
    if (r->len)
        pv_map_reindex(r);
    return out;
}

static prpl_val_t pv_map_entries_list(const prpl_vrec_t *r, int want_keys) {
    prpl_val_t out = pv_list_new();
    if (!r)
        return out;
    for (int64_t i = 0; i < r->len; i++) {
        prpl_val_t item = want_keys ? pv_text_n(r->entries[i].key, pv_map_key_size(r, (size_t)i))
                                    : r->entries[i].val;
        pv_list_push_mut(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_map_merge(const prpl_vrec_t *m, const prpl_vrec_t *b) {
    prpl_val_t out = pv_map_clone(m, -1);
    for (int64_t i = 0; b && i < b->len; i++)
        pv_map_write(out.as.rec, b->entries[i].key, pv_map_key_size(b, (size_t)i),
                     pv_share(b->entries[i].val));
    return out;
}

static prpl_val_t pv_map_update(prpl_val_t base, prpl_val_t key, prpl_val_t val, bool consume) {
    const char *text = pv_to_str(key);
    size_t bytes = key.tag == PV_TEXT ? pv_text_bytes(key) : strlen(text);
    prpl_vrec_t *r = base.tag == PV_REC ? base.as.rec : NULL;
    // The value may itself be the old map, even in a syntactic self-assignment.
    pv_share(val);
    if (!consume || !r || !r->map || r->map->shared)
        base = pv_map_clone(r, -1);
    pv_map_write(base.as.rec, text, bytes, val);
    return base;
}

PRPL_INLINE bool pv_is_scalar_val(prpl_val_t val) {
    return val.tag == PV_INT || val.tag == PV_FLOAT || val.tag == PV_BOOL || val.tag == PV_NULL;
}

static prpl_val_t pv_map_update_reclaim(prpl_val_t base, prpl_val_t key, prpl_val_t val,
                                        bool consume, prpl_arena_mark_t mark) {
    const char *text = pv_to_str(key);
    size_t bytes = key.tag == PV_TEXT ? pv_text_bytes(key) : strlen(text);
    prpl_vrec_t *r = base.tag == PV_REC ? base.as.rec : NULL;
    if (consume && r && r->map && !r->map->shared && pv_is_scalar_val(val)) {
        int64_t index = pv_map_position(r, text, bytes);
        if (index >= 0) {
            r->entries[index].val = val;
            prpl_arena_rewind(mark);
            return base;
        }
    }
    return pv_map_update(base, key, val, consume);
}

static prpl_val_t pv_map_key_op(const char *method, const prpl_vrec_t *m, int argc,
                                const prpl_val_t *argv) {
    prpl_val_t arg = argc > 1 ? argv[1] : pv_text("");
    if (strcmp(method, "set") == 0)
        return pv_map_update(argc ? argv[0] : pv_null(), arg, argc > 2 ? argv[2] : pv_null(),
                             false);
    const char *key = pv_to_str(arg);
    size_t bytes = arg.tag == PV_TEXT ? pv_text_bytes(arg) : strlen(key);
    int64_t idx = m && m->map ? pv_map_position(m, key, bytes) : pv_rec_position(m, key);
    if (strcmp(method, "has") == 0)
        return pv_bool(idx >= 0);
    if (strcmp(method, "get") == 0)
        return idx >= 0 ? m->entries[idx].val : pv_null();
    if (strcmp(method, "remove") == 0)
        return pv_map_clone(m, idx);
    return pv_null();
}

static prpl_val_t pv_std_map(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0)
        return pv_map_clone(NULL, -1);
    const prpl_vrec_t *m = (argc > 0 && argv[0].tag == PV_REC) ? argv[0].as.rec : NULL;
    if (strcmp(method, "len") == 0)
        return pv_int(m ? m->len : 0);
    if (strcmp(method, "keys") == 0)
        return pv_map_entries_list(m, 1);
    if (strcmp(method, "values") == 0)
        return pv_map_entries_list(m, 0);
    if (strcmp(method, "merge") == 0)
        return pv_map_merge(m, (argc > 1 && argv[1].tag == PV_REC) ? argv[1].as.rec : NULL);
    return pv_map_key_op(method, m, argc, argv);
}

static prpl_val_t pv_coll_item(const prpl_vlist_t *list, int64_t i) { return pv_at(list, i); }

static prpl_val_t pv_set_dedup(const prpl_vlist_t *src, const prpl_val_t *skip) {
    prpl_val_t out = pv_list_new();
    if (!src)
        return out;
    for (int64_t i = 0; i < src->len; i++) {
        prpl_val_t item = pv_coll_item(src, i);
        if (skip && pv_coll_eq(item, *skip))
            continue;
        pv_set_insert(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_set_update(prpl_val_t base, prpl_val_t item, bool consume) {
    const prpl_vlist_t *s = base.tag == PV_LIST ? base.as.list : NULL;
    /* Storing the old list in itself must observe the old value, even if it
     * used to have a single owner before evaluating this call. */
    pv_share(item);
    if (!consume || !s || s->shared || !s->indexed)
        base = pv_set_dedup(s, NULL);
    pv_set_insert(base.as.list, item);
    return base;
}

static prpl_val_t pv_set_combine(const char *method, const prpl_vlist_t *a, const prpl_vlist_t *b) {
    prpl_val_t out = pv_list_new();
    if (strcmp(method, "union") == 0) {
        out = pv_set_dedup(a, NULL);
        for (int64_t i = 0; b && i < b->len; i++) {
            prpl_val_t item = pv_coll_item(b, i);
            pv_set_insert(out.as.list, item);
        }
        return out;
    }
    if (b && !b->indexed)
        b = pv_set_dedup(b, NULL).as.list;
    int want_in_b = strcmp(method, "intersection") == 0;
    for (int64_t i = 0; a && i < a->len; i++) {
        prpl_val_t item = pv_coll_item(a, i);
        int in_b = pv_set_contains(b, item);
        if (want_in_b ? in_b : !in_b)
            pv_set_insert(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_set_mut_op(const char *method, const prpl_vlist_t *s, int argc,
                                const prpl_val_t *argv) {
    if (strcmp(method, "add") == 0)
        return argc > 1 ? pv_set_update(argv[0], argv[1], false) : pv_set_dedup(s, NULL);
    if (strcmp(method, "remove") == 0)
        return pv_set_dedup(s, argc > 1 ? &argv[1] : NULL);
    const prpl_vlist_t *b = (argc > 1 && argv[1].tag == PV_LIST) ? argv[1].as.list : NULL;
    if (strcmp(method, "union") == 0 || strcmp(method, "intersection") == 0 ||
        strcmp(method, "difference") == 0)
        return pv_set_combine(method, s, b);
    return pv_null();
}

static prpl_val_t pv_std_set(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0)
        return pv_list_new();
    const prpl_vlist_t *s = (argc > 0 && argv[0].tag == PV_LIST) ? argv[0].as.list : NULL;
    if (strcmp(method, "from_list") == 0)
        return pv_set_dedup(s, NULL);
    if (strcmp(method, "len") == 0)
        return pv_int(s ? s->len : 0);
    if (strcmp(method, "has") == 0)
        return pv_bool(argc > 1 && pv_set_contains(s, argv[1]));
    return pv_set_mut_op(method, s, argc, argv);
}
