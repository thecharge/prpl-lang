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
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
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
        return pv_int((int64_t)pv_text_scalars(argv[0]));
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
    return pv_int((int64_t)pv_text_bytes(argv[0]));
}

static prpl_val_t pv_invoke_div(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    int line = call->line;
    if (pv_integer_pair(argv[0], argv[1]))
        return pv_word_dynamic(argv[0], argv[1], PRPL_WORD_DIV, line);
    if (argv[0].tag != PV_INT || argv[1].tag != PV_INT)
        return pv_word_failure(PRPL_MSG_EXPECTED_INT, line);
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
    if (argv[0].tag == PV_TEXT && !pv_contains_zero(argv[0]))
        return pv_int(strtoll(argv[0].as.s, NULL, 10));
    return pv_int(0);
}

static prpl_val_t pv_invoke_text(const pv_builtin_args *call) {
    if (call->argc < 1)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    return argv[0].tag == PV_TEXT ? pv_text_n(argv[0].as.s, pv_text_bytes(argv[0]))
                                  : pv_text(pv_to_str(argv[0]));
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

static bool pv_reduction_compatible(prpl_val_t first, prpl_val_t item) {
    if (first.tag != PV_QTY)
        return item.tag == PV_FLOAT || item.tag == PV_INT;
    if (item.tag != PV_QTY)
        return false;
    prpl_qty_t a = first.as.qty, b = item.as.qty;
    return a.m == b.m && a.s == b.s && a.kg == b.kg && a.a == b.a && a.rad == b.rad;
}

static prpl_val_t pv_reduce_numbers(const pv_builtin_args *call, bool mean) {
    if (call->argc < 1 || call->argv[0].tag != PV_LIST || !call->argv[0].as.list) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_REDUCTION_INPUTS, call->line);
        return pv_null();
    }
    const prpl_vlist_t *items = call->argv[0].as.list;
    int64_t n = items->len;
    if (!n) {
        if (mean)
            prpl_fault(PRPL_CODE_F004, PRPL_MSG_MEAN_OF_EMPTY_LIST, call->line);
        return pv_int(0);
    }
    prpl_val_t first = pv_at(items, 0);
    bool integers = !mean && first.tag == PV_INT;
    int64_t total = 0;
    for (int64_t i = 0; i < n; i++) {
        prpl_val_t item = pv_at(items, i);
        if (!pv_reduction_compatible(first, item) || (integers && item.tag != PV_INT)) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_REDUCTION_INPUTS, call->line);
            return pv_null();
        }
        if (integers)
            total = prpl_add_i64(total, item.as.i, call->line);
    }
    if (integers)
        return pv_int(total);
    double sum = pv_tree_sum_range(NULL, items, 0, n);
    if (mean)
        sum /= (double)n;
    if (first.tag == PV_QTY) {
        first.as.qty.val = sum;
        return first;
    }
    return pv_float(sum);
}

static prpl_val_t pv_invoke_sum(const pv_builtin_args *call) {
    return pv_reduce_numbers(call, false);
}

static prpl_val_t pv_invoke_mean(const pv_builtin_args *call) {
    return pv_reduce_numbers(call, true);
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
        return pv_stream_add_op(pv_stream_copy(argv[0], false), SOP_FILTER, argv[1], 0);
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

static prpl_val_t pv_map_list_inplace(prpl_val_t list_val, prpl_val_t fn) {
    prpl_vlist_t *l = list_val.as.list;
    int64_t n = l->len;
    if (pv_list_wide(l) && l->integers) {
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t it = pv_int(l->integers->values[i]);
            prpl_val_t res = pv_call_val(fn, 1, &it);
            if (res.tag != PV_INT) {
                prpl_val_t out = pv_list_new();
                for (int64_t j = 0; j < i; ++j)
                    pv_list_push_mut(out.as.list, pv_int(l->integers->values[j]));
                pv_list_push_mut(out.as.list, res);
                for (int64_t j = i + 1; j < n; ++j) {
                    prpl_val_t nxt = pv_int(l->integers->values[j]);
                    pv_list_push_mut(out.as.list, pv_call_val(fn, 1, &nxt));
                }
                return out;
            }
            l->integers->values[i] = res.as.i;
        }
        return list_val;
    }
    if (l->numbers) {
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t it = pv_float(l->numbers[i]);
            prpl_val_t res = pv_call_val(fn, 1, &it);
            if (res.tag != PV_FLOAT) {
                prpl_val_t out = pv_list_new();
                for (int64_t j = 0; j < i; ++j)
                    pv_list_push_mut(out.as.list, pv_float(l->numbers[j]));
                pv_list_push_mut(out.as.list, res);
                for (int64_t j = i + 1; j < n; ++j) {
                    prpl_val_t nxt = pv_float(l->numbers[j]);
                    pv_list_push_mut(out.as.list, pv_call_val(fn, 1, &nxt));
                }
                return out;
            }
            l->numbers[i] = res.as.f;
        }
        return list_val;
    }
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = pv_at(l, i);
        pv_list_push_mut(out.as.list, pv_call_val(fn, 1, &it));
    }
    return out;
}

static prpl_val_t pv_invoke_map(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    const prpl_val_t *argv = call->argv;
    if (argv[0].tag == PV_STREAM)
        return pv_stream_add_op(pv_stream_copy(argv[0], false), SOP_MAP, argv[1], 0);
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
        if (!argv[0].as.list->shared && !argv[0].as.list->indexed)
            return pv_map_list_inplace(argv[0], argv[1]);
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
        return pv_stream_add_op(pv_stream_copy(argv[0], false), SOP_TAKE, pv_null(), n);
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
        struct timespec rem;
        rem.tv_sec = (time_t)(ms / 1000);
        rem.tv_nsec = (long)((ms % 1000) * 1000000L);
        while (nanosleep(&rem, &rem) == -1 && errno == EINTR) {
        }
    }
#elif !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&         \
    defined(_WIN32)
    const prpl_val_t *argv = call->argv;
    int argc = call->argc;
    int64_t ms = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    while (ms > 0) {
        DWORD chunk = (uint64_t)ms > (uint64_t)UINT32_MAX ? (DWORD)UINT32_MAX : (DWORD)ms;
        Sleep(chunk);
        ms -= (int64_t)chunk;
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

static prpl_val_t pv_range_at(const pv_builtin_args *call, bool inclusive) {
    if (call->argc < 2)
        return pv_null();
    int saved = prpl_allocation_site(call->line);
    prpl_val_t out = pv_builtin_range(call->argv, inclusive);
    prpl_allocation_site(saved);
    return out;
}

static prpl_val_t pv_invoke_range(const pv_builtin_args *call) { return pv_range_at(call, false); }

static prpl_val_t pv_invoke_range_inc(const pv_builtin_args *call) {
    return pv_range_at(call, true);
}

#if !defined(PRPL_FIXED_SLAB) && !defined(__wasm__)
static prpl_val_t pv_fill_int(int64_t cnt, int64_t val) {
    uint8_t pk = pv_pack_kind_for_int(val);
    if (pk != PRPL_WIDE) {
        size_t w = (size_t)pv_packed_width(pk);
        if (!pv_charge_list_allocation(cnt, w))
            return pv_null();
        void *buf = prpl_rt_alloc_raw(((size_t)cnt * w + 15u) & ~(size_t)15u);
        if (!buf)
            return pv_null();
        if (val == 0)
            memset(buf, 0, (size_t)cnt * w);
        else
            for (int64_t i = 0; i < cnt; ++i)
                pv_pack_write_slot(buf, pk, i, val);
        prpl_val_t out = pv_list_new();
        out.as.list->packing = pk;
        out.as.list->packed = buf;
        out.as.list->len = out.as.list->cap = cnt;
        return out;
    }
    if (!pv_charge_list_allocation(cnt, sizeof(int64_t)))
        return pv_null();
    size_t bytes = ((sizeof(prpl_int_buffer) + (size_t)cnt * sizeof(int64_t)) + 15u) & ~(size_t)15u;
    prpl_int_buffer *data = (prpl_int_buffer *)prpl_rt_alloc_raw(bytes);
    if (!data)
        return pv_null();
    data->len = data->capacity = cnt;
    for (int64_t i = 0; i < cnt; ++i)
        data->values[i] = val;
    prpl_val_t out = pv_list_new();
    out.as.list->integers = data;
    out.as.list->len = out.as.list->cap = cnt;
    return out;
}

static prpl_val_t pv_fill_float(int64_t cnt, double val) {
    if (!pv_charge_list_allocation(cnt, sizeof(double)))
        return pv_null();
    double *buf = (double *)prpl_rt_alloc_raw((size_t)cnt * sizeof(double));
    if (!buf)
        return pv_null();
    double zero = 0.0;
    if (memcmp(&val, &zero, sizeof(double)) == 0)
        memset(buf, 0, (size_t)cnt * sizeof(double));
    else
        for (int64_t i = 0; i < cnt; ++i)
            buf[i] = val;
    prpl_val_t out = pv_list_new();
    out.as.list->numbers = buf;
    out.as.list->len = out.as.list->cap = cnt;
    return out;
}

static prpl_val_t pv_fill_bool(int64_t cnt, bool val) {
    if (!pv_charge_list_allocation(cnt, 1u))
        return pv_null();
    uint8_t *buf = (uint8_t *)prpl_rt_alloc_raw(((size_t)cnt + 15u) & ~(size_t)15u);
    if (!buf)
        return pv_null();
    memset(buf, val ? 1 : 0, (size_t)cnt);
    prpl_val_t out = pv_list_new();
    out.as.list->packing = PRPL_PACK_BOOL;
    out.as.list->packed = buf;
    out.as.list->len = out.as.list->cap = cnt;
    return out;
}
#endif

static prpl_val_t pv_builtin_fill(const pv_builtin_args *call) {
    if (call->argc < 2)
        return pv_null();
    int64_t cnt = call->argv[0].tag == PV_INT ? call->argv[0].as.i : 0;
    if (cnt <= 0)
        return pv_list_new();
    prpl_val_t init = call->argv[1];
#if !defined(PRPL_FIXED_SLAB) && !defined(__wasm__)
    if (init.tag == PV_INT)
        return pv_fill_int(cnt, init.as.i);
    if (init.tag == PV_FLOAT)
        return pv_fill_float(cnt, init.as.f);
    if (init.tag == PV_BOOL)
        return pv_fill_bool(cnt, init.as.b);
#endif
    if (!pv_charge_list_allocation(cnt, sizeof(prpl_val_t)))
        return pv_null();
    prpl_val_t out = pv_list_new();
    out.as.list->items = (prpl_val_t *)prpl_rt_alloc((size_t)cnt * sizeof(prpl_val_t));
    if (!out.as.list->items)
        return pv_null();
    out.as.list->cap = out.as.list->len = cnt;
    for (int64_t i = 0; i < cnt; ++i)
        out.as.list->items[i] = init;
    return out;
}

static prpl_val_t pv_invoke_fill(const pv_builtin_args *call) {
    int saved = prpl_allocation_site(call->line);
    prpl_val_t out = pv_builtin_fill(call);
    prpl_allocation_site(saved);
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
    size_t len = argv[1].tag == PV_TEXT ? pv_text_bytes(argv[1]) : strlen(s);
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

#ifdef PRPL_TEST_RUNNER
static prpl_val_t pv_json_parse_val_depth(const char **p, int depth);
#endif

#ifdef PRPL_TEST_COVERAGE
/* Only the first visit per thread writes a record. Each record fits in one
 * append, independent of buffered test output and scope arena rewinds. */
static void prpl_test_hit(const char *file, uint64_t slot, int line) {
    const char *path = getenv(PRPL_ENV_TEST_HITS);
    FILE *stream = path ? fopen(path, "ab") : NULL;
    if (stream) {
        uint64_t fields[2] = {strlen(file), slot};
        bool ok = fwrite(fields, sizeof(fields), 1, stream) == 1 &&
                  fwrite(file, 1, (size_t)fields[0], stream) == fields[0];
        if (fclose(stream) == 0 && ok)
            return;
    }
    prpl_fault(PRPL_CODE_F001, PRPL_MSG_COVERAGE_IO, line);
}
#endif

static prpl_val_t pv_invoke_any(const pv_builtin_args *call) {
#ifdef PRPL_TEST_RUNNER
    const char *input = getenv(PRPL_ENV_TEST_INPUTS);
    if (input && call->argc == 1 && call->argv[0].tag == PV_INT) {
        int64_t slot = call->argv[0].as.i;
        prpl_val_t samples = pv_json_parse_val_depth(&input, 0);
        if (samples.tag == PV_LIST && slot >= 0 && slot < samples.as.list->len)
            return pv_at(samples.as.list, slot);
    }
#endif
    prpl_fault(PRPL_CODE_F005, PRPL_MSG_EXPECTED_TEST_INPUT, call->line);
    return pv_null();
}

static inline prpl_utext_t prpl_utext_concat(prpl_utext_t a, prpl_utext_t b) {
    size_t al = a.len > 0 ? (size_t)a.len : 0u;
    size_t bl = b.len > 0 ? (size_t)b.len : 0u;
    char *buf = (char *)prpl_rt_alloc(al + bl + 1u);
    if (al)
        memcpy(buf, a.ptr, al);
    if (bl)
        memcpy(buf + al, b.ptr, bl);
    buf[al + bl] = '\0';
    return (prpl_utext_t){buf, (int64_t)(al + bl)};
}

static inline prpl_utext_t prpl_utext_slice(prpl_utext_t t, int64_t start, int64_t end) {
    prpl_val_t text = pv_text_n(t.ptr, (size_t)t.len);
    return pv_text_view(pv_text_method_slice(text, pv_int(start), pv_int(end)));
}

static inline prpl_uvec_i64_t prpl_uvec_i64_of(int64_t n, const int64_t *items) {
    int64_t *buf = n > 0 ? (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t)) : NULL;
    if (n > 0 && buf && items)
        memcpy(buf, items, (size_t)n * sizeof(int64_t));
    return (prpl_uvec_i64_t){buf, n, NULL, 0};
}

static inline prpl_val_t pv_list_from_uvec_i64(prpl_uvec_i64_t v) {
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < v.len; ++i)
        pv_list_push_mut(out.as.list, pv_int(prpl_uvec_i64_get(v, i)));
    return out;
}
