static prpl_val_t pv_std_sort_f64(const char *method, int argc, const prpl_val_t *args, int line) {
    prpl_uvec_f64_t uv = prpl_uvec_f64_from_pv(args[0]);
    if (strcmp(method, "is_sorted") == 0)
        return pv_bool(prpl_usort_is_sorted_f64(uv));
    if (strcmp(method, "argsort") == 0)
        return pv_std_sort_f64_argsort(uv);
    if (strcmp(method, "nth") == 0) {
        if (argc < 2 || args[1].tag != PV_INT || args[1].as.i < 0 || args[1].as.i >= uv.len) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
            return pv_null();
        }
        return pv_float(prpl_usort_radix_f64(uv).data[args[1].as.i]);
    }
    if (strcmp(method, "topk") == 0) {
        if (argc < 2 || args[1].tag != PV_INT || args[1].as.i < 0) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
            return pv_null();
        }
        return prpl_uvec_f64_to_pv_list(prpl_usort_topk_f64(uv, args[1].as.i, line));
    }
    return prpl_uvec_f64_to_pv_list(prpl_usort_radix_f64(uv));
}

static prpl_val_t pv_std_sort_str(const char *method, prpl_val_t list, int line) {
    pv_list_materialize_items(list.as.list);
    size_t n = (size_t)list.as.list->len;
    const prpl_val_t *items = list.as.list->items;
    if (strcmp(method, "is_sorted") == 0) {
        for (size_t i = 1; i < n; ++i) {
            const char *a = items[i - 1].as.s ? items[i - 1].as.s : "";
            const char *b = items[i].as.s ? items[i].as.s : "";
            if (strcmp(a, b) > 0)
                return pv_bool(false);
        }
        return pv_bool(true);
    }
    int64_t *idx = (int64_t *)prpl_sort_tmp_alloc(n * sizeof(int64_t));
    int64_t *tmp = (int64_t *)prpl_sort_tmp_alloc(n * sizeof(int64_t));
    if (!idx || !tmp) {
        prpl_sort_tmp_free(idx);
        prpl_sort_tmp_free(tmp);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
        return pv_null();
    }
    for (size_t i = 0; i < n; ++i)
        idx[i] = (int64_t)i;
    prpl_argsort_merge_str(items, idx, tmp, 0, n);
    prpl_val_t lst = pv_list_new();
    bool want_idx = strcmp(method, "argsort") == 0;
    for (size_t i = 0; i < n; ++i)
        pv_list_push_mut(lst.as.list, want_idx ? pv_int(idx[i]) : items[idx[i]]);
    prpl_sort_tmp_free(idx);
    prpl_sort_tmp_free(tmp);
    return lst;
}

PRPL_STD_INLINE static prpl_val_t pv_std_sort(const char *method, int argc, const prpl_val_t *args,
                                              int line) {
    if (argc < 1 || args[0].tag != PV_LIST) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    bool allow_text = strcmp(method, "unstable") == 0 || strcmp(method, "stable") == 0 ||
                      strcmp(method, "argsort") == 0 || strcmp(method, "is_sorted") == 0;
    int kind = prpl_sort_classify_pv(args[0], allow_text);
    if (kind == 0)
        return pv_std_sort_i64(method, argc, args, line);
    if (kind == 1)
        return pv_std_sort_f64(method, argc, args, line);
    if (kind == 2)
        return pv_std_sort_str(method, args[0], line);
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}
