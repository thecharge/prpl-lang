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

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
enum { PRPL_GREP_CHUNK = 262144, PRPL_GREP_BLOCK = 65536, PRPL_MULTILINE_MAX = 16 * 1024 * 1024 };

typedef struct {
    const prpl_rx_set_t *set;
    prpl_rx_span_vm_t *vm;
    prpl_rx_spans spans;
    const prpl_grep_opts_t *opts;
    const char *path;
    prpl_outbuf_t *out;
    prpl_val_t *lines;
    prpl_grep_file_res_t result;
    prpl_ctx_slot_t *previous;
    int capacity, head, count, after;
    bool quiet_output, spans_required, json_started;
    uint64_t line_number, file_offset, last_printed;
} prpl_grep_scan;

static bool prpl_grep_needs_spans(const prpl_grep_opts_t *o) {
    return o->only_matching || o->has_replace || o->vimgrep || o->json_out || o->color ||
           o->show_col || o->count_matches || o->word_re || o->line_re;
}

static bool prpl_grep_can_prefilter(const prpl_grep_scan *s) {
    const prpl_grep_opts_t *o = s->opts;
    return s->set->count == 1 && s->set->progs[0]->lit_len && !s->spans_required && !o->invert &&
           !o->show_byte_off && !o->after_ctx && !o->before_ctx;
}

static bool prpl_grep_finished(const prpl_grep_scan *s) {
    return s->opts->quiet || s->opts->files_only ||
           (s->opts->max_count > 0 && s->result.matches >= s->opts->max_count);
}

static void prpl_grep_line(prpl_grep_scan *s, prpl_ctx_slot_t line, bool context,
                           const prpl_span_t *spans, int count) {
    prpl_grep_emit_rich_line(s->out, s->lines, s->opts, s->path, context, line.lno, line.boff,
                             line.buf, line.len, spans, count);
    s->last_printed = line.lno;
}

static void prpl_grep_context_gap(const prpl_grep_scan *s, uint64_t next) {
    if (s->last_printed && next > s->last_printed && next - s->last_printed > 1 &&
        !s->opts->json_out)
        prpl_grep_emit_sink(s->out, s->opts->print_direct, s->lines, "--\n", 3);
}

static void prpl_grep_before(prpl_grep_scan *s) {
    if (!s->count) {
        if (s->opts->before_ctx || s->opts->after_ctx)
            prpl_grep_context_gap(s, s->line_number);
        return;
    }
    int start = s->head - s->count;
    if (start < 0)
        start += s->capacity;
    prpl_grep_context_gap(s, s->previous[start].lno);
    for (int i = 0; i < s->count; ++i) {
        prpl_ctx_slot_t line = s->previous[start];
        if (line.lno > s->last_printed)
            prpl_grep_line(s, line, true, NULL, 0);
        if (++start == s->capacity)
            start = 0;
    }
    s->count = 0;
}

static void prpl_grep_unmatched(prpl_grep_scan *s, prpl_ctx_slot_t line) {
    if (s->quiet_output)
        return;
    if (s->after > 0) {
        prpl_grep_line(s, line, true, NULL, 0);
        --s->after;
    } else if (s->previous) {
        uint8_t *copy = malloc(line.len + 1);
        if (!copy)
            return;
        memcpy(copy, line.buf, line.len);
        copy[line.len] = 0;
        free(s->previous[s->head].buf);
        line.buf = copy;
        s->previous[s->head] = line;
        if (++s->head == s->capacity)
            s->head = 0;
        if (s->count < s->capacity)
            ++s->count;
    }
}

static void prpl_grep_json_boundary(prpl_grep_scan *s, bool begin) {
    prpl_outbuf_t json = {0};
    prpl_outbuf_str(&json, begin ? "{\"type\":\"begin\",\"data\":{\"path\":{\"text\":"
                                 : "{\"type\":\"end\",\"data\":{\"path\":{\"text\":");
    prpl_outbuf_json_str(&json, (const uint8_t *)s->path, strlen(s->path));
    if (begin)
        prpl_outbuf_str(&json, "}}}\n");
    else {
        char stats[160];
        int n = snprintf(stats, sizeof(stats),
                         "},\"stats\":{\"matched_lines\":%" PRId64 ",\"matches\":%" PRId64
                         ",\"bytes_searched\":%" PRId64 "}}}\n",
                         s->result.matches, s->result.match_spans, s->result.bytes);
        if (n > 0 && (size_t)n < sizeof(stats))
            prpl_outbuf_append(&json, stats, (size_t)n);
    }
    prpl_grep_emit_sink(s->out, s->opts->print_direct, s->lines, json.data, json.len);
    free(json.data);
}

static bool prpl_grep_line_matches(prpl_grep_scan *s, prpl_ctx_slot_t line, int *count) {
    const prpl_grep_opts_t *o = s->opts;
    if (!o->invert && s->spans_required) {
        *count = prpl_collect_line_spans(s->set, s->vm, line.buf, line.len, o->word_re, o->line_re,
                                         s->quiet_output ? NULL : &s->spans);
        return *count > 0;
    }
    for (int i = 0; i < s->set->count; ++i) {
        if (o->word_re || o->line_re) {
            size_t start, end;
            if (prpl_rx_find_span(s->set->progs[i], s->vm, line.buf, line.len, 0, o->word_re,
                                  o->line_re, &start, &end))
                return !o->invert;
        } else if (prpl_rx_match_line(s->set->progs[i], &s->vm->active, line.buf, line.len))
            return !o->invert;
    }
    return o->invert;
}

static bool prpl_grep_scan_lines(prpl_grep_scan *s, uint8_t *buf, size_t size) {
    for (size_t pos = 0; pos < size;) {
        const uint8_t *nl = prpl_memchr_simd(buf + pos, size - pos, '\n');
        size_t end = nl ? (size_t)(nl - buf) : size;
        prpl_ctx_slot_t line = {buf + pos, end - pos, ++s->line_number, s->file_offset + pos};
        pos = nl ? end + 1 : size;
        int count = 0;
        if (!prpl_grep_line_matches(s, line, &count)) {
            if (count < 0) {
                s->result.open_err = true;
                return true;
            }
            prpl_grep_unmatched(s, line);
            continue;
        }
        ++s->result.matches;
        s->result.match_spans += count ? count : 1;
        if (!s->quiet_output) {
            if (s->opts->json_out && !s->json_started) {
                prpl_grep_json_boundary(s, true);
                s->json_started = true;
            }
            prpl_grep_before(s);
            prpl_grep_line(s, line, false, s->spans.data, count);
            s->after = s->opts->after_ctx;
        }
        if (prpl_grep_finished(s))
            return true;
    }
    return false;
}

static uint64_t prpl_count_newlines(const uint8_t *p, const uint8_t *end) {
    uint64_t count = 0;
    while (p < end) {
        const uint8_t *nl = prpl_memchr_simd(p, (size_t)(end - p), '\n');
        if (!nl)
            break;
        ++count;
        p = nl + 1;
    }
    return count;
}

static bool prpl_grep_scan_literal(prpl_grep_scan *s, uint8_t *buf, size_t size) {
    const prpl_rx_prog_t *rx = s->set->progs[0];
    for (size_t pos = 0; pos < size;) {
        const uint8_t *hit = prpl_rx_literal_hit(rx, buf + pos, size - pos);
        if (!hit) {
            if (s->opts->show_lno)
                s->line_number += prpl_count_newlines(buf + pos, buf + size);
            break;
        }
        size_t start = (size_t)(hit - buf);
        while (start > pos && buf[start - 1] != '\n')
            --start;
        const uint8_t *nl = prpl_memchr_simd(hit, (size_t)(buf + size - hit), '\n');
        size_t end = nl ? (size_t)(nl - buf) : size;
        if (s->opts->show_lno)
            s->line_number += 1 + prpl_count_newlines(buf + pos, buf + start);
        pos = nl ? end + 1 : size;
        if (!rx->is_pure_lit && !prpl_rx_match_line(rx, &s->vm->active, buf + start, end - start))
            continue;
        ++s->result.matches;
        ++s->result.match_spans;
        if (!s->quiet_output) {
            prpl_ctx_slot_t line = {buf + start, end - start, s->line_number,
                                    s->file_offset + start};
            prpl_grep_line(s, line, false, NULL, 0);
        }
        if (prpl_grep_finished(s))
            return true;
    }
    return false;
}

static size_t prpl_complete_lines(const uint8_t *buf, size_t size) {
    while (size && buf[size - 1] != '\n')
        --size;
    return size;
}

static void prpl_grep_chunks(prpl_grep_scan *s, FILE *fp) {
    size_t cap = PRPL_GREP_CHUNK + PRPL_GREP_BLOCK, carry = 0;
    uint8_t *buf = malloc(cap);
    bool fast = prpl_grep_can_prefilter(s);
    while (buf) {
        if (cap - carry < PRPL_GREP_CHUNK) {
            if (carry > SIZE_MAX / 2 - PRPL_GREP_CHUNK)
                break;
            size_t next = 2 * (carry + PRPL_GREP_CHUNK);
            uint8_t *grown = realloc(buf, next);
            if (!grown)
                break;
            buf = grown;
            cap = next;
        }
        size_t got = fread(buf + carry, 1, PRPL_GREP_CHUNK, fp);
        s->result.bytes += (int64_t)got;
        size_t available = carry + got;
        size_t end = got < PRPL_GREP_CHUNK ? available : prpl_complete_lines(buf, available);
        if (fast ? prpl_grep_scan_literal(s, buf, end) : prpl_grep_scan_lines(s, buf, end))
            break;
        if (got < PRPL_GREP_CHUNK)
            break;
        s->file_offset += end;
        carry = available - end;
        if (end && carry)
            memmove(buf, buf + end, carry);
    }
    free(buf);
}

static uint8_t *prpl_grep_multiline_input(FILE *fp, size_t *len) {
    size_t cap = PRPL_GREP_CHUNK;
    uint8_t *buf = malloc(cap);
    while (buf) {
        if (cap - *len < PRPL_GREP_BLOCK) {
            if (cap >= PRPL_MULTILINE_MAX)
                break;
            uint8_t *grown = realloc(buf, cap * 2);
            if (!grown)
                break;
            buf = grown;
            cap *= 2;
        }
        size_t got = fread(buf + *len, 1, PRPL_GREP_BLOCK, fp);
        *len += got;
        if (got < PRPL_GREP_BLOCK)
            break;
    }
    return buf;
}

static void prpl_grep_multiline(prpl_grep_scan *s, FILE *fp) {
    size_t size = 0, previous = 0;
    uint8_t *buf = prpl_grep_multiline_input(fp, &size);
    s->result.bytes = (int64_t)size;
    s->line_number = 1;
    for (size_t pos = 0; size && pos <= size;) {
        size_t start, end;
        if (!prpl_rx_set_find_span(s->set, s->vm, buf, size, pos, s->opts->word_re,
                                   s->opts->line_re, &start, &end))
            break;
        s->line_number += prpl_count_newlines(buf + previous, buf + start);
        previous = start;
        size_t from = start, to = end;
        while (from && buf[from - 1] != '\n')
            --from;
        while (to < size && buf[to] != '\n')
            ++to;
        ++s->result.matches;
        ++s->result.match_spans;
        if (!s->quiet_output) {
            prpl_span_t span = {start - from, end - from};
            prpl_ctx_slot_t line = {buf + from, to - from, s->line_number, from};
            prpl_grep_line(s, line, false, &span, 1);
        }
        if (prpl_grep_finished(s))
            break;
        pos = to + 1;
    }
    free(buf);
}
static void prpl_grep_scan_input(prpl_grep_scan *s, FILE *fp) {
    if (s->opts->multiline)
        prpl_grep_multiline(s, fp);
    else {
        if (s->opts->before_ctx > 0 && !s->quiet_output) {
            s->capacity = s->opts->before_ctx;
            s->previous = calloc((size_t)s->capacity, sizeof(*s->previous));
        }
        prpl_grep_chunks(s, fp);
        if (s->json_started)
            prpl_grep_json_boundary(s, false);
        if (s->previous) {
            for (int i = 0; i < s->capacity; ++i)
                free(s->previous[i].buf);
            free(s->previous);
        }
    }
}
#endif

static prpl_grep_file_res_t prpl_grep_run_one_file(const prpl_rx_set_t *set, const char *path,
                                                   const prpl_grep_opts_t *o, prpl_outbuf_t *ob,
                                                   prpl_val_t *lines_out) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    bool is_stdin = !strcmp(path, "-");
    prpl_grep_scan s = {
        .set = set, .opts = o, .path = is_stdin ? "<stdin>" : path, .out = ob, .lines = lines_out};
    s.vm = calloc(1, sizeof(*s.vm));
    if (!s.vm) {
        s.result.open_err = true;
        return s.result;
    }
    FILE *fp = is_stdin ? stdin : fopen(path, "rb");
    if (fp) {
        s.quiet_output =
            o->count_only || o->count_matches || o->files_only || o->files_without || o->quiet;
        s.spans_required = prpl_grep_needs_spans(o);
        prpl_grep_scan_input(&s, fp);
        if (!is_stdin)
            fclose(fp);
    } else
        s.result.open_err = true;
    free(s.spans.data);
    free(s.vm);
    return s.result;
#else
    (void)set;
    (void)path;
    (void)o;
    (void)ob;
    (void)lines_out;
    return (prpl_grep_file_res_t){0};
#endif
}
