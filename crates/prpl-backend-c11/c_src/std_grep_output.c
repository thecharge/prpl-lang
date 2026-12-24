/* ===== Full Streaming Grep Executor & Multi-Threaded Pool (Part 4D) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
#include <pthread.h>
#endif

typedef struct {
    prpl_rx_prog_t *progs[PRPL_RX_MAX_PATTERNS];
    int count;
    bool ok;
} prpl_rx_set_t;

static void prpl_rx_set_free(prpl_rx_set_t *set) {
    for (int i = 0; i < set->count; ++i) {
        free(set->progs[i]);
        set->progs[i] = NULL;
    }
    set->count = 0;
}

static bool prpl_rx_set_add(prpl_rx_set_t *set, prpl_utext_t pat, bool icase, bool fixed,
                            bool dotall) {
    if (set->count >= PRPL_RX_MAX_PATTERNS)
        return false;
    size_t bytes = prpl_rx_size((size_t)pat.len);
    prpl_rx_prog_t *p = bytes ? malloc(bytes) : NULL;
    if (!p)
        return false;
    if (!prpl_rx_compile_n(p, pat.ptr, (size_t)pat.len, icase, fixed)) {
        free(p);
        set->ok = false;
        return false;
    }
    p->dotall = dotall;
    set->progs[set->count++] = p;
    return true;
}

static bool prpl_rx_set_find_span(const prpl_rx_set_t *set, prpl_rx_span_vm_t *vm,
                                  const uint8_t *buf, size_t len, size_t from, bool word_re,
                                  bool line_re, size_t *out_s, size_t *out_e) {
    bool found = false;
    size_t best_s = len + 1u;
    size_t best_e = 0u;
    for (int i = 0; i < set->count; ++i) {
        size_t ms = 0u, me = 0u;
        if (prpl_rx_find_span(set->progs[i], vm, buf, len, from, word_re, line_re, &ms, &me)) {
            if (!found || ms < best_s || (ms == best_s && me > best_e)) {
                found = true;
                best_s = ms;
                best_e = me;
            }
        }
    }
    if (found) {
        *out_s = best_s;
        *out_e = best_e;
    }
    return found;
}

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_outbuf_t;

static void prpl_outbuf_append(prpl_outbuf_t *ob, const void *src, size_t n) {
    if (n == 0u)
        return;
    if (ob->len + n + 1u > ob->cap) {
        size_t ncap = ob->cap ? ob->cap * 2u : 4096u;
        while (ncap < ob->len + n + 1u)
            ncap *= 2u;
        char *nd = (char *)realloc(ob->data, ncap);
        if (!nd)
            return;
        ob->data = nd;
        ob->cap = ncap;
    }
    memcpy(ob->data + ob->len, src, n);
    ob->len += n;
    ob->data[ob->len] = '\0';
}

static void prpl_outbuf_str(prpl_outbuf_t *ob, const char *s) {
    prpl_outbuf_append(ob, s, strlen(s));
}

static void prpl_outbuf_json_str(prpl_outbuf_t *ob, const uint8_t *s, size_t n) {
    prpl_outbuf_append(ob, "\"", 1u);
    for (size_t i = 0; i < n; ++i) {
        uint8_t c = s[i];
        if (c == '"')
            prpl_outbuf_append(ob, "\\\"", 2u);
        else if (c == '\\')
            prpl_outbuf_append(ob, "\\\\", 2u);
        else if (c == '\n')
            prpl_outbuf_append(ob, "\\n", 2u);
        else if (c == '\r')
            prpl_outbuf_append(ob, "\\r", 2u);
        else if (c == '\t')
            prpl_outbuf_append(ob, "\\t", 2u);
        else if (c < 0x20u) {
            char esc[8];
            int k = snprintf(esc, sizeof(esc), "\\u%04x", (unsigned)c);
            if (k > 0)
                prpl_outbuf_append(ob, esc, (size_t)k);
        } else {
            prpl_outbuf_append(ob, &c, 1u);
        }
    }
    prpl_outbuf_append(ob, "\"", 1u);
}

typedef struct {
    bool fixed;
    bool icase;
    bool invert;
    bool word_re;
    bool line_re;
    bool multiline;
    bool show_lno;
    bool show_col;
    bool show_byte_off;
    bool vimgrep;
    bool only_matching;
    bool has_replace;
    const char *replace_str;
    bool count_only;
    bool count_matches;
    bool files_only;
    bool files_without;
    bool quiet;
    bool json_out;
    bool color;
    bool print_direct;
    int64_t max_count;
    int after_ctx;
    int before_ctx;
    const char *prefix;
} prpl_grep_opts_t;

static void prpl_grep_emit_sink(prpl_outbuf_t *ob, bool print_direct, prpl_val_t *lines_out,
                                const char *data, size_t len) {
    if (ob) {
        prpl_outbuf_append(ob, data, len);
        return;
    }
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    if (print_direct) {
        fwrite(data, 1u, len, stdout);
        return;
    }
#else
    (void)print_direct;
#endif
    if (lines_out) {
        size_t slen = len;
        if (slen > 0u && data[slen - 1u] == '\n')
            slen--;
        char *s = (char *)prpl_rt_alloc(slen + 1u);
        if (slen > 0u)
            memcpy(s, data, slen);
        s[slen] = '\0';
        pv_list_push_mut(lines_out->as.list, pv_text_n(s, slen));
    }
}

static void prpl_grep_write_hdr(prpl_outbuf_t *tmp, const prpl_grep_opts_t *o, char sep,
                                uint64_t lno, uint64_t col, uint64_t boff) {
    char num[64];
    if (o->prefix[0]) {
        if (o->color)
            prpl_outbuf_str(tmp, "\x1b[35m");
        prpl_outbuf_str(tmp, o->prefix);
        if (o->color)
            prpl_outbuf_str(tmp, "\x1b[0m");
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if (o->show_lno || o->vimgrep) {
        if (o->color)
            prpl_outbuf_str(tmp, "\x1b[32m");
        int n = snprintf(num, sizeof(num), "%" PRIu64, lno);
        if (n > 0)
            prpl_outbuf_append(tmp, num, (size_t)n);
        if (o->color)
            prpl_outbuf_str(tmp, "\x1b[0m");
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if ((o->show_col || o->vimgrep) && sep == ':') {
        int n = snprintf(num, sizeof(num), "%" PRIu64, col);
        if (n > 0)
            prpl_outbuf_append(tmp, num, (size_t)n);
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if (o->show_byte_off) {
        int n = snprintf(num, sizeof(num), "%" PRIu64, boff);
        if (n > 0)
            prpl_outbuf_append(tmp, num, (size_t)n);
        prpl_outbuf_append(tmp, &sep, 1u);
    }
}

static void prpl_grep_append_replacement(prpl_outbuf_t *tmp, const char *repl,
                                         const uint8_t *matched, size_t mlen) {
    for (size_t i = 0; repl[i]; ++i) {
        if (repl[i] == '$' && (repl[i + 1] == '0' || repl[i + 1] == '&')) {
            prpl_outbuf_append(tmp, matched, mlen);
            i++;
        } else if (repl[i] == '$' && repl[i + 1] == '$') {
            prpl_outbuf_append(tmp, "$", 1u);
            i++;
        } else {
            prpl_outbuf_append(tmp, &repl[i], 1u);
        }
    }
}

typedef struct {
    size_t s;
    size_t e;
} prpl_span_t;

typedef struct {
    prpl_span_t *data;
    size_t capacity;
} prpl_rx_spans;

static bool prpl_rx_span_push(prpl_rx_spans *out, int n, prpl_span_t span) {
    if (!out)
        return true;
    if ((size_t)n == out->capacity) {
        if (out->capacity > SIZE_MAX / sizeof(span) / 2u)
            return false;
        size_t next = out->capacity ? out->capacity * 2u : 32u;
        void *larger = realloc(out->data, next * sizeof(span));
        if (!larger)
            return false;
        out->data = larger;
        out->capacity = next;
    }
    out->data[n] = span;
    return true;
}

static int prpl_collect_line_spans(const prpl_rx_set_t *set, prpl_rx_span_vm_t *vm,
                                   const uint8_t *line, size_t llen, bool word_re, bool line_re,
                                   prpl_rx_spans *spans) {
    int n = 0;
    for (size_t pos = 0u; pos <= llen;) {
        size_t ms = 0u, me = 0u;
        if (!prpl_rx_set_find_span(set, vm, line, llen, pos, word_re, line_re, &ms, &me))
            break;
        if (n == INT_MAX || !prpl_rx_span_push(spans, n, (prpl_span_t){ms, me}))
            return -1;
        n++;
        pos = (me > ms) ? me : prpl_rx_next(line, llen, ms);
        if (line_re)
            break;
    }
    return n;
}

static void prpl_grep_json_line(prpl_outbuf_t *tmp, const char *display_path, bool is_ctx,
                                uint64_t lno, uint64_t boff, const uint8_t *line, size_t llen,
                                const prpl_span_t *spans, int nspans) {
    prpl_outbuf_str(tmp, is_ctx ? "{\"type\":\"context\",\"data\":{\"path\":{\"text\":"
                                : "{\"type\":\"match\",\"data\":{\"path\":{\"text\":");
    prpl_outbuf_json_str(tmp, (const uint8_t *)display_path, strlen(display_path));
    prpl_outbuf_str(tmp, "},\"lines\":{\"text\":");
    /* Include trailing newline like ripgrep --json */
    uint8_t *lwith = (uint8_t *)malloc(llen + 1u);
    if (lwith) {
        if (llen > 0u)
            memcpy(lwith, line, llen);
        lwith[llen] = '\n';
        prpl_outbuf_json_str(tmp, lwith, llen + 1u);
        free(lwith);
    } else {
        prpl_outbuf_json_str(tmp, line, llen);
    }
    char meta[128];
    int mn =
        snprintf(meta, sizeof(meta),
                 "},\"line_number\":%" PRIu64 ",\"absolute_offset\":%" PRIu64 ",\"submatches\":[",
                 lno, boff);
    if (mn > 0)
        prpl_outbuf_append(tmp, meta, (size_t)mn);
    for (int i = 0; i < nspans; ++i) {
        if (i > 0)
            prpl_outbuf_append(tmp, ",", 1u);
        prpl_outbuf_str(tmp, "{\"match\":{\"text\":");
        prpl_outbuf_json_str(tmp, line + spans[i].s, spans[i].e - spans[i].s);
        char sb[96];
        int sn = snprintf(sb, sizeof(sb), "},\"start\":%zu,\"end\":%zu}", spans[i].s, spans[i].e);
        if (sn > 0)
            prpl_outbuf_append(tmp, sb, (size_t)sn);
    }
    prpl_outbuf_str(tmp, "]}}\n");
}

static void prpl_grep_write_match(prpl_outbuf_t *tmp, const prpl_grep_opts_t *o, const uint8_t *str,
                                  size_t len) {
    if (o->has_replace) {
        prpl_grep_append_replacement(tmp, o->replace_str, str, len);
        return;
    }
    if (o->color)
        prpl_outbuf_str(tmp, "\x1b[1;31m");
    prpl_outbuf_append(tmp, str, len);
    if (o->color)
        prpl_outbuf_str(tmp, "\x1b[0m");
}

static void prpl_grep_markup(prpl_outbuf_t *tmp, const prpl_grep_opts_t *o, const uint8_t *line,
                             size_t len, const prpl_span_t *spans, int n) {
    if (!o->has_replace && !o->color) {
        prpl_outbuf_append(tmp, line, len);
        return;
    }
    size_t cursor = 0;
    for (int i = 0; i < n; ++i) {
        size_t start = spans[i].s, end = spans[i].e;
        if (start > cursor)
            prpl_outbuf_append(tmp, line + cursor, start - cursor);
        prpl_grep_write_match(tmp, o, line + start, end - start);
        cursor = end;
    }
    if (cursor < len)
        prpl_outbuf_append(tmp, line + cursor, len - cursor);
}

static void prpl_grep_emit_rich_line(prpl_outbuf_t *ob, prpl_val_t *lines_out,
                                     const prpl_grep_opts_t *o, const char *display_path,
                                     bool is_ctx, uint64_t lno, uint64_t boff, const uint8_t *line,
                                     size_t llen, const prpl_span_t *spans, int nspans) {
    if (llen && line[llen - 1] == '\r')
        --llen;
    prpl_outbuf_t tmp = {0};
    if (o->json_out) {
        prpl_grep_json_line(&tmp, display_path, is_ctx, lno, boff, line, llen, spans, nspans);
        prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
    } else if (!is_ctx && nspans && (o->only_matching || o->vimgrep)) {
        for (int i = 0; i < nspans; ++i) {
            tmp.len = 0;
            size_t start = spans[i].s;
            uint64_t offset = o->only_matching ? boff + start : boff;
            prpl_grep_write_hdr(&tmp, o, ':', lno, start + 1, offset);
            if (o->only_matching)
                prpl_grep_write_match(&tmp, o, line + start, spans[i].e - start);
            else
                prpl_outbuf_append(&tmp, line, llen);
            prpl_outbuf_append(&tmp, "\n", 1);
            prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
        }
    } else {
        uint64_t col = nspans ? spans[0].s + 1 : 1;
        prpl_grep_write_hdr(&tmp, o, is_ctx ? '-' : ':', lno, col, boff);
        prpl_grep_markup(&tmp, o, line, llen, spans, is_ctx ? 0 : nspans);
        prpl_outbuf_append(&tmp, "\n", 1);
        prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
    }
    free(tmp.data);
}
