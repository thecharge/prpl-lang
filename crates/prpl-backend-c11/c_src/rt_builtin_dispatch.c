static prpl_val_t pv_builtin_crc32(int argc, const prpl_val_t *argv) {
    uint32_t crc = (argc > 0 && argv[0].tag == PV_INT ? (uint32_t)argv[0].as.i : 0u) ^ 0xFFFFFFFFu;
    if (argc > 1 && argv[1].tag == PV_LIST && argv[1].as.list) {
        int64_t limit = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : argv[1].as.list->len;
        if (limit > argv[1].as.list->len)
            limit = argv[1].as.list->len;
        for (int64_t i = 0; i < limit; ++i) {
            uint8_t b = (uint8_t)(pv_at(argv[1].as.list, i).as.i & 0xFF);
            crc ^= (uint32_t)b;
            for (int k = 0; k < 8; ++k) {
                crc = (crc & 1u) ? ((crc >> 1) ^ 0xEDB88320u) : (crc >> 1);
            }
        }
    }
    return pv_int((int64_t)(crc ^ 0xFFFFFFFFu));
}

static prpl_val_t pv_builtin_range(const prpl_val_t *argv, bool inclusive) {
    prpl_val_t out = pv_list_new();
    if (argv[0].tag != PV_INT || argv[1].tag != PV_INT)
        return out;
    int64_t first = argv[0].as.i;
    int64_t last = argv[1].as.i;
    if (first > last)
        return out;
    uint64_t count = (uint64_t)last - (uint64_t)first;
    if (count > (uint64_t)INT64_MAX - (uint64_t)inclusive) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return pv_null();
    }
    if (!pv_charge_list_allocation((int64_t)count + inclusive, sizeof(prpl_val_t)))
        return pv_null();
    for (int64_t value = first; value < last; ++value)
        pv_list_push_mut(out.as.list, pv_int(value));
    if (inclusive && first <= last)
        pv_list_push_mut(out.as.list, pv_int(last));
    return out;
}

/* Generated calls select a built-in directly, allowing unused operations to be stripped. */
typedef struct {
    int argc;
    const prpl_val_t *argv;
    int line;
} pv_builtin_args;

static prpl_val_t pv_invoke_len(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_LIST && argv[0].as.list)
        return pv_int(argv[0].as.list->len);
    if (argv[0].tag == PV_TEXT)
        return pv_int((int64_t)prpl_utf8_len(argv[0].as.s));
    if (argv[0].tag == PV_REC && argv[0].as.rec)
        return pv_int(argv[0].as.rec->len);
    return pv_int(0);
}

static prpl_val_t pv_invoke_byte_len(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (!(argv[0].tag == PV_TEXT))
        return pv_null();
    return pv_int((int64_t)strlen(argv[0].as.s));
}

static prpl_val_t pv_invoke_div(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int line = call->line;
    return pv_int(prpl_div_i64(argv[0].as.i, argv[1].as.i, line));
}

static prpl_val_t pv_invoke_decimal(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_dec("0");
    return pv_dec_val_cast(call->argv[0], call->line, true);
}

static prpl_val_t pv_invoke_float(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_INT)
        return pv_float((double)argv[0].as.i);
    if (argv[0].tag == PV_QTY)
        return pv_float(argv[0].as.qty.val);
    if (argv[0].tag == PV_FLOAT)
        return argv[0];
    if (argv[0].tag == PV_DECIMAL || argv[0].tag == PV_TEXT)
        return pv_float(strtod(argv[0].as.s, NULL));
    return pv_float(0.0);
}

static prpl_val_t pv_checked_float_to_int(double value, int line) {
    if (!(value >= -0x1p63 && value < 0x1p63)) {
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_INVALID_FLOAT, line);
        return pv_null();
    }
    return pv_int((int64_t)value);
}

static prpl_val_t pv_invoke_int(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_INT)
        return argv[0];
    if (argv[0].tag == PV_FLOAT)
        return pv_checked_float_to_int(argv[0].as.f, call->line);
    if (argv[0].tag == PV_BOOL)
        return pv_int(argv[0].as.b);
    if (argv[0].tag == PV_TEXT)
        return pv_int(strtoll(argv[0].as.s, NULL, 10));
    return pv_int(0);
}

static prpl_val_t pv_invoke_text(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_text(pv_to_str(argv[0]));
}

static prpl_val_t pv_invoke_is_ok(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_bool(argv[0].tag != PV_ERR);
}

static prpl_val_t pv_invoke_is_err(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_bool(argv[0].tag == PV_ERR);
}

static prpl_val_t pv_invoke_abs(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int line = call->line;
    if (argv[0].tag == PV_INT) {
        if (argv[0].as.i == INT64_MIN) {
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
            return pv_int(0);
        }
        return pv_int(argv[0].as.i < 0 ? -argv[0].as.i : argv[0].as.i);
    }
    if (argv[0].tag == PV_FLOAT)
        return pv_float(fabs(argv[0].as.f));
    return pv_null();
}

static prpl_val_t pv_invalid_bytes(int line) {
    prpl_fault(PRPL_CODE_F005, PRPL_MSG_INVALID_BYTE_VECTORS, line);
    return pv_null();
}

static bool pv_is_signed_byte(prpl_val_t value) {
    return value.tag == PV_INT && value.as.i >= INT8_MIN && value.as.i <= INT8_MAX;
}

PRPL_INLINE prpl_val_t pv_byte_product(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag != PV_LIST || b.tag != PV_LIST || !a.as.list || !b.as.list)
        return pv_invalid_bytes(line);
    int64_t n = a.as.list->len;
    if (n != b.as.list->len || n < 0 || n > INT64_MAX / 16384)
        return pv_invalid_bytes(line);
    prpl_val_t total = pv_int(0);
    if (pv_try_packed_sum(&total, a, b, n))
        return total;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t x = pv_at(a.as.list, i), y = pv_at(b.as.list, i);
        if (!pv_is_signed_byte(x) || !pv_is_signed_byte(y))
            return pv_invalid_bytes(line);
        total.as.i += x.as.i * y.as.i;
    }
    return total;
}

static prpl_val_t pv_invoke_dot_i8(const pv_builtin_args *call) {
    if (call->argc != 2)
        return pv_invalid_bytes(call->line);
    return pv_byte_product(call->argv[0], call->argv[1], call->line);
}

static prpl_val_t pv_invoke_norm2_i8(const pv_builtin_args *call) {
    if (call->argc != 1)
        return pv_invalid_bytes(call->line);
    return pv_byte_product(call->argv[0], call->argv[0], call->line);
}

static prpl_val_t pv_invoke_sqrt(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    double x = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
    return pv_float(sqrt(x));
}

static prpl_val_t pv_round_offset(const pv_builtin_args *call, double offset) {
    if (call->argc != 1)
        return pv_null();
    prpl_val_t x = call->argv[0];
    if (x.tag == PV_INT)
        return x;
    if (x.tag != PV_FLOAT)
        return pv_null();
    return pv_checked_float_to_int(floor(x.as.f + offset), call->line);
}

static prpl_val_t pv_invoke_floor(const pv_builtin_args *call) {
    return pv_round_offset(call, 0.0);
}

static prpl_val_t pv_invoke_round(const pv_builtin_args *call) {
    return pv_round_offset(call, 0.5);
}

static prpl_val_t pv_invoke_sum(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int line = call->line;
    if (!(argv[0].tag == PV_LIST && argv[0].as.list))
        return pv_null();
    bool is_f = false;
    int64_t n = argv[0].as.list->len;
    for (int64_t i = 0; i < n; ++i) {
        if (pv_at(argv[0].as.list, i).tag == PV_FLOAT)
            is_f = true;
    }
    if (is_f) {
        double *fs = (double *)prpl_rt_alloc((size_t)(n > 0 ? n : 1) * sizeof(double));
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t it = pv_at(argv[0].as.list, i);
            fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
        }
        return pv_float(pv_tree_sum_f64(fs, n));
    }
    int64_t acc = 0;
    for (int64_t i = 0; i < n; ++i)
        acc = prpl_add_i64(acc, pv_at(argv[0].as.list, i).as.i, line);
    return pv_int(acc);
}

static prpl_val_t pv_invoke_mean(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int line = call->line;
    if (!(argv[0].tag == PV_LIST && argv[0].as.list))
        return pv_null();
    int64_t n = argv[0].as.list->len;
    if (n == 0) {
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_MEAN_OF_EMPTY_LIST, line);
        return pv_float(0.0);
    }
    double *fs = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = pv_at(argv[0].as.list, i);
        fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
    }
    return pv_float(pv_tree_sum_f64(fs, n) / (double)n);
}

static prpl_val_t pv_invoke_sort(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_sort_list(argv[0]);
}

static prpl_val_t pv_invoke_filter(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_STREAM)
        return pv_stream_add_op(argv[0], SOP_FILTER, argv[1], 0);
    if (argv[0].tag == PV_TEXT) {
        prpl_val_t chs = pv_attr(argv[0], "chars");
        prpl_val_t out = pv_list_new();
        if (chs.tag == PV_LIST && chs.as.list) {
            for (int64_t i = 0; i < chs.as.list->len; ++i) {
                prpl_val_t it = pv_at(chs.as.list, i);
                if (pv_truthy(pv_call_val(argv[1], 1, &it)))
                    pv_list_push_mut(out.as.list, it);
            }
        }
        return out;
    }
    if (argv[0].tag == PV_LIST && argv[0].as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
            prpl_val_t it = pv_at(argv[0].as.list, i);
            if (pv_truthy(pv_call_val(argv[1], 1, &it)))
                pv_list_push_mut(out.as.list, it);
        }
        return out;
    }
    return pv_null();
}

static prpl_val_t pv_invoke_map(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_STREAM)
        return pv_stream_add_op(argv[0], SOP_MAP, argv[1], 0);
    if (argv[0].tag == PV_TEXT) {
        prpl_val_t chs = pv_attr(argv[0], "chars");
        prpl_val_t out = pv_list_new();
        if (chs.tag == PV_LIST && chs.as.list) {
            for (int64_t i = 0; i < chs.as.list->len; ++i) {
                prpl_val_t it = pv_at(chs.as.list, i);
                pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
            }
        }
        return out;
    }
    if (argv[0].tag == PV_LIST && argv[0].as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
            prpl_val_t it = pv_at(argv[0].as.list, i);
            pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
        }
        return out;
    }
    return pv_null();
}

static prpl_val_t pv_invoke_take(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int64_t n = argv[1].tag == PV_INT && argv[1].as.i > 0 ? argv[1].as.i : 0;
    if (argv[0].tag == PV_STREAM)
        return pv_stream_add_op(argv[0], SOP_TAKE, pv_null(), n);
    if (argv[0].tag == PV_TEXT) {
        prpl_val_t chs = pv_attr(argv[0], "chars");
        prpl_val_t out = pv_list_new();
        if (chs.tag == PV_LIST && chs.as.list) {
            if (n > chs.as.list->len)
                n = chs.as.list->len;
            for (int64_t i = 0; i < n; ++i)
                pv_list_push_mut(out.as.list, pv_at(chs.as.list, i));
        }
        return out;
    }
    if (argv[0].tag == PV_LIST && argv[0].as.list) {
        if (n > argv[0].as.list->len)
            n = argv[0].as.list->len;
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < n; ++i)
            pv_list_push_mut(out.as.list, pv_at(argv[0].as.list, i));
        return out;
    }
    return pv_null();
}

static prpl_val_t pv_invoke_collect(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_TEXT)
        return pv_attr(argv[0], "chars");
    return pv_stream_collect(argv[0]);
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    (defined(__unix__) || defined(__APPLE__))
static _Thread_local bool (*g_prpl_async_sleep_hook)(int64_t ms) = NULL;
#endif

static prpl_val_t pv_invoke_sleep(const pv_builtin_args *call) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    (defined(__unix__) || defined(__APPLE__))
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    int64_t ms = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    if (ms > 0) {
        if (g_prpl_async_sleep_hook && g_prpl_async_sleep_hook(ms))
            return pv_null();
        struct timespec ts;
        ts.tv_sec = (time_t)(ms / 1000);
        ts.tv_nsec = (long)((ms % 1000) * 1000000L);
        (void)nanosleep(&ts, NULL);
    }
#else
    (void)call;
#endif
    return pv_null();
}

static prpl_val_t pv_invoke_first(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_LIST && argv[0].as.list) {
        return argv[0].as.list->len > 0 ? pv_at(argv[0].as.list, 0) : pv_null();
    }
    if (argv[0].tag == PV_TEXT && argv[0].as.s && argv[0].as.s[0]) {
        const unsigned char *p = (const unsigned char *)argv[0].as.s;
        size_t clen = prpl_utf8_width(p);
        char *buf = (char *)prpl_rt_alloc(clen + 1);
        memcpy(buf, argv[0].as.s, clen);
        buf[clen] = '\0';
        return pv_text(buf);
    }
    return pv_null();
}

static prpl_val_t pv_invoke_range(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_builtin_range(argv, false);
}

static prpl_val_t pv_invoke_range_inc(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return pv_builtin_range(argv, true);
}

static prpl_val_t pv_invoke_fill(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int64_t cnt = argv[0].tag == PV_INT ? argv[0].as.i : 0;
    if (cnt < 0)
        cnt = 0;
    if (!pv_charge_list_allocation(cnt, sizeof(prpl_val_t)))
        return pv_null();
    prpl_val_t out = pv_list_new();
    if (cnt > 0) {
        out.as.list->items = (prpl_val_t *)prpl_rt_alloc((size_t)cnt * sizeof(prpl_val_t));
        if (!out.as.list->items)
            return pv_null();
        out.as.list->cap = cnt;
        out.as.list->len = cnt;
        for (int64_t i = 0; i < cnt; ++i)
            out.as.list->items[i] = argv[1];
    }
    return out;
}

static prpl_val_t pv_invoke_crc32(const pv_builtin_args *call) {
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    return pv_builtin_crc32(argc, argv);
}

static prpl_val_t pv_invoke_matmul(const pv_builtin_args *call) {
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    return pv_builtin_matmul(argc, argv, call->line);
}

static prpl_val_t pv_invoke_read(const pv_builtin_args *call) {
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    return pv_builtin_read(argc, argv);
}

static prpl_val_t pv_invoke_read_lines(const pv_builtin_args *call) {
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    return pv_builtin_read_lines(argc, argv);
}

static prpl_val_t pv_invoke_read_chunks(const pv_builtin_args *call) {
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    return pv_builtin_read_chunks(argc, argv);
}

static prpl_val_t pv_invoke_now(const pv_builtin_args *call) {
    (void)call;
    return pv_int(pv_monotonic_now_ns() / INT64_C(1000000000));
}

static prpl_val_t pv_invoke_alloc_bytes(const pv_builtin_args *call) {
    (void)call;
    return pv_int(g_prpl_allocated_bytes);
}

static prpl_val_t pv_invoke_now_ns(const pv_builtin_args *call) {
    (void)call;
    return pv_int(pv_monotonic_now_ns());
}

static prpl_val_t pv_invoke_now_ms(const pv_builtin_args *call) {
    (void)call;
    return pv_int(pv_monotonic_now_ns() / INT64_C(1000000));
}

#ifndef PRPL_WASM_NO_FS
static prpl_val_t pv_write_durable(const pv_builtin_args *call) {
    const prpl_val_t *args = call->argv;
    if (call->argc != 3 || args[2].tag != PV_TEXT)
        return pv_err("IoError", PRPL_MSG_INVALID_WRITE_MODE);
    const char *path = pv_to_str(args[0]);
    bool saved;
    if (!strcmp(args[2].as.s, PRPL_ATOMIC_WRITE))
        saved = prpl_write_atomic(path, pv_to_str(args[1]));
#if (defined(__unix__) || defined(__APPLE__) || defined(__wasm__)) && !defined(PRPL_WASM_NO_FS) && \
    !defined(PRPL_EMBEDDED_NO_STD)
    else if (!strcmp(args[2].as.s, PRPL_ATOMIC_LINES))
        saved = prpl_atomic_lines(path, args[1]);
#endif
    else if (!strcmp(args[2].as.s, PRPL_REMOVE_WRITE) && args[1].tag == PV_TEXT && !*args[1].as.s)
        saved = prpl_remove_durable(path);
    else
        return pv_err("IoError", PRPL_MSG_INVALID_WRITE_MODE);
    return saved ? pv_bool(true) : pv_err("IoError", PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
}
#endif

static prpl_val_t pv_invoke_write(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
#ifdef PRPL_WASM_NO_FS
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    const prpl_val_t *argv = call->argv;
    if (argv[1].tag == PV_ERR)
        return argv[1];
    if (call->argc > 2)
        return pv_write_durable(call);
    FILE *fp = fopen(pv_to_str(argv[0]), "wb");
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
    const char *s = pv_to_str(argv[1]);
    size_t len = strlen(s);
    bool complete = fwrite(s, 1, len, fp) == len;
    if (fclose(fp) != 0 || !complete)
        return pv_err("IoError", PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
    return pv_bool(true);
#endif
}

static prpl_val_t pv_invoke_env(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    const char *ev = getenv(pv_to_str(argv[0]));
    return ev ? pv_text(prpl_rt_strdup(ev)) : pv_null();
}

static prpl_val_t pv_invoke_any(const pv_builtin_args *call) {
    (void)call;
    return pv_int(0);
}
