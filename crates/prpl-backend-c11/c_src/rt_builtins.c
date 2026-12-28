static const char *pv_find_text(const char *p, const char *end, const char *needle, size_t bytes) {
    return (const char *)prpl_memmem_simd((const uint8_t *)p, (size_t)(end - p),
                                          (const uint8_t *)needle, bytes);
}

static prpl_val_t pv_text_replace(prpl_val_t input, prpl_val_t from, prpl_val_t to) {
    size_t flen = pv_text_bytes(from);
    size_t tlen = pv_text_bytes(to);
    const char *p = input.as.s;
    const char *end = p + pv_text_bytes(input);
    prpl_sbuf_t sb = {0};
    if (!flen)
        sb_append_n(&sb, to.as.s, tlen);
    while (p < end) {
        const char *hit = flen ? pv_find_text(p, end, from.as.s, flen)
                               : p + prpl_utf8_width((const unsigned char *)p);
        if (!hit) {
            sb_append_n(&sb, p, (size_t)(end - p));
            break;
        }
        sb_append_n(&sb, p, (size_t)(hit - p));
        sb_append_n(&sb, to.as.s, tlen);
        p = hit + flen;
    }
    return pv_text_n(sb.data, sb.len);
}

static prpl_val_t pv_text_split_raw(prpl_val_t input, prpl_val_t sep) {
    const char *p = input.as.s;
    const char *end = p + pv_text_bytes(input);
    size_t slen = pv_text_bytes(sep);
    prpl_val_t out = pv_list_new();
    if (!slen)
        pv_list_push_mut(out.as.list, pv_text(""));
    while (p < end) {
        const char *hit = slen ? pv_find_text(p, end, sep.as.s, slen)
                               : p + prpl_utf8_width((const unsigned char *)p);
        if (!hit)
            break;
        pv_list_push_mut(out.as.list, pv_text_segment(p, (size_t)(hit - p)));
        p = hit + slen;
    }
    pv_list_push_mut(out.as.list, pv_text_segment(p, (size_t)(end - p)));
    return out;
}

static int64_t pv_positive_arg(int argc, const prpl_val_t *argv, int64_t fallback) {
    return argc && argv[0].tag == PV_INT && argv[0].as.i > 0 ? argv[0].as.i : fallback;
}

static prpl_val_t pv_method_slice(prpl_val_t recv, int argc, const prpl_val_t *argv) {
    prpl_val_t lo = argc > 0 ? argv[0] : pv_null();
    prpl_val_t hi = argc > 1 ? argv[1] : pv_null();
    return pv_slice(recv, true, lo, true, hi);
}

static int64_t pv_list_position(const prpl_vlist_t *list, prpl_val_t target) {
    for (int64_t i = 0; i < list->len; ++i)
        if (pv_eq_raw(pv_at(list, i), target))
            return i;
    return -1;
}

/* The compiler selects list and text operations from the core type catalog. */
typedef struct {
    prpl_val_t receiver;
    int argc;
    const prpl_val_t *argv;
    int line;
} pv_method_args;

typedef prpl_val_t (*pv_member_fn)(const pv_method_args *);

static prpl_val_t pv_member_list_get(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (call->argc < 1 || call->argv[0].tag != PV_INT)
        return pv_null();
    int64_t idx = call->argv[0].as.i < 0 ? xs->len + call->argv[0].as.i : call->argv[0].as.i;
    return (idx >= 0 && idx < xs->len) ? pv_at(xs, idx) : pv_null();
}

static prpl_val_t pv_member_list_slice(const pv_method_args *call) {
    return pv_method_slice(call->receiver, call->argc, call->argv);
}

static prpl_val_t pv_member_list_map(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t a[2] = {call->receiver, call->argv[0]};
    return pv_invoke_map(&(pv_builtin_args){2, a, call->line});
}

static prpl_val_t pv_member_list_filter(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t a[2] = {call->receiver, call->argv[0]};
    return pv_invoke_filter(&(pv_builtin_args){2, a, call->line});
}

static prpl_val_t pv_member_list_reduce(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (call->argc < 2)
        return pv_null();
    prpl_val_t acc = call->argv[0];
    for (int64_t i = 0; i < xs->len; ++i) {
        prpl_val_t pair[2] = {acc, pv_at(xs, i)};
        acc = pv_call_val(call->argv[1], 2, pair);
    }
    return acc;
}

static prpl_val_t pv_list_predicate(const pv_method_args *call, bool target, bool return_item) {
    if (call->argc < 1)
        return pv_null();
    prpl_vlist_t *xs = call->receiver.as.list;
    for (int64_t i = 0; i < xs->len; ++i) {
        prpl_val_t item = pv_at(xs, i);
        if (pv_truthy(pv_call_val(call->argv[0], 1, &item)) == target)
            return return_item ? item : pv_bool(target);
    }
    return return_item ? pv_null() : pv_bool(!target);
}

static prpl_val_t pv_member_list_find(const pv_method_args *call) {
    return pv_list_predicate(call, true, true);
}

static prpl_val_t pv_member_list_some(const pv_method_args *call) {
    return pv_list_predicate(call, true, false);
}

static prpl_val_t pv_member_list_every(const pv_method_args *call) {
    return pv_list_predicate(call, false, false);
}

static prpl_val_t pv_member_list_sort(const pv_method_args *call) {
    return pv_sort_list(call->receiver);
}

static prpl_val_t pv_member_list_reverse(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t out = pv_list_new();
    for (int64_t i = xs->len - 1; i >= 0; --i)
        pv_list_push_mut(out.as.list, pv_at(xs, i));
    return out;
}

static prpl_val_t pv_member_list_unique(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < xs->len; ++i) {
        if (pv_list_position(out.as.list, pv_at(xs, i)) < 0)
            pv_list_push_mut(out.as.list, pv_at(xs, i));
    }
    return out;
}

static prpl_val_t pv_member_list_take(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t a[2] = {call->receiver, call->argv[0]};
    return pv_invoke_take(&(pv_builtin_args){2, a, call->line});
}

static prpl_val_t pv_member_list_drop(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (call->argc < 1)
        return pv_null();
    int64_t n = (call->argv[0].tag == PV_INT && call->argv[0].as.i > 0) ? call->argv[0].as.i : 0;
    prpl_val_t out = pv_list_new();
    for (int64_t i = n; i < xs->len; ++i)
        pv_list_push_mut(out.as.list, pv_at(xs, i));
    return out;
}

static prpl_val_t pv_member_list_chunk(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    int64_t sz = pv_positive_arg(call->argc, call->argv, 1);
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < xs->len; i += sz) {
        prpl_val_t grp = pv_list_new();
        for (int64_t j = i; j < i + sz && j < xs->len; ++j)
            pv_list_push_mut(grp.as.list, pv_at(xs, j));
        pv_list_push_mut(out.as.list, grp);
    }
    return out;
}

static prpl_val_t pv_member_list_flatten(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < xs->len; ++i) {
        if (pv_at(xs, i).tag == PV_LIST && pv_at(xs, i).as.list) {
            for (int64_t j = 0; j < pv_at(xs, i).as.list->len; ++j)
                pv_list_push_mut(out.as.list, pv_at(pv_at(xs, i).as.list, j));
        } else {
            pv_list_push_mut(out.as.list, pv_at(xs, i));
        }
    }
    return out;
}

static prpl_val_t pv_member_list_push(const pv_method_args *call) {
    prpl_val_t out = pv_clone(call->receiver);
    if (call->argc >= 1)
        pv_list_push_mut(out.as.list, call->argv[0]);
    return out;
}

PRPL_INLINE void pv_self_push(prpl_val_t *list, prpl_val_t value) {
    pv_share(value);
    prpl_vlist_t *l = list->as.list;
    if (l->shared ||
        (!l->items && !l->integers && !l->numbers && !l->cols && !l->str_pool && l->len > 0))
        *list = pv_clone(*list);
    pv_list_push_mut(list->as.list, value);
}

static void pv_rec_field_push(prpl_val_t *rec, const char *key, prpl_val_t item, int line) {
    if (rec->tag != PV_REC || !rec->as.rec) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_OUT_OF_BOUNDS, line);
        return;
    }
    if (rec->as.rec->shared) {
        rec->as.rec = pv_rec_shallow_clone(rec->as.rec);
    }
    int64_t pos = pv_rec_position(rec->as.rec, key);
    if (pos >= 0 && rec->as.rec->entries[pos].val.tag == PV_LIST &&
        rec->as.rec->entries[pos].val.as.list) {
        pv_self_push(&rec->as.rec->entries[pos].val, item);
        return;
    }
    prpl_val_t field = pv_rec_get_field(*rec, key);
    if (field.tag == PV_LIST && field.as.list) {
        pv_self_push(&field, item);
        *rec = pv_set_index(*rec, pv_text(key), field, line);
    } else {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_OUT_OF_BOUNDS, line);
    }
}

static void pv_self_push_reclaim(prpl_val_t *list, prpl_val_t value, prpl_arena_mark_t mark) {
#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_vlist_t *l = list->as.list;
    bool had_compact = l && !l->shared && (l->cols != NULL || l->str_pool != NULL);
    prpl_tree_pg_t *head_before = g_prpl_tree_head;
    size_t used_before = head_before ? head_before->used : 0;
    pv_self_push(list, value);
    if (had_compact && list->as.list == l && (l->cols || l->str_pool) &&
        g_prpl_tree_head == head_before && (!head_before || head_before->used == used_before)) {
        prpl_arena_rewind(mark);
    }
#else
    (void)mark;
    pv_self_push(list, value);
#endif
}

static prpl_val_t pv_member_list_concat(const pv_method_args *call) {
    prpl_val_t out = pv_clone(call->receiver);
    if (call->argc >= 1 && call->argv[0].tag == PV_LIST && call->argv[0].as.list) {
        for (int64_t i = 0; i < call->argv[0].as.list->len; ++i)
            pv_list_push_mut(out.as.list, pv_at(call->argv[0].as.list, i));
    }
    return out;
}

static prpl_val_t pv_member_list_enumerate(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < xs->len; ++i) {
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "index", pv_int(i));
        pv_rec_set_mut(rec.as.rec, "value", pv_at(xs, i));
        pv_list_push_mut(out.as.list, rec);
    }
    return out;
}

static prpl_val_t pv_member_list_zip(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t out = pv_list_new();
    if (call->argc >= 1 && call->argv[0].tag == PV_LIST && call->argv[0].as.list) {
        int64_t n = xs->len < call->argv[0].as.list->len ? xs->len : call->argv[0].as.list->len;
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t pair = pv_list_new();
            pv_list_push_mut(pair.as.list, pv_at(xs, i));
            pv_list_push_mut(pair.as.list, pv_at(call->argv[0].as.list, i));
            pv_list_push_mut(out.as.list, pair);
        }
    }
    return out;
}

static prpl_val_t pv_list_extremum(const pv_method_args *call, bool find_min) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (xs->len == 0)
        return pv_null();

    prpl_val_t best = pv_at(xs, 0);
    for (int64_t i = 1; i < xs->len; ++i) {
        int cmp = pv_cmp_raw(pv_at(xs, i), best);
        if ((find_min && cmp < 0) || (!find_min && cmp > 0))
            best = pv_at(xs, i);
    }
    return best;
}

static prpl_val_t pv_member_list_min(const pv_method_args *call) {
    return pv_list_extremum(call, true);
}

static prpl_val_t pv_member_list_max(const pv_method_args *call) {
    return pv_list_extremum(call, false);
}

static prpl_val_t pv_member_list_join(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    prpl_val_t sep = call->argc >= 1 ? pv_as_text_value(call->argv[0]) : pv_text("");
    size_t bytes = pv_text_bytes(sep);
    prpl_sbuf_t sb = {NULL, 0, 0};
    for (int64_t i = 0; i < xs->len; ++i) {
        if (i > 0)
            sb_append_n(&sb, sep.as.s, bytes);
        pv_fmt_into(&sb, pv_at(xs, i), false);
    }
    return pv_text_n(sb.data, sb.len);
}

static prpl_val_t pv_member_list_contains(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (call->argc < 1)
        return pv_null();
    return pv_bool(pv_list_position(xs, call->argv[0]) >= 0);
}

static prpl_val_t pv_member_list_index_of(const pv_method_args *call) {
    prpl_vlist_t *xs = call->receiver.as.list;
    if (call->argc < 1)
        return pv_null();
    return pv_int(pv_list_position(xs, call->argv[0]));
}

static prpl_val_t pv_member_list_sum(const pv_method_args *call) {
    return pv_invoke_sum(&(pv_builtin_args){1, &call->receiver, call->line});
}

static prpl_val_t pv_member_text_chars(const pv_method_args *call) {
    return pv_attr(call->receiver, "chars");
}

static prpl_val_t pv_member_text_lines(const pv_method_args *call) {
    return pv_attr(call->receiver, "lines");
}

static prpl_val_t pv_member_text_upper(const pv_method_args *call) {
    return pv_change_case(call->receiver, true);
}

static prpl_val_t pv_member_text_lower(const pv_method_args *call) {
    return pv_change_case(call->receiver, false);
}

static prpl_val_t pv_unary_method(const pv_builtin_args *call, prpl_tag_t tag, pv_member_fn fn) {
    if (call->argc != 1 || call->argv[0].tag != tag)
        return pv_null();
    return fn(&(pv_method_args){.receiver = call->argv[0], .line = call->line});
}

static prpl_val_t pv_invoke_min(const pv_builtin_args *call) {
    return pv_unary_method(call, PV_LIST, pv_member_list_min);
}

static prpl_val_t pv_invoke_max(const pv_builtin_args *call) {
    return pv_unary_method(call, PV_LIST, pv_member_list_max);
}

static prpl_val_t pv_invoke_upper(const pv_builtin_args *call) {
    return pv_unary_method(call, PV_TEXT, pv_member_text_upper);
}

static prpl_val_t pv_invoke_lower(const pv_builtin_args *call) {
    return pv_unary_method(call, PV_TEXT, pv_member_text_lower);
}

static prpl_val_t pv_member_text_trim(const pv_method_args *call) {
    const char *s = call->receiver.as.s;
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r')
        s++;
    size_t l = pv_text_bytes(call->receiver) - (size_t)(s - call->receiver.as.s);
    while (l > 0 && (s[l - 1] == ' ' || s[l - 1] == '\t' || s[l - 1] == '\n' || s[l - 1] == '\r'))
        l--;
    return pv_text_segment(s, l);
}

static prpl_val_t pv_member_text_contains(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t sub = pv_as_text_value(call->argv[0]);
    const char *start = call->receiver.as.s;
    return pv_bool(pv_find_text(start, start + pv_text_bytes(call->receiver), sub.as.s,
                                pv_text_bytes(sub)) != NULL);
}

static prpl_val_t pv_member_text_starts_with(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t pre = pv_as_text_value(call->argv[0]);
    size_t n = pv_text_bytes(pre);
    return pv_bool(n <= pv_text_bytes(call->receiver) && !memcmp(call->receiver.as.s, pre.as.s, n));
}

static prpl_val_t pv_member_text_ends_with(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    prpl_val_t suf = pv_as_text_value(call->argv[0]);
    size_t sl = pv_text_bytes(call->receiver), n = pv_text_bytes(suf);
    return pv_bool(n <= sl && !memcmp(call->receiver.as.s + sl - n, suf.as.s, n));
}

static prpl_val_t pv_member_text_split(const pv_method_args *call) {
    if (call->argc < 1)
        return pv_null();
    return pv_text_split_raw(call->receiver, pv_as_text_value(call->argv[0]));
}

static prpl_val_t pv_member_text_replace(const pv_method_args *call) {
    if (call->argc < 2)
        return pv_null();
    return pv_text_replace(call->receiver, pv_as_text_value(call->argv[0]),
                           pv_as_text_value(call->argv[1]));
}

static prpl_val_t pv_member_text_slice(const pv_method_args *call) {
    prpl_val_t lo = call->argc > 0 ? call->argv[0] : pv_null();
    prpl_val_t hi = call->argc > 1 ? call->argv[1] : pv_null();
    return pv_text_method_slice(call->receiver, lo, hi);
}

static prpl_val_t pv_member_text_repeat(const pv_method_args *call) {
    int64_t n = pv_positive_arg(call->argc, call->argv, 0);
    size_t width = pv_text_bytes(call->receiver);
    if (!n || !width)
        return pv_text("");
    if ((uint64_t)n > UINT32_MAX / width || (uint64_t)n > PTRDIFF_MAX / width) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, call->line);
        return pv_null();
    }
    size_t bytes = width * (size_t)n;
    int saved = prpl_allocation_site(call->line);
    char *data = (char *)prpl_rt_alloc_raw(bytes + 1);
    prpl_allocation_site(saved);
    if (!data || g_prpl_in_fault)
        return pv_null();
    memcpy(data, call->receiver.as.s, width);
    for (size_t used = width; used < bytes;) {
        size_t copy = used < bytes - used ? used : bytes - used;
        memcpy(data + used, data, copy);
        used += copy;
    }
    data[bytes] = 0;
    return pv_text_n(data, bytes);
}

static prpl_val_t pv_member_text_chunks(const pv_method_args *call) {
    int64_t n = pv_positive_arg(call->argc, call->argv, 1);
    prpl_val_t out = pv_list_new();
    const unsigned char *p = (const unsigned char *)call->receiver.as.s;
    const unsigned char *end = p + pv_text_bytes(call->receiver);
    while (p < end) {
        const unsigned char *start = p;
        int64_t cnt = 0;
        while (p < end && cnt < n) {
            size_t clen = prpl_utf8_width(p);
            p += clen;
            cnt++;
        }
        size_t bytes = (size_t)(p - start);
        char *buf = (char *)prpl_rt_alloc(bytes + 1);
        memcpy(buf, start, bytes);
        buf[bytes] = '\0';
        pv_list_push_mut(out.as.list, pv_text_n(buf, bytes));
    }
    return out;
}

static prpl_val_t pv_member_text_reverse(const pv_method_args *call) {
    prpl_val_t chars = pv_attr(call->receiver, "chars");
    prpl_sbuf_t sb = {NULL, 0, 0};
    if (chars.tag == PV_LIST && chars.as.list) {
        for (int64_t i = chars.as.list->len - 1; i >= 0; --i)
            pv_fmt_into(&sb, pv_at(chars.as.list, i), false);
    }
    return pv_text_n(sb.data, sb.len);
}

static prpl_val_t pv_method_int(prpl_val_t recv, const char *method, int argc,
                                const prpl_val_t *argv) {
    if (strcmp(method, "min") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
        return pv_int(recv.as.i < argv[0].as.i ? recv.as.i : argv[0].as.i);
    }
    if (strcmp(method, "max") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
        return pv_int(recv.as.i > argv[0].as.i ? recv.as.i : argv[0].as.i);
    }
    if (strcmp(method, "clamp") == 0 && argc >= 2) {
        int64_t x = recv.as.i;
        if (x < argv[0].as.i)
            x = argv[0].as.i;
        if (x > argv[1].as.i)
            x = argv[1].as.i;
        return pv_int(x);
    }
    if (strcmp(method, "to_text") == 0)
        return pv_text(pv_to_str(recv));
    if (strcmp(method, "to_float") == 0)
        return pv_float((double)recv.as.i);
    return pv_null();
}

static prpl_val_t pv_method_float(prpl_val_t recv, const char *method, int argc,
                                  const prpl_val_t *argv) {
    if (strcmp(method, "sqrt") == 0)
        return pv_float(sqrt(recv.as.f));
    if (strcmp(method, "min") == 0 && argc >= 1) {
        double o = pv_numeric_value(argv[0]);
        return pv_float(recv.as.f < o ? recv.as.f : o);
    }
    if (strcmp(method, "max") == 0 && argc >= 1) {
        double o = pv_numeric_value(argv[0]);
        return pv_float(recv.as.f > o ? recv.as.f : o);
    }
    if (strcmp(method, "clamp") == 0 && argc >= 2) {
        double x = recv.as.f;
        double lo = pv_numeric_value(argv[0]);
        double hi = pv_numeric_value(argv[1]);
        if (x < lo)
            x = lo;
        if (x > hi)
            x = hi;
        return pv_float(x);
    }
    if (strcmp(method, "to_int") == 0)
        return pv_int((int64_t)recv.as.f);
    if (strcmp(method, "to_text") == 0)
        return pv_text(pv_to_str(recv));
    return pv_null();
}

static prpl_val_t pv_method_record(prpl_val_t recv, const char *method, int argc,
                                   const prpl_val_t *argv) {
    if (strcmp(method, "entries") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < recv.as.rec->len; ++i) {
            prpl_val_t ent = pv_rec_new();
            pv_rec_set_mut(ent.as.rec, "key", pv_text(recv.as.rec->entries[i].key));
            pv_rec_set_mut(ent.as.rec, "value", recv.as.rec->entries[i].val);
            pv_list_push_mut(out.as.list, ent);
        }
        return out;
    }
    if (strcmp(method, "has") == 0 && argc >= 1) {
        return pv_bool(pv_record_lookup(recv.as.rec, pv_to_str(argv[0])) != NULL);
    }
    if (strcmp(method, "get") == 0 && argc >= 1) {
        const prpl_val_t *item = pv_record_lookup(recv.as.rec, pv_to_str(argv[0]));
        if (item)
            return *item;
        return argc >= 2 ? argv[1] : pv_null();
    }
    if (strcmp(method, "merge") == 0 && argc >= 1) {
        prpl_val_t out = pv_clone(recv);
        pv_rec_spread_mut(out.as.rec, argv[0]);
        return out;
    }
    prpl_val_t fn_field = pv_rec_get_field(recv, method);
    if (fn_field.tag == PV_FN && fn_field.as.cl.fn) {
        return pv_call_val(fn_field, argc, argv);
    }
    return pv_null();
}

static inline prpl_val_t pv_method_bool(prpl_val_t recv, const char *method) {
    if (strcmp(method, "to_int") == 0)
        return pv_int(recv.as.b ? 1 : 0);
    if (strcmp(method, "to_text") == 0)
        return pv_text(pv_bool_text(recv.as.b));
    return pv_null();
}

static inline prpl_val_t pv_method(const pv_method_args *call, const char *method,
                                   pv_member_fn list, pv_member_fn text) {
    prpl_val_t recv = call->receiver;
    int argc = call->argc;
    const prpl_val_t *argv = call->argv;
    if (strcmp(method, "fmt") == 0)
        return pv_format_with_spec(recv, argc > 0 ? pv_to_str(argv[0]) : "");
    if (recv.tag == PV_LIST && recv.as.list && list)
        return list(call);
    if (recv.tag == PV_TEXT && text)
        return text(call);
    if (recv.tag == PV_INT)
        return pv_method_int(recv, method, argc, argv);
    if (recv.tag == PV_FLOAT)
        return pv_method_float(recv, method, argc, argv);
    if (recv.tag == PV_BOOL)
        return pv_method_bool(recv, method);
    if (recv.tag == PV_REC && recv.as.rec)
        return pv_method_record(recv, method, argc, argv);
    return pv_null();
}

static inline prpl_val_t pv_min2(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return a.as.i <= b.as.i ? a : b;
    if (a.tag == PV_TEXT && b.tag == PV_TEXT)
        return strcmp(pv_to_str(a), pv_to_str(b)) <= 0 ? a : b;
    return pv_numeric_value(a) <= pv_numeric_value(b) ? a : b;
}

static inline prpl_val_t pv_max2(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_INT && b.tag == PV_INT)
        return a.as.i >= b.as.i ? a : b;
    if (a.tag == PV_TEXT && b.tag == PV_TEXT)
        return strcmp(pv_to_str(a), pv_to_str(b)) >= 0 ? a : b;
    return pv_numeric_value(a) >= pv_numeric_value(b) ? a : b;
}
