static int64_t pv_monotonic_now_ns(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0) {
        return (int64_t)ts.tv_sec * INT64_C(1000000000) + (int64_t)ts.tv_nsec;
    }
#endif
    return 0;
}

static prpl_val_t pv_stream_add_op(prpl_val_t s, prpl_sop_kind_t kind, prpl_val_t fn, int64_t n) {
    if (s.tag != PV_STREAM || !s.as.stream)
        return s;
    prpl_stream_op_t *op = (prpl_stream_op_t *)prpl_rt_alloc(sizeof(prpl_stream_op_t));
    op->kind = kind;
    op->fn = fn;
    op->remaining = n;
    if (!s.as.stream->ops_head) {
        s.as.stream->ops_head = op;
        s.as.stream->ops_tail = op;
    } else {
        s.as.stream->ops_tail->next = op;
        s.as.stream->ops_tail = op;
    }
    return s;
}

// A stream value is a recipe. Only the traversal owns a mutable program
// counter, locals and take counters. The recipe retains the original arguments.
static prpl_val_t pv_stream_copy(prpl_val_t source, bool open) {
    if (source.tag != PV_STREAM || !source.as.stream)
        return source;
    prpl_vstream_t *st = source.as.stream;
    void *frame = st->frame;
    if (open && st->promote_fields) {
        frame = prpl_rt_alloc_raw(st->frame_bytes);
        memcpy(frame, st->frame, st->frame_bytes);
    }
    prpl_val_t copy = pv_stream_new(frame, st->frame_bytes, st->promote_fields, st->step);
    for (prpl_stream_op_t *op = st->ops_head; op; op = op->next)
        pv_stream_add_op(copy, op->kind, op->fn, op->remaining);
    return copy;
}

static prpl_val_t pv_stream_open(prpl_val_t source) {
    if (source.tag == PV_ERR && source.as.err) {
        prpl_fault(PRPL_CODE_F003,
                   source.as.err->msg ? source.as.err->msg : PRPL_MSG_CANNOT_READ_FILE, 0);
        return pv_null();
    }
    if (source.tag != PV_STREAM || !source.as.stream)
        return source;
    if (!source.as.stream->promote_fields && !source.as.stream->ops_head)
        return source;
    return pv_stream_copy(source, true);
}

static void pv_stream_finish(prpl_val_t cursor) {
    if (cursor.tag != PV_STREAM || !cursor.as.stream)
        return;
    prpl_vstream_t *st = cursor.as.stream;
    if (st->promote_fields && st->step)
        st->step(st->frame, NULL);
}

static bool pv_stream_has_quota(const prpl_vstream_t *st) {
    for (const prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
        if (op->kind == SOP_TAKE && op->remaining <= 0)
            return false;
    }
    return true;
}

static bool pv_stream_transform(prpl_stream_op_t *op, prpl_val_t *item) {
    for (; op && !g_prpl_in_fault; op = op->next) {
        if (op->kind == SOP_FILTER) {
            if (!pv_truthy(pv_call_val(op->fn, 1, item)))
                return false;
        } else if (op->kind == SOP_MAP) {
            *item = pv_call_val(op->fn, 1, item);
        } else if (op->kind == SOP_TAKE) {
            op->remaining--;
        }
    }
    return !g_prpl_in_fault;
}

static bool pv_stream_next(prpl_vstream_t *st, prpl_val_t *out) {
    if (!st || !st->step)
        return false;
    while (!g_prpl_in_fault && pv_stream_has_quota(st)) {
        prpl_val_t cur;
        if (!st->step(st->frame, &cur))
            return false;
        if (pv_stream_transform(st->ops_head, &cur)) {
            *out = cur;
            return true;
        }
    }
    return false;
}

static void pv_stream_drain(prpl_val_t cursor, prpl_vlist_t *dst) {
    if (cursor.tag != PV_STREAM || !cursor.as.stream)
        return;
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    prpl_enter_frame(&guard);
    if (setjmp(guard.jb) == 0) {
        prpl_val_t item;
        while (pv_stream_next(cursor.as.stream, &item)) {
            if (dst)
                pv_list_push_mut(dst, item);
        }
    }
    g_prpl_unwind = guard.prev;
    pv_stream_finish(cursor);
    if (g_prpl_in_fault)
        prpl_rethrow_fault();
}

static prpl_val_t pv_stream_collect(prpl_val_t s) {
    if (s.tag == PV_LIST)
        return s;
    prpl_val_t out = pv_list_new();
    pv_stream_drain(pv_stream_open(s), out.as.list);
    return out;
}

/* Split at the largest power of two below n, so partial right blocks are
   merged last, exactly as in the paired 4096-element reduction tree. */
static double pv_tree_sum_range(const double *values, const prpl_vlist_t *list, int64_t start,
                                int64_t n) {
    if (n > 4096) {
        int64_t left = 4096;
        while (left <= (n - 1) / 2)
            left *= 2;
        double first = pv_tree_sum_range(values, list, start, left);
        return first + pv_tree_sum_range(values, list, start + left, n - left);
    }
    double sum = 0.0;
    if (values) {
        for (int64_t i = 0; i < n; ++i)
            sum += values[start + i];
    } else {
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t item = pv_at(list, start + i);
            if (item.tag == PV_QTY)
                sum += item.as.qty.val;
            else if (item.tag == PV_FLOAT)
                sum += item.as.f;
            else
                sum += (double)item.as.i;
        }
    }
    return sum;
}

static double pv_tree_sum_f64(const double *vals, int64_t n) {
    return pv_tree_sum_range(vals, NULL, 0, n);
}

static prpl_val_t pv_make_mem_full(int64_t needed, int64_t limit) {
    prpl_val_t args[2] = {pv_int(needed), pv_int(limit)};
    return pv_enum_new("MemoryError", "Full", 2, args);
}

static bool pv_next_window(prpl_vstream_t *st, prpl_val_t *out) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    if (st && !st->ops_head && st->step == pv_file_chunks_step)
        return pv_file_window(st->frame, out, true);
#endif
    return pv_stream_next(st, out);
}
