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

static prpl_utext_t prpl_rx_text(prpl_val_t v) {
    return v.tag == PV_TEXT ? pv_text_view(v) : prpl_utext_from_cstr(pv_to_str(v));
}

static bool prpl_compile_rx_set_from_opts(prpl_rx_set_t *set, prpl_utext_t pat, prpl_val_t opts,
                                          const prpl_grep_opts_t *o) {
    memset(set, 0, sizeof(*set));
    set->ok = true;
    prpl_val_t pats = pv_rec_get_field(opts, "patterns");
    if (pats.tag == PV_LIST && pats.as.list && pats.as.list->len > 0) {
        for (int64_t i = 0; i < pats.as.list->len; ++i) {
            if (!prpl_rx_set_add(set, prpl_rx_text(pv_at(pats.as.list, i)), o->icase, o->fixed,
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

static void prpl_grep_worker_loop(prpl_grep_pool_t *pool) {
    for (;;) {
        pthread_mutex_lock(&pool->mu);
        size_t index = pool->next_idx++;
        pthread_mutex_unlock(&pool->mu);
        if (index >= pool->npaths)
            return;
        prpl_grep_scan_path(pool, index);
    }
}

static void *prpl_grep_worker_main(void *arg) {
    g_prpl_is_worker_thread = true;
    prpl_grep_worker_loop((prpl_grep_pool_t *)arg);
    prpl_rt_thread_cleanup();
    return NULL;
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
    prpl_grep_worker_loop(pool);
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
            pool.paths[i] = pv_to_str(pv_at(files, (int64_t)i));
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

static prpl_val_t pv_std_regex_search_file(prpl_utext_t pat, const char *path, prpl_val_t opts,
                                           int line) {
    prpl_grep_opts_t o;
    prpl_parse_grep_opts(opts, &o);
    prpl_val_t res = pv_rec_new();
    prpl_val_t lines = pv_list_new();
    prpl_rx_set_t set;

    if (!prpl_compile_rx_set_from_opts(&set, pat, opts, &o)) {
        prpl_fault(PRPL_CODE_F010, PRPL_MSG_REGEX_INVALID, line);
        return pv_null();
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

static prpl_val_t pv_std_regex_search_files(prpl_utext_t pat, prpl_val_t paths_v, prpl_val_t opts,
                                            int line) {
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

        prpl_fault(PRPL_CODE_F010, PRPL_MSG_REGEX_INVALID, line);
    pv_rec_set_mut(res.as.rec, "matches", pv_int(total.matches));
    pv_rec_set_mut(res.as.rec, "match_spans", pv_int(total.match_spans));
    pv_rec_set_mut(res.as.rec, "files_matched", pv_int(matched));
    pv_rec_set_mut(res.as.rec, "bytes", pv_int(total.bytes));
    pv_rec_set_mut(res.as.rec, "error", pv_bool(total.open_err));
    return res;
}

/* Match scratch stays local to the lane. Published programs are immutable.
 * Pin a slot before dropping the lock so replacement never frees an active reader.
 * Compile outside the lock and discard a duplicate if another lane published first. */
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <stdatomic.h>
#define PRPL_RX_CACHE_SLOTS 16u
typedef struct {
    char pat[128];
    bool occupied;
    bool icase;
    unsigned readers;
    prpl_rx_prog_t *prog; /* NULL in an occupied slot records a rejected pattern. */
} prpl_rx_slot;

static prpl_rx_slot g_prpl_rx_cache[PRPL_RX_CACHE_SLOTS];
static unsigned g_prpl_rx_next = 1u;
static atomic_flag g_prpl_rx_lock = ATOMIC_FLAG_INIT;
/* Reserve the first slot for one immutable program. Once published, an exact
 * match can borrow it without contending on the replacement queue. */
static atomic_bool g_prpl_rx_fixed_ready;
static PRPL_TLS prpl_rx_vm_t g_prpl_rx_vm;

static void prpl_rx_lock(void) {
    while (atomic_flag_test_and_set_explicit(&g_prpl_rx_lock, memory_order_acquire)) {
    }
}

static void prpl_rx_unlock(void) {
    atomic_flag_clear_explicit(&g_prpl_rx_lock, memory_order_release);
}

static prpl_rx_slot *prpl_rx_lookup(const char *pat, bool icase) {
    for (unsigned i = 0; i < PRPL_RX_CACHE_SLOTS; ++i) {
        prpl_rx_slot *slot = &g_prpl_rx_cache[i];
        if (slot->occupied && slot->icase == icase && strcmp(slot->pat, pat) == 0) {
            if (i)
                slot->readers++;
            return slot;
        }
    }
    return NULL;
}

static prpl_rx_slot *prpl_rx_victim(bool valid) {
    if (valid && !g_prpl_rx_cache[0].occupied)
        return &g_prpl_rx_cache[0];
    for (unsigned i = 1; i < PRPL_RX_CACHE_SLOTS; ++i) {
        prpl_rx_slot *slot = &g_prpl_rx_cache[g_prpl_rx_next];
        if (++g_prpl_rx_next == PRPL_RX_CACHE_SLOTS)
            g_prpl_rx_next = 1u;
        if (!slot->readers)
            return slot;
    }
    return NULL;
}

static prpl_rx_slot *prpl_rx_publish(const char *pat, size_t plen, bool icase,
                                     prpl_rx_prog_t **prog) {
    prpl_rx_slot *slot = prpl_rx_victim(*prog != NULL);
    if (!slot)
        return NULL;
    prpl_rx_prog_t *old = slot->prog;
    slot->prog = *prog;
    *prog = old;
    memcpy(slot->pat, pat, plen + 1u);
    slot->occupied = true;
    slot->icase = icase;
    if (slot == g_prpl_rx_cache)
        atomic_store_explicit(&g_prpl_rx_fixed_ready, true, memory_order_release);
    else
        slot->readers = 1u;
    return slot;
}

static prpl_rx_slot *prpl_rx_acquire(const char *pat, size_t plen, bool icase) {
    if (plen >= sizeof(g_prpl_rx_cache[0].pat))
        return NULL;
    if (atomic_load_explicit(&g_prpl_rx_fixed_ready, memory_order_acquire) &&
        g_prpl_rx_cache[0].icase == icase && strcmp(g_prpl_rx_cache[0].pat, pat) == 0)
        return g_prpl_rx_cache;
    prpl_rx_lock();
    prpl_rx_slot *slot = prpl_rx_lookup(pat, icase);
    prpl_rx_unlock();
    if (slot)
        return slot;

    prpl_rx_prog_t *prog = prpl_rx_new(pat);
    if (!prog)
        return NULL;
    if (!prpl_rx_compile(prog, pat, icase, false)) {
        free(prog);
        prog = NULL;
    }
    prpl_rx_lock();
    slot = prpl_rx_lookup(pat, icase);
    if (!slot)
        slot = prpl_rx_publish(pat, plen, icase, &prog);
    prpl_rx_unlock();
    free(prog);
    return slot;
}

static void prpl_rx_release(prpl_rx_slot *slot) {
    if (slot == g_prpl_rx_cache)
        return;
    prpl_rx_lock();
    slot->readers--;
    prpl_rx_unlock();
}

static bool prpl_rx_cached_result(prpl_utext_t pat, prpl_utext_t hay, bool icase, prpl_val_t *out) {
    prpl_rx_slot *slot = prpl_rx_acquire(pat.ptr, (size_t)pat.len, icase);
    if (!slot)
        return false;
    *out = slot->prog ? pv_bool(prpl_rx_match_line(slot->prog, &g_prpl_rx_vm,
                                                   (const uint8_t *)hay.ptr, (size_t)hay.len))
                      : pv_null();
    prpl_rx_release(slot);
    return true;
}
#endif

/* A rejected pattern is represented by PV_NULL inside the cache. Only
 * the public dispatch has a source line and turns this into a fault. */
static prpl_val_t pv_regex_is_match(prpl_utext_t pat, prpl_utext_t hay, bool icase) {
    size_t plen = (size_t)pat.len;
    prpl_val_t out = pv_null();
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!memchr(pat.ptr, 0, plen) && prpl_rx_cached_result(pat, hay, icase, &out))
        return out;
#endif
    size_t bytes = prpl_rx_size(plen);
    if (!bytes)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_rx_prog_t *prog = prpl_rt_alloc_raw(bytes);
    if (prpl_rx_compile_n(prog, pat.ptr, plen, icase, false)) {
        prpl_rx_vm_t *vm = prpl_rt_alloc(sizeof(*vm));
        out = pv_bool(prpl_rx_match_line(prog, vm, (const uint8_t *)hay.ptr, (size_t)hay.len));
    }
    prpl_arena_rewind(mark);
    return out;
}

static prpl_val_t prpl_rx_slice(const char *text, size_t start, size_t end) {
    size_t n = end - start;
    char *copy = prpl_rt_alloc_raw(n + 1);
    memcpy(copy, text + start, n);
    copy[n] = '\0';
    return pv_text_n(copy, n);
}

static prpl_val_t prpl_rx_collect(const prpl_rx_prog_t *prog, prpl_rx_span_vm_t *vm,
                                  prpl_utext_t hay, const char *method, prpl_utext_t repl) {
    bool replace = strcmp(method, "replace") == 0;
    bool split = strcmp(method, "split") == 0;
    prpl_val_t values = replace ? pv_null() : pv_list_new();
    prpl_sbuf_t text = {0};
    const uint8_t *buf = (const uint8_t *)hay.ptr;
    size_t len = (size_t)hay.len, pos = 0, tail = 0, start, end;
    while (prpl_rx_find_span(prog, vm, buf, len, pos, false, false, &start, &end)) {
        if (replace) {
            sb_append_n(&text, hay.ptr + tail, start - tail);
            sb_append_n(&text, repl.ptr, (size_t)repl.len);
        } else {
            prpl_val_t item =
                split ? prpl_rx_slice(hay.ptr, tail, start) : prpl_rx_slice(hay.ptr, start, end);
            pv_list_push_mut(values.as.list, item);
        }
        tail = end;
        pos = end > start ? end : prpl_rx_next(buf, len, end);
    }
    if (replace) {
        sb_append_n(&text, hay.ptr + tail, len - tail);
        return pv_text_n(text.data, text.len);
    }
    if (split)
        pv_list_push_mut(values.as.list, prpl_rx_slice(hay.ptr, tail, len));
    return values;
}

static prpl_val_t pv_std_regex_mem(const char *method, prpl_utext_t pat, prpl_utext_t hay,
                                   prpl_utext_t repl, int line) {
    bool icase = strcmp(method, "is_match_i") == 0;
    if (icase || strcmp(method, "is_match") == 0) {
        prpl_val_t result = pv_regex_is_match(pat, hay, icase);
        if (result.tag != PV_BOOL)
            prpl_fault(PRPL_CODE_F010, PRPL_MSG_REGEX_INVALID, line);
        return result;
    }
    size_t plen = (size_t)pat.len;
    /* Spans allocate their results and may unwind through mem.limit.
     * Register scratch with the arena, never hold a cache pin across those calls. */
    size_t bytes = prpl_rx_size(plen);
    if (!bytes || bytes > SIZE_MAX - sizeof(prpl_rx_span_vm_t) - 15u)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
    prpl_owner *owner = NULL;
    prpl_rx_span_vm_t *vm = prpl_owner_reserve(&owner, bytes + sizeof(*vm));
    memset(vm, 0, sizeof(*vm));
    prpl_rx_prog_t *prog = (prpl_rx_prog_t *)(vm + 1);
    if (!prpl_rx_compile_n(prog, pat.ptr, plen, icase, false)) {
        prpl_owner_reset(owner);
        prpl_fault(PRPL_CODE_F010, PRPL_MSG_REGEX_INVALID, line);
        return pv_null();
    }
    prpl_val_t out = prpl_rx_collect(prog, vm, hay, method, repl);
    prpl_owner_reset(owner);
    return out;
}

static prpl_val_t pv_std_regex(const char *method, int argc, const prpl_val_t *argv, int line) {
    prpl_utext_t empty = {"", 0};
    prpl_utext_t pat = argc >= 1 ? prpl_rx_text(argv[0]) : empty;
    if (strcmp(method, "search_file") == 0) {
        const char *path = (argc >= 2) ? pv_to_str(argv[1]) : "";
        prpl_val_t opts = (argc >= 3) ? argv[2] : pv_rec_new();
        return pv_std_regex_search_file(pat, path, opts, line);
    }
    if (strcmp(method, "search_files") == 0) {
        prpl_val_t paths = (argc >= 2) ? argv[1] : pv_list_new();
        prpl_val_t opts = (argc >= 3) ? argv[2] : pv_rec_new();
        return pv_std_regex_search_files(pat, paths, opts, line);
    }

    return pv_std_regex_mem(method, pat, argc >= 2 ? prpl_rx_text(argv[1]) : empty,
                            argc >= 3 ? prpl_rx_text(argv[2]) : empty, line);
}
