static prpl_val_t pv_builtin_crc32(int argc, const prpl_val_t *argv) {
    uint32_t crc = (argc > 0 && argv[0].tag == PV_INT ? (uint32_t)argv[0].as.i : 0u) ^ 0xFFFFFFFFu;
    if (argc > 1 && argv[1].tag == PV_LIST && argv[1].as.list) {
        int64_t limit = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : argv[1].as.list->len;
        if (limit > argv[1].as.list->len) limit = argv[1].as.list->len;
        for (int64_t i = 0; i < limit; ++i) {
            uint8_t b = (uint8_t)(argv[1].as.list->items[i].as.i & 0xFF);
            crc ^= (uint32_t)b;
            for (int k = 0; k < 8; ++k) {
                crc = (crc & 1u) ? ((crc >> 1) ^ 0xEDB88320u) : (crc >> 1);
            }
        }
    }
    return pv_int((int64_t)(crc ^ 0xFFFFFFFFu));
}

static prpl_val_t pv_builtin(const char *name, int argc, const prpl_val_t *argv, int line) {
    if (strcmp(name, "len") == 0 && argc >= 1) {
        if (argv[0].tag == PV_LIST && argv[0].as.list) return pv_int(argv[0].as.list->len);
        if (argv[0].tag == PV_TEXT) return pv_int((int64_t)prpl_utf8_len(argv[0].as.s));
        if (argv[0].tag == PV_REC && argv[0].as.rec) return pv_int(argv[0].as.rec->len);
        return pv_int(0);
    }
    if (strcmp(name, "byte_len") == 0 && argc >= 1 && argv[0].tag == PV_TEXT) {
        return pv_int((int64_t)strlen(argv[0].as.s));
    }
    if (strcmp(name, "div") == 0 && argc >= 2) {
        return pv_int(prpl_div_i64(argv[0].as.i, argv[1].as.i, line));
    }
    if (strcmp(name, "float") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) return pv_float((double)argv[0].as.i);
        if (argv[0].tag == PV_FLOAT) return argv[0];
        if (argv[0].tag == PV_TEXT) return pv_float(strtod(argv[0].as.s, NULL));
        return pv_float(0.0);
    }
    if (strcmp(name, "int") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) return argv[0];
        if (argv[0].tag == PV_FLOAT) return pv_int((int64_t)argv[0].as.f);
        if (argv[0].tag == PV_TEXT) return pv_int(strtoll(argv[0].as.s, NULL, 10));
        return pv_int(0);
    }
    if (strcmp(name, "text") == 0 && argc >= 1) return pv_text(pv_to_str(argv[0]));
    if (strcmp(name, "is_ok") == 0 && argc >= 1) return pv_bool(argv[0].tag != PV_ERR);
    if (strcmp(name, "is_err") == 0 && argc >= 1) return pv_bool(argv[0].tag == PV_ERR);
    if (strcmp(name, "abs") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) {
            if (argv[0].as.i == INT64_MIN) { prpl_fault("F002", "whole-number overflow", line); return pv_int(0); }
            return pv_int(argv[0].as.i < 0 ? -argv[0].as.i : argv[0].as.i);
        }
        if (argv[0].tag == PV_FLOAT) return pv_float(fabs(argv[0].as.f));
    }
    if (strcmp(name, "sqrt") == 0 && argc >= 1) {
        double x = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
        return pv_float(sqrt(x));
    }
    if (strcmp(name, "floor") == 0 && argc >= 1) return pv_int((int64_t)floor(argv[0].as.f));
    if (strcmp(name, "round") == 0 && argc >= 1) return pv_int((int64_t)llround(argv[0].as.f));
    if (strcmp(name, "sum") == 0 && argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
        bool is_f = false;
        int64_t n = argv[0].as.list->len;
        for (int64_t i = 0; i < n; ++i) {
            if (argv[0].as.list->items[i].tag == PV_FLOAT) is_f = true;
        }
        if (is_f) {
            double *fs = (double *)prpl_rt_alloc((size_t)(n > 0 ? n : 1) * sizeof(double));
            for (int64_t i = 0; i < n; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
            }
            return pv_float(pv_tree_sum_f64(fs, n));
        }
        int64_t acc = 0;
        for (int64_t i = 0; i < n; ++i) acc = prpl_add_i64(acc, argv[0].as.list->items[i].as.i, line);
        return pv_int(acc);
    }
    if (strcmp(name, "mean") == 0 && argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
        int64_t n = argv[0].as.list->len;
        if (n == 0) { prpl_fault("F004", "mean of empty list", line); return pv_float(0.0); }
        double *fs = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t it = argv[0].as.list->items[i];
            fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
        }
        return pv_float(pv_tree_sum_f64(fs, n) / (double)n);
    }
    if (strcmp(name, "sort") == 0 && argc >= 1) return pv_sort_list(argv[0]);
    if (strcmp(name, "filter") == 0 && argc >= 2) {
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_FILTER, argv[1], 0);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                for (int64_t i = 0; i < chs.as.list->len; ++i) {
                    prpl_val_t it = chs.as.list->items[i];
                    if (pv_truthy(pv_call_val(argv[1], 1, &it))) pv_list_push_mut(out.as.list, it);
                }
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                if (pv_truthy(pv_call_val(argv[1], 1, &it))) pv_list_push_mut(out.as.list, it);
            }
            return out;
        }
    }
    if (strcmp(name, "map") == 0 && argc >= 2) {
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_MAP, argv[1], 0);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                for (int64_t i = 0; i < chs.as.list->len; ++i) {
                    prpl_val_t it = chs.as.list->items[i];
                    pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
                }
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
            }
            return out;
        }
    }
    if (strcmp(name, "take") == 0 && argc >= 2) {
        int64_t n = argv[1].tag == PV_INT && argv[1].as.i > 0 ? argv[1].as.i : 0;
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_TAKE, pv_null(), n);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                if (n > chs.as.list->len) n = chs.as.list->len;
                for (int64_t i = 0; i < n; ++i) pv_list_push_mut(out.as.list, chs.as.list->items[i]);
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            if (n > argv[0].as.list->len) n = argv[0].as.list->len;
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < n; ++i) pv_list_push_mut(out.as.list, argv[0].as.list->items[i]);
            return out;
        }
    }
    if (strcmp(name, "collect") == 0 && argc >= 1) {
        if (argv[0].tag == PV_TEXT) return pv_attr(argv[0], "chars");
        return pv_stream_collect(argv[0]);
    }
    if (strcmp(name, "sleep") == 0) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && (defined(__unix__) || defined(__APPLE__))
        int64_t ms = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
        if (ms > 0) {
            struct timespec ts;
            ts.tv_sec = (time_t)(ms / 1000);
            ts.tv_nsec = (long)((ms % 1000) * 1000000L);
            (void)nanosleep(&ts, NULL);
        }
#endif
        return pv_null();
    }
    if (strcmp(name, "first") == 0 && argc >= 1) {
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            return argv[0].as.list->len > 0 ? argv[0].as.list->items[0] : pv_null();
        }
        if (argv[0].tag == PV_TEXT && argv[0].as.s && argv[0].as.s[0]) {
            const unsigned char *p = (const unsigned char *)argv[0].as.s;
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            char *buf = (char *)prpl_rt_alloc(clen + 1);
            memcpy(buf, argv[0].as.s, clen); buf[clen] = '\0';
            return pv_text(buf);
        }
        return pv_null();
    }
    if (strcmp(name, "range") == 0 && argc >= 2) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = argv[0].as.i; i < argv[1].as.i; ++i) pv_list_push_mut(out.as.list, pv_int(i));
        return out;
    }
    if (strcmp(name, "range_inc") == 0 && argc >= 2) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = argv[0].as.i; i <= argv[1].as.i; ++i) pv_list_push_mut(out.as.list, pv_int(i));
        return out;
    }
    if (strcmp(name, "fill") == 0 && argc >= 2) {
        int64_t cnt = argv[0].tag == PV_INT ? argv[0].as.i : 0;
        if (cnt < 0) cnt = 0;
        prpl_val_t out = pv_list_new();
        if (cnt > 0) {
            out.as.list->items = (prpl_val_t *)prpl_rt_alloc((size_t)cnt * sizeof(prpl_val_t));
            out.as.list->cap = cnt;
            out.as.list->len = cnt;
            for (int64_t i = 0; i < cnt; ++i) out.as.list->items[i] = argv[1];
        }
        return out;
    }
    if (strcmp(name, "crc32") == 0) return pv_builtin_crc32(argc, argv);
    if (strcmp(name, "matmul") == 0) return pv_builtin_matmul(argc, argv);
    if (strcmp(name, "read") == 0) return pv_builtin_read(argc, argv);
    if (strcmp(name, "read_lines") == 0) return pv_builtin_read_lines(argc, argv);
    if (strcmp(name, "read_chunks") == 0) return pv_builtin_read_chunks(argc, argv);
    if (strcmp(name, "now_ns") == 0) return pv_int(pv_monotonic_now_ns());
    if (strcmp(name, "now_ms") == 0) return pv_int(pv_monotonic_now_ns() / INT64_C(1000000));
    if (strcmp(name, "write") == 0 && argc >= 2) {
#ifdef PRPL_WASM_NO_FS
        return pv_err("IoError", "filesystem capability disabled in WASI");
#else
        if (argv[1].tag == PV_ERR)
            return argv[1];
        FILE *fp = fopen(pv_to_str(argv[0]), "wb");
        if (!fp) return pv_err("IoError", "cannot write file");
        const char *s = pv_to_str(argv[1]);
        size_t len = strlen(s);
        bool complete = fwrite(s, 1, len, fp) == len;
        if (fclose(fp) != 0 || !complete)
            return pv_err("IoError", "cannot finish writing file");
        return pv_bool(true);
#endif
    }
    if (strcmp(name, "env") == 0 && argc >= 1) {
        const char *ev = getenv(pv_to_str(argv[0]));
        return ev ? pv_text(prpl_rt_strdup(ev)) : pv_null();
    }
    if (strcmp(name, "any") == 0) return pv_int(0);
    return pv_null();
}

static int64_t pv_resolve_slice_bound(int64_t idx, int64_t len) {
    if (idx >= 0) return idx > len ? len : idx;
    int64_t pos = len + idx;
    return pos < 0 ? 0 : pos;
}

static prpl_val_t pv_text_replace(const char *s, const char *from, const char *to) {
    size_t flen = strlen(from);
    size_t tlen = strlen(to);
    prpl_sbuf_t sb = { NULL, 0, 0 };
    if (flen == 0) {
        sb_append_n(&sb, to, tlen);
        const unsigned char *p = (const unsigned char *)s;
        while (*p) {
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            sb_append_n(&sb, (const char *)p, clen);
            sb_append_n(&sb, to, tlen);
            p += clen;
        }
        return pv_text(sb.data ? sb.data : "");
    }
    const char *p = s;
    for (;;) {
        const char *hit = strstr(p, from);
        if (!hit) { sb_append(&sb, p); break; }
        sb_append_n(&sb, p, (size_t)(hit - p));
        sb_append_n(&sb, to, tlen);
        p = hit + flen;
    }
    return pv_text(sb.data ? sb.data : "");
}

static prpl_val_t pv_text_split_raw(const char *s, const char *sep) {
    size_t slen = strlen(sep);
    prpl_val_t out = pv_list_new();
    if (slen == 0) {
        pv_list_push_mut(out.as.list, pv_text(""));
        const unsigned char *p = (const unsigned char *)s;
        while (*p) {
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            char *ch = (char *)prpl_rt_alloc(clen + 1);
            memcpy(ch, p, clen); ch[clen] = '\0';
            pv_list_push_mut(out.as.list, pv_text(ch));
            p += clen;
        }
        pv_list_push_mut(out.as.list, pv_text(""));
        return out;
    }
    const char *p = s;
    for (;;) {
        const char *hit = strstr(p, sep);
        if (!hit) { pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(p))); break; }
        size_t n = (size_t)(hit - p);
        char *seg = (char *)prpl_rt_alloc(n + 1);
        memcpy(seg, p, n); seg[n] = '\0';
        pv_list_push_mut(out.as.list, pv_text(seg));
        p = hit + slen;
    }
    return out;
}

static prpl_val_t pv_method_list(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv, int line) {
    prpl_vlist_t *xs = recv.as.list;
    if (strcmp(method, "get") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
        int64_t idx = argv[0].as.i < 0 ? xs->len + argv[0].as.i : argv[0].as.i;
        return (idx >= 0 && idx < xs->len) ? xs->items[idx] : pv_null();
    }
    if (strcmp(method, "slice") == 0) {
        int64_t lo = (argc >= 1 && argv[0].tag == PV_INT) ? pv_resolve_slice_bound(argv[0].as.i, xs->len) : 0;
        int64_t hi = (argc >= 2 && argv[1].tag == PV_INT) ? pv_resolve_slice_bound(argv[1].as.i, xs->len) : xs->len;
        if (hi < lo) hi = lo;
        prpl_val_t out = pv_list_new();
        for (int64_t i = lo; i < hi; ++i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "map") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("map", 2, a, line); }
    if (strcmp(method, "filter") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("filter", 2, a, line); }
    if (strcmp(method, "reduce") == 0 && argc >= 2) {
        prpl_val_t acc = argv[0];
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t pair[2] = { acc, xs->items[i] };
            acc = pv_call_val(argv[1], 2, pair);
        }
        return acc;
    }
    if (strcmp(method, "find") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (pv_truthy(pv_call_val(argv[0], 1, &it))) return it;
        }
        return pv_null();
    }
    if (strcmp(method, "some") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (pv_truthy(pv_call_val(argv[0], 1, &it))) return pv_bool(true);
        }
        return pv_bool(false);
    }
    if (strcmp(method, "every") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (!pv_truthy(pv_call_val(argv[0], 1, &it))) return pv_bool(false);
        }
        return pv_bool(true);
    }
    if (strcmp(method, "sort") == 0) return pv_sort_list(recv);
    if (strcmp(method, "reverse") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = xs->len - 1; i >= 0; --i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "unique") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            bool dup = false;
            for (int64_t j = 0; j < out.as.list->len; ++j) {
                if (pv_eq_raw(out.as.list->items[j], xs->items[i])) { dup = true; break; }
            }
            if (!dup) pv_list_push_mut(out.as.list, xs->items[i]);
        }
        return out;
    }
    if (strcmp(method, "take") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("take", 2, a, line); }
    if (strcmp(method, "drop") == 0 && argc >= 1) {
        int64_t n = (argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        prpl_val_t out = pv_list_new();
        for (int64_t i = n; i < xs->len; ++i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "chunk") == 0) {
        int64_t sz = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 1;
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; i += sz) {
            prpl_val_t grp = pv_list_new();
            for (int64_t j = i; j < i + sz && j < xs->len; ++j) pv_list_push_mut(grp.as.list, xs->items[j]);
            pv_list_push_mut(out.as.list, grp);
        }
        return out;
    }
    if (strcmp(method, "flatten") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            if (xs->items[i].tag == PV_LIST && xs->items[i].as.list) {
                for (int64_t j = 0; j < xs->items[i].as.list->len; ++j) pv_list_push_mut(out.as.list, xs->items[i].as.list->items[j]);
            } else {
                pv_list_push_mut(out.as.list, xs->items[i]);
            }
        }
        return out;
    }
    if (strcmp(method, "push") == 0) {
        prpl_val_t out = pv_clone(recv);
        if (argc >= 1) pv_list_push_mut(out.as.list, argv[0]);
        return out;
    }
    if (strcmp(method, "concat") == 0) {
        prpl_val_t out = pv_clone(recv);
        if (argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) pv_list_push_mut(out.as.list, argv[0].as.list->items[i]);
        }
        return out;
    }
    if (strcmp(method, "enumerate") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, "index", pv_int(i));
            pv_rec_set_mut(rec.as.rec, "value", xs->items[i]);
            pv_list_push_mut(out.as.list, rec);
        }
        return out;
    }
    if (strcmp(method, "zip") == 0) {
        prpl_val_t out = pv_list_new();
        if (argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
            int64_t n = xs->len < argv[0].as.list->len ? xs->len : argv[0].as.list->len;
            for (int64_t i = 0; i < n; ++i) {
                prpl_val_t pair = pv_list_new();
                pv_list_push_mut(pair.as.list, xs->items[i]);
                pv_list_push_mut(pair.as.list, argv[0].as.list->items[i]);
                pv_list_push_mut(out.as.list, pair);
            }
        }
        return out;
    }
    if (strcmp(method, "min") == 0 || strcmp(method, "max") == 0) {
        if (xs->len == 0) return pv_null();
        bool find_min = (strcmp(method, "min") == 0);
        prpl_val_t best = xs->items[0];
        for (int64_t i = 1; i < xs->len; ++i) {
            int cmp = pv_cmp_raw(xs->items[i], best);
            if ((find_min && cmp < 0) || (!find_min && cmp > 0)) best = xs->items[i];
        }
        return best;
    }
    if (strcmp(method, "join") == 0) {
        const char *sep = argc >= 1 ? pv_to_str(argv[0]) : "";
        prpl_sbuf_t sb = { NULL, 0, 0 };
        for (int64_t i = 0; i < xs->len; ++i) {
            if (i > 0) sb_append(&sb, sep);
            pv_fmt_into(&sb, xs->items[i], false);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    if (strcmp(method, "contains") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) if (pv_eq_raw(xs->items[i], argv[0])) return pv_bool(true);
        return pv_bool(false);
    }
    if (strcmp(method, "index_of") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) if (pv_eq_raw(xs->items[i], argv[0])) return pv_int(i);
        return pv_int(-1);
    }
    if (strcmp(method, "sum") == 0) return pv_builtin("sum", 1, &recv, line);
    return pv_null();
}

static prpl_val_t pv_method_text(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "chars") == 0 || strcmp(method, "lines") == 0) {
        return pv_attr(recv, method);
    }
    if (strcmp(method, "upper") == 0) {
        char *c = prpl_rt_strdup(recv.as.s);
        for (char *p = c; *p; ++p) if (*p >= 'a' && *p <= 'z') *p = (char)(*p - 32);
        return pv_text(c);
    }
    if (strcmp(method, "lower") == 0) {
        char *c = prpl_rt_strdup(recv.as.s);
        for (char *p = c; *p; ++p) if (*p >= 'A' && *p <= 'Z') *p = (char)(*p + 32);
        return pv_text(c);
    }
    if (strcmp(method, "trim") == 0) {
        const char *s = recv.as.s;
        while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
        size_t l = strlen(s);
        while (l > 0 && (s[l - 1] == ' ' || s[l - 1] == '\t' || s[l - 1] == '\n' || s[l - 1] == '\r')) l--;
        char *out = (char *)prpl_rt_alloc(l + 1);
        memcpy(out, s, l); out[l] = '\0';
        return pv_text(out);
    }
    if (strcmp(method, "contains") == 0 && argc >= 1) {
        return pv_bool(strstr(recv.as.s, pv_to_str(argv[0])) != NULL);
    }
    if (strcmp(method, "starts_with") == 0 && argc >= 1) {
        const char *pre = pv_to_str(argv[0]);
        return pv_bool(strncmp(recv.as.s, pre, strlen(pre)) == 0);
    }
    if (strcmp(method, "ends_with") == 0 && argc >= 1) {
        const char *suf = pv_to_str(argv[0]);
        size_t sl = strlen(recv.as.s), sufl = strlen(suf);
        return pv_bool(sufl <= sl && strcmp(recv.as.s + sl - sufl, suf) == 0);
    }
    if (strcmp(method, "split") == 0 && argc >= 1) {
        return pv_text_split_raw(recv.as.s, pv_to_str(argv[0]));
    }
    if (strcmp(method, "replace") == 0 && argc >= 2) {
        return pv_text_replace(recv.as.s, pv_to_str(argv[0]), pv_to_str(argv[1]));
    }
    if (strcmp(method, "slice") == 0) {
        int64_t len = (int64_t)prpl_utf8_len(recv.as.s);
        int64_t lo = (argc >= 1 && argv[0].tag == PV_INT) ? pv_resolve_slice_bound(argv[0].as.i, len) : 0;
        int64_t hi = (argc >= 2 && argv[1].tag == PV_INT) ? pv_resolve_slice_bound(argv[1].as.i, len) : len;
        if (hi < lo) hi = lo;
        const unsigned char *p = (const unsigned char *)recv.as.s;
        int64_t ci = 0;
        const char *s_ptr = recv.as.s;
        const char *e_ptr = recv.as.s;
        while (*p) {
            if (ci == lo) s_ptr = (const char *)p;
            if (ci == hi) { e_ptr = (const char *)p; break; }
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            p += clen; ci++;
            e_ptr = (const char *)p;
        }
        if (ci == lo) s_ptr = (const char *)p;
        if (lo >= len) return pv_text("");
        size_t n = (size_t)(e_ptr - s_ptr);
        char *out = (char *)prpl_rt_alloc(n + 1);
        memcpy(out, s_ptr, n); out[n] = '\0';
        return pv_text(out);
    }
    if (strcmp(method, "repeat") == 0) {
        int64_t n = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        if (n > 100000) n = 100000;
        size_t sl = strlen(recv.as.s);
        prpl_sbuf_t sb = { NULL, 0, 0 };
        for (int64_t i = 0; i < n; ++i) sb_append_n(&sb, recv.as.s, sl);
        return pv_text(sb.data ? sb.data : "");
    }
    if (strcmp(method, "chunks") == 0) {
        int64_t n = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 1;
        prpl_val_t out = pv_list_new();
        const unsigned char *p = (const unsigned char *)recv.as.s;
        while (*p) {
            const unsigned char *start = p;
            int64_t cnt = 0;
            while (*p && cnt < n) {
                size_t clen = 1;
                if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
                else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
                else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
                p += clen;
                cnt++;
            }
            size_t bytes = (size_t)(p - start);
            char *buf = (char *)prpl_rt_alloc(bytes + 1);
            memcpy(buf, start, bytes);
            buf[bytes] = '\0';
            pv_list_push_mut(out.as.list, pv_text(buf));
        }
        return out;
    }
    if (strcmp(method, "reverse") == 0) {
        prpl_val_t chars = pv_attr(recv, "chars");
        prpl_sbuf_t sb = { NULL, 0, 0 };
        if (chars.tag == PV_LIST && chars.as.list) {
            for (int64_t i = chars.as.list->len - 1; i >= 0; --i) sb_append(&sb, chars.as.list->items[i].as.s);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    return pv_null();
}

static prpl_val_t pv_method(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv, int line) {
    if (recv.tag == PV_LIST && recv.as.list) return pv_method_list(recv, method, argc, argv, line);
    if (recv.tag == PV_TEXT) return pv_method_text(recv, method, argc, argv);
    if (recv.tag == PV_INT) {
        if (strcmp(method, "min") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
            return pv_int(recv.as.i < argv[0].as.i ? recv.as.i : argv[0].as.i);
        }
        if (strcmp(method, "max") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
            return pv_int(recv.as.i > argv[0].as.i ? recv.as.i : argv[0].as.i);
        }
        if (strcmp(method, "clamp") == 0 && argc >= 2) {
            int64_t x = recv.as.i;
            if (x < argv[0].as.i) x = argv[0].as.i;
            if (x > argv[1].as.i) x = argv[1].as.i;
            return pv_int(x);
        }
        if (strcmp(method, "to_text") == 0) return pv_text(pv_to_str(recv));
        if (strcmp(method, "to_float") == 0) return pv_float((double)recv.as.i);
    }
    if (recv.tag == PV_FLOAT) {
        if (strcmp(method, "sqrt") == 0) return pv_float(sqrt(recv.as.f));
        if (strcmp(method, "min") == 0 && argc >= 1) {
            double o = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            return pv_float(recv.as.f < o ? recv.as.f : o);
        }
        if (strcmp(method, "max") == 0 && argc >= 1) {
            double o = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            return pv_float(recv.as.f > o ? recv.as.f : o);
        }
        if (strcmp(method, "clamp") == 0 && argc >= 2) {
            double x = recv.as.f;
            double lo = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            double hi = argv[1].tag == PV_FLOAT ? argv[1].as.f : (double)argv[1].as.i;
            if (x < lo) x = lo;
            if (x > hi) x = hi;
            return pv_float(x);
        }
        if (strcmp(method, "to_int") == 0) return pv_int((int64_t)recv.as.f);
        if (strcmp(method, "to_text") == 0) return pv_text(pv_to_str(recv));
    }
    if (recv.tag == PV_BOOL) {
        if (strcmp(method, "to_int") == 0) return pv_int(recv.as.b ? 1 : 0);
        if (strcmp(method, "to_text") == 0) return pv_text(recv.as.b ? "true" : "false");
    }
    if (recv.tag == PV_REC && recv.as.rec) {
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
            const char *k = pv_to_str(argv[0]);
            for (int64_t i = 0; i < recv.as.rec->len; ++i) if (strcmp(recv.as.rec->entries[i].key, k) == 0) return pv_bool(true);
            return pv_bool(false);
        }
        if (strcmp(method, "get") == 0 && argc >= 1) {
            prpl_val_t f = pv_rec_get_field(recv, pv_to_str(argv[0]));
            return (f.tag == PV_NULL && argc >= 2) ? argv[1] : f;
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
    }
    return pv_null();
}
