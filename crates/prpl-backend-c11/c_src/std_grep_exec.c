static void prpl_parse_grep_opts(prpl_val_t opts, prpl_grep_opts_t *o) {
    memset(o, 0, sizeof(*o));
    o->fixed = pv_truthy(pv_rec_get_field(opts, "fixed"));
    o->icase = pv_truthy(pv_rec_get_field(opts, "ignore_case"));
    o->invert = pv_truthy(pv_rec_get_field(opts, "invert"));
    o->word_re = pv_truthy(pv_rec_get_field(opts, "word_regexp"));
    o->line_re = pv_truthy(pv_rec_get_field(opts, "line_regexp"));
    o->multiline = pv_truthy(pv_rec_get_field(opts, "multiline"));
    o->show_lno = pv_truthy(pv_rec_get_field(opts, "line_numbers"));
    o->show_col = pv_truthy(pv_rec_get_field(opts, "column"));
    o->show_byte_off = pv_truthy(pv_rec_get_field(opts, "byte_offset"));
    o->vimgrep = pv_truthy(pv_rec_get_field(opts, "vimgrep"));
    o->only_matching = pv_truthy(pv_rec_get_field(opts, "only_matching"));
    prpl_val_t rv = pv_rec_get_field(opts, "replace");
    o->has_replace =
        (rv.tag == PV_TEXT && rv.as.s && pv_truthy(pv_rec_get_field(opts, "has_replace")));
    o->replace_str = o->has_replace ? rv.as.s : "";
    o->count_only = pv_truthy(pv_rec_get_field(opts, "count_only"));
    o->count_matches = pv_truthy(pv_rec_get_field(opts, "count_matches"));
    o->files_only = pv_truthy(pv_rec_get_field(opts, "files_only"));
    o->files_without = pv_truthy(pv_rec_get_field(opts, "files_without"));
    o->quiet = pv_truthy(pv_rec_get_field(opts, "quiet"));
    o->json_out = pv_truthy(pv_rec_get_field(opts, "json_output"));
    o->color = pv_truthy(pv_rec_get_field(opts, "color"));
    o->print_direct = pv_truthy(pv_rec_get_field(opts, "print_direct"));
    prpl_val_t mc_v = pv_rec_get_field(opts, "max_count");
    o->max_count = (mc_v.tag == PV_INT) ? mc_v.as.i : 0;
    prpl_val_t ac_v = pv_rec_get_field(opts, "after_context");
    o->after_ctx = (ac_v.tag == PV_INT && ac_v.as.i > 0) ? (int)ac_v.as.i : 0;
    prpl_val_t bc_v = pv_rec_get_field(opts, "before_context");
    o->before_ctx = (bc_v.tag == PV_INT && bc_v.as.i > 0) ? (int)bc_v.as.i : 0;
    prpl_val_t pfx_v = pv_rec_get_field(opts, "prefix");
    o->prefix = (pfx_v.tag == PV_TEXT && pfx_v.as.s) ? pfx_v.as.s : "";
}

static bool prpl_compile_rx_set_from_opts(prpl_rx_set_t *set, const char *pat, prpl_val_t opts,
                                          const prpl_grep_opts_t *o) {
    memset(set, 0, sizeof(*set));
    set->ok = true;
    prpl_val_t pats = pv_rec_get_field(opts, "patterns");
    if (pats.tag == PV_LIST && pats.as.list && pats.as.list->len > 0) {
        for (int64_t i = 0; i < pats.as.list->len; ++i) {
            if (!prpl_rx_set_add(set, pv_to_str(pv_at(pats.as.list, i)), o->icase, o->fixed,
                                 o->multiline)) {
                prpl_rx_set_free(set);
                return false;
            }
        }
        return true;
    }
    if (!prpl_rx_set_add(set, pat, o->icase, o->fixed, o->multiline)) {
        prpl_rx_set_free(set);
        return false;
    }
    return true;
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
typedef struct {
    const prpl_rx_set_t *set;
    const prpl_grep_opts_t *base_opts;
    const char **paths;
    size_t npaths;
    bool show_filename;
    prpl_outbuf_t *outs;
    prpl_grep_file_res_t *results;
    size_t next_idx;
    pthread_mutex_t mu;
} prpl_grep_pool_t;

static void prpl_grep_scan_path(prpl_grep_pool_t *pool, size_t index) {
    prpl_grep_opts_t options = *pool->base_opts;
    options.prefix = pool->show_filename ? pool->paths[index] : "";
    pool->results[index] =
        prpl_grep_run_one_file(pool->set, pool->paths[index], &options, &pool->outs[index], NULL);
}

static void *prpl_grep_worker_main(void *arg) {
    prpl_grep_pool_t *pool = arg;
    for (;;) {
        pthread_mutex_lock(&pool->mu);
        size_t index = pool->next_idx++;
        pthread_mutex_unlock(&pool->mu);
        if (index >= pool->npaths)
            return NULL;
        prpl_grep_scan_path(pool, index);
    }
}

static void prpl_grep_scan_pool(prpl_grep_pool_t *pool, size_t workers) {
    if (workers <= 1 || pthread_mutex_init(&pool->mu, NULL)) {
        for (size_t i = 0; i < pool->npaths; ++i) {
            prpl_grep_scan_path(pool, i);
            if (pool->base_opts->quiet && pool->results[i].matches)
                break;
        }
        return;
    }
    pthread_t peers[64];
    size_t started = 0;
    while (started + 1 < workers &&
           !pthread_create(&peers[started], NULL, prpl_grep_worker_main, pool))
        ++started;
    prpl_grep_worker_main(pool);
    for (size_t i = 0; i < started; ++i)
        pthread_join(peers[i], NULL);
    pthread_mutex_destroy(&pool->mu);
}

static void prpl_grep_write_result(const prpl_grep_pool_t *pool, size_t i) {
    const prpl_grep_opts_t *o = pool->base_opts;
    prpl_grep_file_res_t r = pool->results[i];
    if (o->quiet)
        return;
    if ((o->files_only && r.matches) || (o->files_without && !r.matches && !r.open_err)) {
        fprintf(stdout, "%s\n", pool->paths[i]);
    } else if ((o->count_only || o->count_matches) && r.matches) {
        if (pool->show_filename)
            fprintf(stdout, "%s:", pool->paths[i]);
        fprintf(stdout, "%" PRId64 "\n", o->count_matches ? r.match_spans : r.matches);
    } else if (pool->outs[i].len) {
        fwrite(pool->outs[i].data, 1, pool->outs[i].len, stdout);
    }
}

static prpl_grep_file_res_t prpl_grep_paths(const prpl_rx_set_t *set,
                                            const prpl_grep_opts_t *options, prpl_vlist_t *files,
                                            prpl_val_t opts, int64_t *matched) {
    size_t length = (size_t)files->len;
    prpl_grep_pool_t pool = {.set = set,
                             .base_opts = options,
                             .npaths = length,
                             .show_filename = pv_truthy(pv_rec_get_field(opts, "show_filename")),
                             .paths = calloc(length, sizeof(*pool.paths)),
                             .outs = calloc(length, sizeof(*pool.outs)),
                             .results = calloc(length, sizeof(*pool.results))};
    prpl_grep_file_res_t total = {0};
    if (pool.paths && pool.outs && pool.results) {
        for (size_t i = 0; i < length; ++i)
            pool.paths[i] = pv_to_str(pv_at(files, i));
        prpl_val_t threads = pv_rec_get_field(opts, "threads");
        size_t workers = threads.tag == PV_INT ? (size_t)pv_clamp_i64(threads.as.i, 1, 64) : 1;
        prpl_grep_scan_pool(&pool, workers > length ? length : workers);
        for (size_t i = 0; i < length; ++i) {
            prpl_grep_file_res_t r = pool.results[i];
            total.open_err |= r.open_err;
            total.matches += r.matches;
            total.match_spans += r.match_spans;
            total.bytes += r.bytes;
            *matched += r.matches > 0;
            prpl_grep_write_result(&pool, i);
            free(pool.outs[i].data);
        }
    } else
        total.open_err = true;
    free(pool.paths);
    free(pool.outs);
    free(pool.results);
    return total;
}
#endif

static prpl_val_t pv_std_regex_search_file(const char *pat, const char *path, prpl_val_t opts) {
    prpl_grep_opts_t o;
    prpl_parse_grep_opts(opts, &o);
    prpl_val_t res = pv_rec_new();
    prpl_val_t lines = pv_list_new();
    prpl_rx_set_t set;
    if (!prpl_compile_rx_set_from_opts(&set, pat, opts, &o)) {
        pv_rec_set_mut(res.as.rec, "matches", pv_int(0));
        pv_rec_set_mut(res.as.rec, "match_spans", pv_int(0));
        pv_rec_set_mut(res.as.rec, "bytes", pv_int(0));
        pv_rec_set_mut(res.as.rec, "error", pv_bool(true));
        pv_rec_set_mut(res.as.rec, "lines", lines);
        return res;
    }
    prpl_grep_file_res_t r = prpl_grep_run_one_file(&set, path, &o, NULL, &lines);
    prpl_rx_set_free(&set);
    pv_rec_set_mut(res.as.rec, "matches", pv_int(r.matches));
    pv_rec_set_mut(res.as.rec, "match_spans", pv_int(r.match_spans));
    pv_rec_set_mut(res.as.rec, "bytes", pv_int(r.bytes));
    pv_rec_set_mut(res.as.rec, "error", pv_bool(r.open_err));
    pv_rec_set_mut(res.as.rec, "lines", lines);
    return res;
}

static prpl_val_t pv_std_regex_search_files(const char *pat, prpl_val_t paths_v, prpl_val_t opts) {
    prpl_grep_opts_t o;
    prpl_parse_grep_opts(opts, &o);
    prpl_val_t res = pv_rec_new();
    prpl_rx_set_t set;
    int64_t matched = 0;
    prpl_grep_file_res_t total = {0};
    if (prpl_compile_rx_set_from_opts(&set, pat, opts, &o)) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
        if (paths_v.tag == PV_LIST && paths_v.as.list && paths_v.as.list->len)
            total = prpl_grep_paths(&set, &o, paths_v.as.list, opts, &matched);
#else
        (void)paths_v;
#endif
        prpl_rx_set_free(&set);
    } else
        total.open_err = true;
    pv_rec_set_mut(res.as.rec, "matches", pv_int(total.matches));
    pv_rec_set_mut(res.as.rec, "match_spans", pv_int(total.match_spans));
    pv_rec_set_mut(res.as.rec, "files_matched", pv_int(matched));
    pv_rec_set_mut(res.as.rec, "bytes", pv_int(total.bytes));
    pv_rec_set_mut(res.as.rec, "error", pv_bool(total.open_err));
    return res;
}

static prpl_val_t pv_regex_find_all(const char *pat, const char *hay) {
    prpl_val_t out = pv_list_new();
    prpl_rx_prog_t *prog = prpl_rx_new(pat);
    prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
    if (prog && vm && prpl_rx_compile(prog, pat, false, false)) {
        const uint8_t *hb = (const uint8_t *)hay;
        size_t hl = strlen(hay);
        size_t pos = 0u;
        while (pos <= hl) {
            size_t ms = 0u, me = 0u;
            if (!prpl_rx_find_span(prog, vm, hb, hl, pos, false, false, &ms, &me))
                break;
            size_t mlen = me - ms;
            char *s = (char *)prpl_rt_alloc(mlen + 1u);
            if (mlen > 0u)
                memcpy(s, hb + ms, mlen);
            s[mlen] = '\0';
            pv_list_push_mut(out.as.list, pv_text(s));
            pos = (me > ms) ? me : (ms + 1u);
        }
    }
    free(prog);
    free(vm);
    return out;
}

static char *pv_rx_buf_append(char *buf, size_t *len, size_t *cap, const void *src, size_t n) {
    if (!buf || n == 0u)
        return buf;
    if (*len + n + 1u > *cap) {
        size_t next = (*len + n + 1u) * 2u;
        char *grown = (char *)realloc(buf, next);
        if (!grown) {
            free(buf);
            return NULL;
        }
        buf = grown;
        *cap = next;
    }
    memcpy(buf + *len, src, n);
    *len += n;
    return buf;
}

static prpl_val_t pv_regex_replace(const char *pat, const char *hay, const char *repl) {
    size_t hl = strlen(hay);
    size_t rl = strlen(repl);
    prpl_rx_prog_t *prog = prpl_rx_new(pat);
    prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
    if (!prog || !vm || !prpl_rx_compile(prog, pat, false, false)) {
        free(prog);
        free(vm);
        return pv_text(prpl_rt_strdup(hay));
    }
    const uint8_t *hb = (const uint8_t *)hay;
    size_t cap = hl + rl * 4u + 32u, out_len = 0u, pos = 0u, last = 0u;
    char *buf = (char *)malloc(cap);
    while (buf && pos <= hl) {
        size_t ms = 0u, me = 0u;
        if (!prpl_rx_find_span(prog, vm, hb, hl, pos, false, false, &ms, &me))
            break;
        buf = pv_rx_buf_append(buf, &out_len, &cap, hb + last, ms - last);
        buf = pv_rx_buf_append(buf, &out_len, &cap, repl, rl);
        last = me;
        pos = (me > ms) ? me : (ms + 1u);
    }
    buf = pv_rx_buf_append(buf, &out_len, &cap, hb + last, hl - last);
    prpl_val_t res = pv_text(prpl_rt_strdup(hay));
    if (buf) {
        buf[out_len] = '\0';
        res = pv_text(prpl_rt_strdup(buf));
        free(buf);
    }
    free(prog);
    free(vm);
    return res;
}

static prpl_val_t pv_regex_split(const char *pat, const char *hay) {
    prpl_val_t out = pv_list_new();
    prpl_rx_prog_t *prog = prpl_rx_new(pat);
    prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
    if (!prog || !vm || !prpl_rx_compile(prog, pat, false, false)) {
        free(prog);
        free(vm);
        pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(hay)));
        return out;
    }
    const uint8_t *hb = (const uint8_t *)hay;
    size_t hl = strlen(hay);
    size_t pos = 0u, last = 0u;
    while (pos <= hl) {
        size_t ms = 0u, me = 0u;
        if (!prpl_rx_find_span(prog, vm, hb, hl, pos, false, false, &ms, &me))
            break;
        size_t plen = ms - last;
        char *s = (char *)prpl_rt_alloc(plen + 1u);
        if (plen > 0u)
            memcpy(s, hb + last, plen);
        s[plen] = '\0';
        pv_list_push_mut(out.as.list, pv_text(s));
        last = me;
        pos = (me > ms) ? me : (ms + 1u);
    }
    size_t tlen = hl - last;
    char *tail = (char *)prpl_rt_alloc(tlen + 1u);
    if (tlen > 0u)
        memcpy(tail, hb + last, tlen);
    tail[tlen] = '\0';
    pv_list_push_mut(out.as.list, pv_text(tail));
    free(prog);
    free(vm);
    return out;
}

typedef struct {
    bool valid;
    bool icase;
    char pat[128];
    prpl_rx_prog_t prog;
} prpl_rx_tls_slot;

static PRPL_TLS prpl_rx_tls_slot g_prpl_rx_cache[16];
static PRPL_TLS unsigned g_prpl_rx_next = 0;
static PRPL_TLS prpl_rx_vm_t g_prpl_rx_vm;

static const prpl_rx_prog_t *prpl_rx_cached_compile(const char *pat, size_t plen, bool icase) {
    if (plen >= sizeof(g_prpl_rx_cache[0].pat) || plen > sizeof(((prpl_rx_prog_t *)0)->lit))
        return NULL;
    for (unsigned i = 0; i < 16u; ++i) {
        if (g_prpl_rx_cache[i].valid && g_prpl_rx_cache[i].icase == icase &&
            memcmp(g_prpl_rx_cache[i].pat, pat, plen + 1u) == 0) {
            return &g_prpl_rx_cache[i].prog;
        }
    }
    prpl_rx_tls_slot *slot = &g_prpl_rx_cache[g_prpl_rx_next++ & 15u];
    slot->valid = false;
    if (!prpl_rx_compile(&slot->prog, pat, icase, false))
        return NULL;
    memcpy(slot->pat, pat, plen + 1u);
    slot->icase = icase;
    slot->valid = true;
    return &slot->prog;
}

static prpl_val_t pv_regex_is_match(const char *pat, const char *hay, bool icase) {
    size_t plen = strlen(pat);
    const prpl_rx_prog_t *cached = prpl_rx_cached_compile(pat, plen, icase);
    if (cached)
        return pv_bool(
            prpl_rx_match_line(cached, &g_prpl_rx_vm, (const uint8_t *)hay, strlen(hay)));
    size_t bytes = prpl_rx_size(pat);
    if (!bytes)
        return pv_bool(false);
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_rx_prog_t *prog = prpl_rt_alloc_raw(bytes);
    prpl_rx_vm_t *vm = prpl_rt_alloc(sizeof(*vm));
    bool hit = false;
    if (prog && vm && prpl_rx_compile(prog, pat, icase, false)) {
        hit = prpl_rx_match_line(prog, vm, (const uint8_t *)hay, strlen(hay));
    }
    prpl_arena_rewind(mark);
    return pv_bool(hit);
}

static prpl_val_t pv_std_regex_mem(const char *method, const char *pat, int argc,
                                   const prpl_val_t *argv) {
    const char *hay = (argc >= 2) ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "is_match") == 0 || strcmp(method, "is_match_i") == 0)
        return pv_regex_is_match(pat, hay, strcmp(method, "is_match_i") == 0);
    if (strcmp(method, "find_all") == 0)
        return pv_regex_find_all(pat, hay);
    if (strcmp(method, "replace") == 0)
        return pv_regex_replace(pat, hay, argc >= 3 ? pv_to_str(argv[2]) : "");
    if (strcmp(method, "split") == 0)
        return pv_regex_split(pat, hay);
    return pv_null();
}

static prpl_val_t pv_std_regex(const char *method, int argc, const prpl_val_t *argv) {
    const char *pat = (argc >= 1) ? pv_to_str(argv[0]) : "";
    if (strcmp(method, "search_file") == 0) {
        const char *path = (argc >= 2) ? pv_to_str(argv[1]) : "";
        prpl_val_t opts = (argc >= 3) ? argv[2] : pv_rec_new();
        return pv_std_regex_search_file(pat, path, opts);
    }
    if (strcmp(method, "search_files") == 0) {
        prpl_val_t paths = (argc >= 2) ? argv[1] : pv_list_new();
        prpl_val_t opts = (argc >= 3) ? argv[2] : pv_rec_new();
        return pv_std_regex_search_files(pat, paths, opts);
    }
    return pv_std_regex_mem(method, pat, argc, argv);
}
