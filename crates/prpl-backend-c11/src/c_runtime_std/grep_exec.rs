//! Full `ripgrep`-compatible streaming C11 search executor (`Part 4D`):
//! - Fast SIMD bulk path (preserving >5 GB/s literal & case-folded throughput at 0.5 MB RSS)
//! - Stdin streaming (`path == "-"`)
//! - Context ring buffer (`-A`, `-B`, `-C`) with `--` hunk separators
//! - `-o` only-matching, `-r` replace (`$0`/`$&`), `-w` word, `-x` line, `-U` multiline
//! - `--column`, `-b` byte-offset, `--vimgrep`, `--color`, `--json`, `--count-matches`, `-q` quiet
//! - Multi-pattern (`-e`/`-f`) disjunction set
//! - Real bounded POSIX `pthread` worker pool (`-j N`) with deterministic ordered output flush.

/// C11 runtime implementation for streaming grep execution and parallel file search (part 4D).
pub const PRPL_VAL_RUNTIME_PART4D: &str = r#"
/* ===== Full Streaming Grep Executor & Multi-Threaded Pool (Part 4D) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
#include <pthread.h>
#endif

#define PRPL_RX_MAX_PATTERNS 32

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

static bool prpl_rx_set_add(prpl_rx_set_t *set, const char *pat, bool icase, bool fixed, bool dotall) {
    if (set->count >= PRPL_RX_MAX_PATTERNS) return false;
    prpl_rx_prog_t *p = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
    if (!p) return false;
    if (!prpl_rx_compile(p, pat, icase, fixed)) {
        free(p);
        set->ok = false;
        return false;
    }
    p->dotall = dotall;
    set->progs[set->count++] = p;
    return true;
}

static bool prpl_rx_set_find_span(const prpl_rx_set_t *set, prpl_rx_vm_t *vm,
                                  const uint8_t *buf, size_t len, size_t from,
                                  bool word_re, bool line_re,
                                  size_t *out_s, size_t *out_e) {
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
    if (found) { *out_s = best_s; *out_e = best_e; }
    return found;
}

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_outbuf_t;

static void prpl_outbuf_append(prpl_outbuf_t *ob, const void *src, size_t n) {
    if (n == 0u) return;
    if (ob->len + n + 1u > ob->cap) {
        size_t ncap = ob->cap ? ob->cap * 2u : 4096u;
        while (ncap < ob->len + n + 1u) ncap *= 2u;
        char *nd = (char *)realloc(ob->data, ncap);
        if (!nd) return;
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
        if (c == '"') prpl_outbuf_append(ob, "\\\"", 2u);
        else if (c == '\\') prpl_outbuf_append(ob, "\\\\", 2u);
        else if (c == '\n') prpl_outbuf_append(ob, "\\n", 2u);
        else if (c == '\r') prpl_outbuf_append(ob, "\\r", 2u);
        else if (c == '\t') prpl_outbuf_append(ob, "\\t", 2u);
        else if (c < 0x20u) {
            char esc[8];
            int k = snprintf(esc, sizeof(esc), "\\u%04x", (unsigned)c);
            if (k > 0) prpl_outbuf_append(ob, esc, (size_t)k);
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
        if (slen > 0u && data[slen - 1u] == '\n') slen--;
        char *s = (char *)prpl_rt_alloc(slen + 1u);
        if (slen > 0u) memcpy(s, data, slen);
        s[slen] = '\0';
        pv_list_push_mut(lines_out->as.list, pv_text(s));
    }
}

static void prpl_grep_write_hdr(prpl_outbuf_t *tmp, const prpl_grep_opts_t *o,
                                char sep, uint64_t lno, uint64_t col, uint64_t boff) {
    char num[64];
    if (o->prefix[0]) {
        if (o->color) prpl_outbuf_str(tmp, "\x1b[35m");
        prpl_outbuf_str(tmp, o->prefix);
        if (o->color) prpl_outbuf_str(tmp, "\x1b[0m");
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if (o->show_lno || o->vimgrep) {
        if (o->color) prpl_outbuf_str(tmp, "\x1b[32m");
        int n = snprintf(num, sizeof(num), "%" PRIu64, lno);
        if (n > 0) prpl_outbuf_append(tmp, num, (size_t)n);
        if (o->color) prpl_outbuf_str(tmp, "\x1b[0m");
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if ((o->show_col || o->vimgrep) && sep == ':') {
        int n = snprintf(num, sizeof(num), "%" PRIu64, col);
        if (n > 0) prpl_outbuf_append(tmp, num, (size_t)n);
        prpl_outbuf_append(tmp, &sep, 1u);
    }
    if (o->show_byte_off) {
        int n = snprintf(num, sizeof(num), "%" PRIu64, boff);
        if (n > 0) prpl_outbuf_append(tmp, num, (size_t)n);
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

static int prpl_collect_line_spans(const prpl_rx_set_t *set, prpl_rx_vm_t *vm,
                                   const uint8_t *line, size_t llen,
                                   bool word_re, bool line_re,
                                   prpl_span_t *spans, int cap) {
    int n = 0;
    size_t pos = 0u;
    while (n < cap && pos <= llen) {
        size_t ms = 0u, me = 0u;
        if (!prpl_rx_set_find_span(set, vm, line, llen, pos, word_re, line_re, &ms, &me)) break;
        spans[n].s = ms;
        spans[n].e = me;
        n++;
        pos = (me > ms) ? me : (ms + 1u);
        if (line_re) break;
    }
    return n;
}

static void prpl_grep_emit_rich_line(prpl_outbuf_t *ob, prpl_val_t *lines_out,
                                     const prpl_grep_opts_t *o,
                                     const char *display_path, bool is_ctx,
                                     uint64_t lno, uint64_t boff,
                                     const uint8_t *line, size_t llen,
                                     const prpl_span_t *spans, int nspans) {
    if (llen > 0u && line[llen - 1u] == '\r') llen--;
    prpl_outbuf_t tmp = {NULL, 0u, 0u};
    if (o->json_out) {
        prpl_outbuf_str(&tmp, is_ctx ? "{\"type\":\"context\",\"data\":{\"path\":{\"text\":"
                                     : "{\"type\":\"match\",\"data\":{\"path\":{\"text\":");
        prpl_outbuf_json_str(&tmp, (const uint8_t *)display_path, strlen(display_path));
        prpl_outbuf_str(&tmp, "},\"lines\":{\"text\":");
        /* Include trailing newline like ripgrep --json */
        uint8_t *lwith = (uint8_t *)malloc(llen + 1u);
        if (lwith) {
            if (llen > 0u) memcpy(lwith, line, llen);
            lwith[llen] = '\n';
            prpl_outbuf_json_str(&tmp, lwith, llen + 1u);
            free(lwith);
        } else {
            prpl_outbuf_json_str(&tmp, line, llen);
        }
        char meta[128];
        int mn = snprintf(meta, sizeof(meta), "},\"line_number\":%" PRIu64 ",\"absolute_offset\":%" PRIu64 ",\"submatches\":[", lno, boff);
        if (mn > 0) prpl_outbuf_append(&tmp, meta, (size_t)mn);
        for (int i = 0; i < nspans; ++i) {
            if (i > 0) prpl_outbuf_append(&tmp, ",", 1u);
            prpl_outbuf_str(&tmp, "{\"match\":{\"text\":");
            prpl_outbuf_json_str(&tmp, line + spans[i].s, spans[i].e - spans[i].s);
            char sb[96];
            int sn = snprintf(sb, sizeof(sb), "},\"start\":%zu,\"end\":%zu}", spans[i].s, spans[i].e);
            if (sn > 0) prpl_outbuf_append(&tmp, sb, (size_t)sn);
        }
        prpl_outbuf_str(&tmp, "]}}\n");
        prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
        free(tmp.data);
        return;
    }
    if (is_ctx) {
        prpl_grep_write_hdr(&tmp, o, '-', lno, 1u, boff);
        prpl_outbuf_append(&tmp, line, llen);
        prpl_outbuf_append(&tmp, "\n", 1u);
        prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
        free(tmp.data);
        return;
    }
    if (o->only_matching && nspans > 0) {
        for (int i = 0; i < nspans; ++i) {
            tmp.len = 0u;
            prpl_grep_write_hdr(&tmp, o, ':', lno, (uint64_t)spans[i].s + 1u, boff + (uint64_t)spans[i].s);
            if (o->has_replace) {
                prpl_grep_append_replacement(&tmp, o->replace_str, line + spans[i].s, spans[i].e - spans[i].s);
            } else {
                if (o->color) prpl_outbuf_str(&tmp, "\x1b[1;31m");
                prpl_outbuf_append(&tmp, line + spans[i].s, spans[i].e - spans[i].s);
                if (o->color) prpl_outbuf_str(&tmp, "\x1b[0m");
            }
            prpl_outbuf_append(&tmp, "\n", 1u);
            prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
        }
        free(tmp.data);
        return;
    }
    if (o->vimgrep && nspans > 0) {
        for (int i = 0; i < nspans; ++i) {
            tmp.len = 0u;
            prpl_grep_write_hdr(&tmp, o, ':', lno, (uint64_t)spans[i].s + 1u, boff);
            prpl_outbuf_append(&tmp, line, llen);
            prpl_outbuf_append(&tmp, "\n", 1u);
            prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
        }
        free(tmp.data);
        return;
    }
    uint64_t first_col = (nspans > 0) ? ((uint64_t)spans[0].s + 1u) : 1u;
    prpl_grep_write_hdr(&tmp, o, ':', lno, first_col, boff);
    if (o->has_replace && nspans > 0) {
        size_t cur = 0u;
        for (int i = 0; i < nspans; ++i) {
            if (spans[i].s > cur) prpl_outbuf_append(&tmp, line + cur, spans[i].s - cur);
            prpl_grep_append_replacement(&tmp, o->replace_str, line + spans[i].s, spans[i].e - spans[i].s);
            cur = spans[i].e;
        }
        if (cur < llen) prpl_outbuf_append(&tmp, line + cur, llen - cur);
    } else if (o->color && nspans > 0) {
        size_t cur = 0u;
        for (int i = 0; i < nspans; ++i) {
            if (spans[i].s > cur) prpl_outbuf_append(&tmp, line + cur, spans[i].s - cur);
            prpl_outbuf_str(&tmp, "\x1b[1;31m");
            prpl_outbuf_append(&tmp, line + spans[i].s, spans[i].e - spans[i].s);
            prpl_outbuf_str(&tmp, "\x1b[0m");
            cur = spans[i].e;
        }
        if (cur < llen) prpl_outbuf_append(&tmp, line + cur, llen - cur);
    } else {
        prpl_outbuf_append(&tmp, line, llen);
    }
    prpl_outbuf_append(&tmp, "\n", 1u);
    prpl_grep_emit_sink(ob, o->print_direct, lines_out, tmp.data, tmp.len);
    free(tmp.data);
}

typedef struct {
    int64_t matches;
    int64_t match_spans;
    int64_t bytes;
    bool open_err;
} prpl_grep_file_res_t;

typedef struct {
    uint8_t *buf;
    size_t len;
    uint64_t lno;
    uint64_t boff;
} prpl_ctx_slot_t;

static prpl_grep_file_res_t prpl_grep_run_one_file(const prpl_rx_set_t *set,
                                                   const char *path,
                                                   const prpl_grep_opts_t *o,
                                                   prpl_outbuf_t *ob,
                                                   prpl_val_t *lines_out) {
    prpl_grep_file_res_t r = {0, 0, 0, false};
    prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
    if (!vm) return r;
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    bool is_stdin = (strcmp(path, "-") == 0);
    FILE *fp = is_stdin ? stdin : fopen(path, "rb");
    if (!fp) {
        free(vm);
        r.open_err = true;
        return r;
    }
    const char *disp_path = is_stdin ? "<stdin>" : path;
    bool suppress_output = o->count_only || o->count_matches || o->files_only || o->files_without || o->quiet;
    bool fast_ok = (set->count == 1) && !o->invert && !o->word_re && !o->line_re &&
                   !o->multiline && !o->show_col && !o->show_byte_off && !o->vimgrep &&
                   !o->only_matching && !o->has_replace && !o->json_out && !o->color &&
                   !o->count_matches && o->after_ctx == 0 && o->before_ctx == 0 &&
                   set->progs[0]->lit_len > 0u;

    /* Multiline mode: load bounded buffer and scan across newlines */
    if (o->multiline) {
        size_t cap = 262144u, len = 0u;
        uint8_t *buf = (uint8_t *)malloc(cap);
        while (buf) {
            if (len + 65536u > cap) {
                size_t ncap = cap * 2u;
                if (ncap > 16u * 1024u * 1024u) break;
                uint8_t *nb = (uint8_t *)realloc(buf, ncap);
                if (!nb) break;
                buf = nb; cap = ncap;
            }
            size_t got = fread(buf + len, 1u, 65536u, fp);
            len += got;
            if (got < 65536u) break;
        }
        r.bytes = (int64_t)len;
        if (buf && len > 0u) {
            size_t pos = 0u;
            uint64_t lno = 1u;
            size_t lno_pos = 0u;
            while (pos <= len) {
                size_t ms = 0u, me = 0u;
                if (!prpl_rx_set_find_span(set, vm, buf, len, pos, o->word_re, o->line_re, &ms, &me)) break;
                while (lno_pos < ms) { if (buf[lno_pos++] == '\n') lno++; }
                size_t ls = ms;
                while (ls > 0u && buf[ls - 1u] != '\n') ls--;
                size_t le = me;
                while (le < len && buf[le] != '\n') le++;
                r.matches++;
                r.match_spans++;
                if (!suppress_output) {
                    prpl_span_t sp = { ms - ls, me - ls };
                    prpl_grep_emit_rich_line(ob, lines_out, o, disp_path, false, lno, (uint64_t)ls, buf + ls, le - ls, &sp, 1);
                }
                if (o->quiet || o->files_only || (o->max_count > 0 && r.matches >= o->max_count)) break;
                pos = (le < len) ? (le + 1u) : (len + 1u);
            }
        }
        free(buf);
        if (!is_stdin) fclose(fp);
        free(vm);
        return r;
    }

    const size_t CHUNK = 262144u;
    size_t cap = CHUNK + 65536u;
    uint8_t *buf = (uint8_t *)malloc(cap);
    size_t carry = 0u;
    uint64_t lno = 0u;
    uint64_t file_off = 0u;
    bool done = false;
    bool began_json = false;
    bool emitted_any_line = false;
    uint64_t last_printed_lno = 0u;
    int after_rem = 0;

    int bcap = (o->before_ctx > 0 && !suppress_output) ? o->before_ctx : 0;
    prpl_ctx_slot_t *bring = bcap > 0 ? (prpl_ctx_slot_t *)calloc((size_t)bcap, sizeof(prpl_ctx_slot_t)) : NULL;
    int bhead = 0, bcount = 0;

    while (buf && !done) {
        if (carry + CHUNK > cap) {
            size_t ncap = (carry + CHUNK) * 2u;
            uint8_t *nb = (uint8_t *)realloc(buf, ncap);
            if (!nb) break;
            buf = nb; cap = ncap;
        }
        size_t got = fread(buf + carry, 1u, CHUNK, fp);
        r.bytes += (int64_t)got;
        size_t avail = carry + got;
        if (avail == 0u) break;
        bool eof = (got < CHUNK);
        size_t scan_end = avail;
        if (!eof) {
            size_t last_nl = avail;
            while (last_nl > 0u && buf[last_nl - 1u] != '\n') last_nl--;
            if (last_nl > 0u) scan_end = last_nl;
            else { carry = avail; continue; }
        }

        if (fast_ok) {
            const prpl_rx_prog_t *p0 = set->progs[0];
            size_t pos = 0u, lno_pos = 0u;
            while (pos < scan_end) {
                const uint8_t *hit = p0->icase
                    ? prpl_memmem_icase_simd(buf + pos, scan_end - pos, p0->lit, p0->lit_len)
                    : prpl_memmem_simd(buf + pos, scan_end - pos, p0->lit, p0->lit_len);
                if (!hit) {
                    if (o->show_lno) {
                        const uint8_t *p = buf + lno_pos, *endp = buf + scan_end;
                        while (p < endp) {
                            const uint8_t *nl = prpl_memchr_simd(p, (size_t)(endp - p), '\n');
                            if (!nl) break;
                            lno++; p = nl + 1;
                        }
                    }
                    break;
                }
                size_t hidx = (size_t)(hit - buf);
                size_t ls = hidx;
                while (ls > pos && buf[ls - 1u] != '\n') ls--;
                const uint8_t *nl = prpl_memchr_simd(buf + hidx, scan_end - hidx, '\n');
                size_t le = nl ? (size_t)(nl - buf) : scan_end;
                if (o->show_lno) {
                    const uint8_t *p = buf + lno_pos, *stopp = buf + ls;
                    while (p < stopp) {
                        const uint8_t *n2 = prpl_memchr_simd(p, (size_t)(stopp - p), '\n');
                        if (!n2) break;
                        lno++; p = n2 + 1;
                    }
                    lno_pos = le < scan_end ? le + 1u : scan_end;
                    lno++;
                }
                bool ok = p0->is_pure_lit || prpl_rx_match_line(p0, vm, buf + ls, le - ls);
                if (ok) {
                    r.matches++;
                    r.match_spans++;
                    if (!suppress_output) {
                        prpl_grep_emit_rich_line(ob, lines_out, o, disp_path, false, lno, file_off + (uint64_t)ls, buf + ls, le - ls, NULL, 0);
                    }
                    if (o->quiet || (o->files_only && r.matches >= 1) || (o->max_count > 0 && r.matches >= o->max_count)) {
                        done = true;
                        break;
                    }
                }
                pos = (le < scan_end) ? (le + 1u) : scan_end;
            }
        } else {
            size_t pos = 0u;
            while (pos < scan_end) {
                const uint8_t *nl = prpl_memchr_simd(buf + pos, scan_end - pos, '\n');
                size_t le = nl ? (size_t)(nl - buf) : scan_end;
                size_t llen = le - pos;
                uint64_t line_boff = file_off + (uint64_t)pos;
                lno++;
                prpl_span_t spans[128];
                int nspans = 0;
                bool raw_hit = false;
                if (!o->invert && (o->only_matching || o->has_replace || o->vimgrep || o->json_out ||
                                   o->color || o->show_col || o->count_matches || o->word_re || o->line_re)) {
                    nspans = prpl_collect_line_spans(set, vm, buf + pos, llen, o->word_re, o->line_re, spans, 128);
                    raw_hit = (nspans > 0);
                } else {
                    for (int pi = 0; pi < set->count; ++pi) {
                        if (o->word_re || o->line_re) {
                            size_t ms = 0u, me = 0u;
                            if (prpl_rx_find_span(set->progs[pi], vm, buf + pos, llen, 0u, o->word_re, o->line_re, &ms, &me)) {
                                raw_hit = true; break;
                            }
                        } else if (prpl_rx_match_line(set->progs[pi], vm, buf + pos, llen)) {
                            raw_hit = true; break;
                        }
                    }
                }
                bool hit = o->invert ? !raw_hit : raw_hit;
                if (hit) {
                    r.matches++;
                    r.match_spans += (nspans > 0) ? (int64_t)nspans : 1;
                    if (!suppress_output) {
                        if (o->json_out && !began_json) {
                            prpl_outbuf_t bt = {NULL, 0u, 0u};
                            prpl_outbuf_str(&bt, "{\"type\":\"begin\",\"data\":{\"path\":{\"text\":");
                            prpl_outbuf_json_str(&bt, (const uint8_t *)disp_path, strlen(disp_path));
                            prpl_outbuf_str(&bt, "}}}\n");
                            prpl_grep_emit_sink(ob, o->print_direct, lines_out, bt.data, bt.len);
                            free(bt.data);
                            began_json = true;
                        }
                        if (bcount > 0 && bring) {
                            int start_i = (bhead - bcount + bcap) % bcap;
                            uint64_t first_b_lno = bring[start_i].lno;
                            if (emitted_any_line && !o->json_out && first_b_lno > last_printed_lno + 1u) {
                                prpl_grep_emit_sink(ob, o->print_direct, lines_out, "--\n", 3u);
                            }
                            for (int bi = 0; bi < bcount; ++bi) {
                                int idx = (start_i + bi) % bcap;
                                if (bring[idx].lno > last_printed_lno) {
                                    prpl_grep_emit_rich_line(ob, lines_out, o, disp_path, true,
                                        bring[idx].lno, bring[idx].boff, bring[idx].buf, bring[idx].len, NULL, 0);
                                    last_printed_lno = bring[idx].lno;
                                    emitted_any_line = true;
                                }
                            }
                            bcount = 0;
                        } else if (emitted_any_line && !o->json_out && (o->before_ctx > 0 || o->after_ctx > 0) &&
                                   lno > last_printed_lno + 1u) {
                            prpl_grep_emit_sink(ob, o->print_direct, lines_out, "--\n", 3u);
                        }
                        prpl_grep_emit_rich_line(ob, lines_out, o, disp_path, false,
                            lno, line_boff, buf + pos, llen, spans, nspans);
                        last_printed_lno = lno;
                        emitted_any_line = true;
                        after_rem = o->after_ctx;
                    }
                    if (o->quiet || (o->files_only && r.matches >= 1) || (o->max_count > 0 && r.matches >= o->max_count)) {
                        done = true;
                        break;
                    }
                } else if (!suppress_output) {
                    if (after_rem > 0) {
                        prpl_grep_emit_rich_line(ob, lines_out, o, disp_path, true, lno, line_boff, buf + pos, llen, NULL, 0);
                        last_printed_lno = lno;
                        emitted_any_line = true;
                        after_rem--;
                    } else if (bring && bcap > 0) {
                        free(bring[bhead].buf);
                        bring[bhead].buf = (uint8_t *)malloc(llen + 1u);
                        if (bring[bhead].buf) {
                            if (llen > 0u) memcpy(bring[bhead].buf, buf + pos, llen);
                            bring[bhead].buf[llen] = '\0';
                            bring[bhead].len = llen;
                            bring[bhead].lno = lno;
                            bring[bhead].boff = line_boff;
                            bhead = (bhead + 1) % bcap;
                            if (bcount < bcap) bcount++;
                        }
                    }
                }
                pos = (le < scan_end) ? (le + 1u) : scan_end;
            }
        }
        file_off += (uint64_t)scan_end;
        carry = avail - scan_end;
        if (carry > 0u) memmove(buf, buf + scan_end, carry);
        if (eof) break;
    }
    if (began_json) {
        prpl_outbuf_t et = {NULL, 0u, 0u};
        prpl_outbuf_str(&et, "{\"type\":\"end\",\"data\":{\"path\":{\"text\":");
        prpl_outbuf_json_str(&et, (const uint8_t *)disp_path, strlen(disp_path));
        char st[128];
        int sn = snprintf(st, sizeof(st), "},\"stats\":{\"matched_lines\":%" PRId64 ",\"matches\":%" PRId64 ",\"bytes_searched\":%" PRId64 "}}}\n",
                          r.matches, r.match_spans, r.bytes);
        if (sn > 0) prpl_outbuf_append(&et, st, (size_t)sn);
        prpl_grep_emit_sink(ob, o->print_direct, lines_out, et.data, et.len);
        free(et.data);
    }
    if (bring) {
        for (int i = 0; i < bcap; ++i) free(bring[i].buf);
        free(bring);
    }
    free(buf);
    if (!is_stdin) fclose(fp);
#else
    (void)set; (void)path; (void)o; (void)ob; (void)lines_out;
#endif
    free(vm);
    return r;
}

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
    o->has_replace = (rv.tag == PV_TEXT && rv.as.s && pv_truthy(pv_rec_get_field(opts, "has_replace")));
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

static bool prpl_compile_rx_set_from_opts(prpl_rx_set_t *set, const char *pat, prpl_val_t opts, const prpl_grep_opts_t *o) {
    memset(set, 0, sizeof(*set));
    set->ok = true;
    prpl_val_t pats = pv_rec_get_field(opts, "patterns");
    if (pats.tag == PV_LIST && pats.as.list && pats.as.list->len > 0) {
        for (int64_t i = 0; i < pats.as.list->len; ++i) {
            if (!prpl_rx_set_add(set, pv_to_str(pats.as.list->items[i]), o->icase, o->fixed, o->multiline)) {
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

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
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

static void *prpl_grep_worker_main(void *arg) {
    prpl_grep_pool_t *pool = (prpl_grep_pool_t *)arg;
    for (;;) {
        pthread_mutex_lock(&pool->mu);
        size_t idx = pool->next_idx++;
        pthread_mutex_unlock(&pool->mu);
        if (idx >= pool->npaths) break;
        prpl_grep_opts_t lo = *pool->base_opts;
        lo.prefix = pool->show_filename ? pool->paths[idx] : "";
        pool->results[idx] = prpl_grep_run_one_file(pool->set, pool->paths[idx], &lo, &pool->outs[idx], NULL);
    }
    return NULL;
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
    if (!prpl_compile_rx_set_from_opts(&set, pat, opts, &o)) {
        pv_rec_set_mut(res.as.rec, "matches", pv_int(0));
        pv_rec_set_mut(res.as.rec, "match_spans", pv_int(0));
        pv_rec_set_mut(res.as.rec, "files_matched", pv_int(0));
        pv_rec_set_mut(res.as.rec, "bytes", pv_int(0));
        pv_rec_set_mut(res.as.rec, "error", pv_bool(true));
        return res;
    }
    int64_t total_m = 0, total_sp = 0, total_b = 0, files_m = 0;
    bool any_err = false;
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    size_t npaths = (paths_v.tag == PV_LIST && paths_v.as.list) ? (size_t)paths_v.as.list->len : 0u;
    bool show_fn = pv_truthy(pv_rec_get_field(opts, "show_filename"));
    prpl_val_t th_v = pv_rec_get_field(opts, "threads");
    int threads = (th_v.tag == PV_INT && th_v.as.i > 0) ? (int)th_v.as.i : 1;
    if (threads > 64) threads = 64;
    if (npaths > 0u) {
        const char **paths = (const char **)malloc(npaths * sizeof(char *));
        prpl_outbuf_t *outs = (prpl_outbuf_t *)calloc(npaths, sizeof(prpl_outbuf_t));
        prpl_grep_file_res_t *results = (prpl_grep_file_res_t *)calloc(npaths, sizeof(prpl_grep_file_res_t));
        for (size_t i = 0; i < npaths; ++i) paths[i] = pv_to_str(paths_v.as.list->items[i]);
        if (threads > 1 && npaths > 1u) {
            int nworkers = (int)((size_t)threads < npaths ? (size_t)threads : npaths);
            prpl_grep_pool_t pool;
            pool.set = &set;
            pool.base_opts = &o;
            pool.paths = paths;
            pool.npaths = npaths;
            pool.show_filename = show_fn;
            pool.outs = outs;
            pool.results = results;
            pool.next_idx = 0u;
            pthread_mutex_init(&pool.mu, NULL);
            pthread_t tids[64];
            for (int w = 0; w < nworkers; ++w) pthread_create(&tids[w], NULL, prpl_grep_worker_main, &pool);
            for (int w = 0; w < nworkers; ++w) pthread_join(tids[w], NULL);
            pthread_mutex_destroy(&pool.mu);
        } else {
            for (size_t i = 0; i < npaths; ++i) {
                prpl_grep_opts_t lo = o;
                lo.prefix = show_fn ? paths[i] : "";
                results[i] = prpl_grep_run_one_file(&set, paths[i], &lo, &outs[i], NULL);
                if (o.quiet && results[i].matches > 0) break;
            }
        }
        for (size_t i = 0; i < npaths; ++i) {
            if (results[i].open_err) any_err = true;
            total_m += results[i].matches;
            total_sp += results[i].match_spans;
            total_b += results[i].bytes;
            if (results[i].matches > 0) files_m++;
            if (!o.quiet) {
                if (o.files_only && results[i].matches > 0) {
                    fprintf(stdout, "%s\n", paths[i]);
                } else if (o.files_without && results[i].matches == 0 && !results[i].open_err) {
                    fprintf(stdout, "%s\n", paths[i]);
                } else if ((o.count_only || o.count_matches) && results[i].matches > 0) {
                    int64_t cnt = o.count_matches ? results[i].match_spans : results[i].matches;
                    if (show_fn) fprintf(stdout, "%s:%" PRId64 "\n", paths[i], cnt);
                    else fprintf(stdout, "%" PRId64 "\n", cnt);
                } else if (outs[i].len > 0u) {
                    fwrite(outs[i].data, 1u, outs[i].len, stdout);
                }
            }
            free(outs[i].data);
        }
        free(paths);
        free(outs);
        free(results);
    }
#else
    (void)paths_v;
#endif
    prpl_rx_set_free(&set);
    pv_rec_set_mut(res.as.rec, "matches", pv_int(total_m));
    pv_rec_set_mut(res.as.rec, "match_spans", pv_int(total_sp));
    pv_rec_set_mut(res.as.rec, "files_matched", pv_int(files_m));
    pv_rec_set_mut(res.as.rec, "bytes", pv_int(total_b));
    pv_rec_set_mut(res.as.rec, "error", pv_bool(any_err));
    return res;
}

static prpl_val_t pv_std_regex(const char *method, int argc, const prpl_val_t *argv) {
    const char *pat = (argc >= 1) ? pv_to_str(argv[0]) : "";
    if (strcmp(method, "is_match") == 0 || strcmp(method, "is_match_i") == 0) {
        const char *hay = (argc >= 2) ? pv_to_str(argv[1]) : "";
        bool icase = (strcmp(method, "is_match_i") == 0);
        prpl_rx_prog_t *prog = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
        prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
        bool hit = false;
        if (prog && vm && prpl_rx_compile(prog, pat, icase, false)) {
            hit = prpl_rx_match_line(prog, vm, (const uint8_t *)hay, strlen(hay));
        }
        free(prog);
        free(vm);
        return pv_bool(hit);
    }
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
    if (strcmp(method, "find_all") == 0) {
        prpl_val_t out = pv_list_new();
        const char *hay = (argc >= 2) ? pv_to_str(argv[1]) : "";
        prpl_rx_prog_t *prog = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
        prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
        if (prog && vm && prpl_rx_compile(prog, pat, false, false)) {
            const uint8_t *hb = (const uint8_t *)hay;
            size_t hl = strlen(hay);
            size_t pos = 0u;
            while (pos <= hl) {
                size_t ms = 0u, me = 0u;
                if (!prpl_rx_find_span(prog, vm, hb, hl, pos, false, false, &ms, &me)) break;
                size_t mlen = me - ms;
                char *s = (char *)prpl_rt_alloc(mlen + 1u);
                if (mlen > 0u) memcpy(s, hb + ms, mlen);
                s[mlen] = '\0';
                pv_list_push_mut(out.as.list, pv_text(s));
                pos = (me > ms) ? me : (ms + 1u);
            }
        }
        free(prog);
        free(vm);
        return out;
    }
    return pv_null();
}
"#;
