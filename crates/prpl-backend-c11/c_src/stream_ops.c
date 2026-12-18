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

static bool pv_stream_next(prpl_vstream_t *st, prpl_val_t *out) {
    if (!st || !st->step)
        return false;
    for (;;) {
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_TAKE && op->remaining <= 0)
                return false;
        }
        prpl_val_t cur;
        if (!st->step(st->frame, &cur))
            return false;
        bool keep = true;
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_FILTER) {
                if (!pv_truthy(pv_call_val(op->fn, 1, &cur))) {
                    keep = false;
                    break;
                }
            } else if (op->kind == SOP_MAP) {
                cur = pv_call_val(op->fn, 1, &cur);
            } else if (op->kind == SOP_TAKE) {
                if (op->remaining <= 0)
                    return false;
                op->remaining--;
            }
        }
        if (keep) {
            *out = cur;
            return true;
        }
    }
}

static prpl_val_t pv_stream_collect(prpl_val_t s) {
    if (s.tag == PV_LIST)
        return s;
    prpl_val_t out = pv_list_new();
    if (s.tag == PV_STREAM && s.as.stream) {
        prpl_val_t item;
        while (pv_stream_next(s.as.stream, &item)) {
            pv_list_push_mut(out.as.list, item);
        }
    }
    return out;
}

static double pv_tree_sum_f64(const double *vals, int64_t n) {
    if (n <= 0)
        return 0.0;
    int64_t nb = (n + 4095) / 4096;
    double *blocks = (double *)prpl_rt_alloc((size_t)nb * sizeof(double));
    for (int64_t b = 0; b < nb; ++b) {
        int64_t start = b * 4096;
        int64_t end = start + 4096;
        if (end > n)
            end = n;
        double acc = 0.0;
        for (int64_t i = start; i < end; ++i)
            acc += vals[i];
        blocks[b] = acc;
    }
    while (nb > 1) {
        int64_t nnb = (nb + 1) / 2;
        for (int64_t i = 0; i < nnb; ++i) {
            if (i * 2 + 1 < nb)
                blocks[i] = blocks[i * 2] + blocks[i * 2 + 1];
            else
                blocks[i] = blocks[i * 2];
        }
        nb = nnb;
    }
    return blocks[0];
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
