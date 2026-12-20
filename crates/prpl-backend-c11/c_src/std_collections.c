/* Pure-MIT ISO C11 std/map and std/set runtime: freestanding-safe ordered collections
 * backed by PRPL scoped arenas (O(1) reset, zero libc heap leaks). */

static int pv_rec_find_idx(const prpl_vrec_t *r, const char *key) {
    if (!r || !key)
        return -1;
    for (int64_t i = 0; i < r->len; i++) {
        if (r->entries[i].key && strcmp(r->entries[i].key, key) == 0)
            return (int)i;
    }
    return -1;
}

static prpl_val_t pv_map_clone(const prpl_vrec_t *src, const char *skip_key) {
    prpl_val_t out = pv_rec_new();
    if (!src)
        return out;
    for (int64_t i = 0; i < src->len; i++) {
        const char *k = src->entries[i].key;
        if (skip_key && k && strcmp(k, skip_key) == 0)
            continue;
        pv_rec_set_mut(out.as.rec, prpl_rt_strdup(k ? k : ""), src->entries[i].val);
    }
    return out;
}

static prpl_val_t pv_map_entries_list(const prpl_vrec_t *r, int want_keys) {
    prpl_val_t out = pv_list_new();
    if (!r)
        return out;
    for (int64_t i = 0; i < r->len; i++) {
        prpl_val_t item = want_keys
                              ? pv_text(prpl_rt_strdup(r->entries[i].key ? r->entries[i].key : ""))
                              : r->entries[i].val;
        pv_list_push_mut(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_map_merge(const prpl_vrec_t *m, const prpl_vrec_t *b) {
    prpl_val_t out = pv_map_clone(m, NULL);
    for (int64_t i = 0; b && i < b->len; i++)
        pv_rec_set_mut(out.as.rec, prpl_rt_strdup(b->entries[i].key ? b->entries[i].key : ""),
                       b->entries[i].val);
    return out;
}

static prpl_val_t pv_map_key_op(const char *method, const prpl_vrec_t *m, int argc,
                                const prpl_val_t *argv) {
    const char *key = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "has") == 0)
        return pv_bool(pv_rec_find_idx(m, key) >= 0);
    if (strcmp(method, "get") == 0) {
        int idx = pv_rec_find_idx(m, key);
        return idx >= 0 ? m->entries[idx].val : pv_null();
    }
    if (strcmp(method, "remove") == 0)
        return pv_map_clone(m, key);
    if (strcmp(method, "set") == 0) {
        prpl_val_t out = pv_map_clone(m, NULL);
        pv_rec_set_mut(out.as.rec, prpl_rt_strdup(key), argc > 2 ? argv[2] : pv_null());
        return out;
    }
    return pv_null();
}

static prpl_val_t pv_std_map(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0)
        return pv_rec_new();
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

static prpl_val_t pv_coll_item(const prpl_vlist_t *list, int64_t i) {
    if (list->items)
        return list->items[i];
    if (list->integers)
        return pv_int(list->integers->values[i]);
    if (list->numbers)
        return pv_float(list->numbers[i]);
    return pv_null();
}

static int pv_coll_eq(prpl_val_t a, prpl_val_t b) {
    if (a.tag != b.tag)
        return 0;
    return strcmp(pv_to_str(a), pv_to_str(b)) == 0;
}

static int pv_set_contains(const prpl_vlist_t *list, prpl_val_t target) {
    if (!list)
        return 0;
    for (int64_t i = 0; i < list->len; i++) {
        if (pv_coll_eq(pv_coll_item(list, i), target))
            return 1;
    }
    return 0;
}

static prpl_val_t pv_set_dedup(const prpl_vlist_t *src, const prpl_val_t *skip) {
    prpl_val_t out = pv_list_new();
    if (!src)
        return out;
    for (int64_t i = 0; i < src->len; i++) {
        prpl_val_t item = pv_coll_item(src, i);
        if (skip && pv_coll_eq(item, *skip))
            continue;
        if (!pv_set_contains(out.as.list, item))
            pv_list_push_mut(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_set_combine(const char *method, const prpl_vlist_t *a, const prpl_vlist_t *b) {
    prpl_val_t out = pv_list_new();
    if (strcmp(method, "union") == 0) {
        out = pv_set_dedup(a, NULL);
        for (int64_t i = 0; b && i < b->len; i++) {
            prpl_val_t item = pv_coll_item(b, i);
            if (!pv_set_contains(out.as.list, item))
                pv_list_push_mut(out.as.list, item);
        }
        return out;
    }
    int want_in_b = strcmp(method, "intersection") == 0;
    for (int64_t i = 0; a && i < a->len; i++) {
        prpl_val_t item = pv_coll_item(a, i);
        int in_b = pv_set_contains(b, item);
        if ((want_in_b ? in_b : !in_b) && !pv_set_contains(out.as.list, item))
            pv_list_push_mut(out.as.list, item);
    }
    return out;
}

static prpl_val_t pv_set_mut_op(const char *method, const prpl_vlist_t *s, int argc,
                                const prpl_val_t *argv) {
    if (strcmp(method, "add") == 0) {
        prpl_val_t out = pv_set_dedup(s, NULL);
        if (argc > 1 && !pv_set_contains(out.as.list, argv[1]))
            pv_list_push_mut(out.as.list, argv[1]);
        return out;
    }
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
