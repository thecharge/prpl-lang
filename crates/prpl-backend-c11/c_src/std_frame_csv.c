#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
#include <errno.h>

static bool pv_csv_marker(prpl_val_t v) {
    return v.tag == PV_TEXT && *v.as.s && !strpbrk(v.as.s, ",\"\r\n");
}

static const char *pv_skip_digits(const char *p) {
    while (*p >= '0' && *p <= '9')
        ++p;
    return p;
}

static bool pv_frame_valid_float(const char *s, const char **end_out) {
    const char *p = s + (*s == '+' || *s == '-');
    const char *after_int = pv_skip_digits(p);
    bool has_digit = after_int > p;
    p = after_int;
    if (*p == '.') {
        ++p;
        const char *after_frac = pv_skip_digits(p);
        has_digit = has_digit || after_frac > p;
        p = after_frac;
    }
    if (!has_digit)
        return false;
    if (*p == 'e' || *p == 'E') {
        ++p;
        p += (*p == '+' || *p == '-');
        const char *after_exp = pv_skip_digits(p);
        if (after_exp == p)
            return false;
        p = after_exp;
    }
    if (*p != '\0')
        return false;
    *end_out = p;
    return true;
}

static bool pv_frame_parse_number(const char *text, prpl_val_t dtype, prpl_val_t *out) {
    if (!*text)
        return false;
    if (pv_frame_type(dtype) == PV_FLOAT) {
        const char *end = NULL;
        if (!pv_frame_valid_float(text, &end))
            return false;
        double value = pv_json_decimal(text, end);
        if (!isfinite(value))
            return false;
        *out = pv_float(value);
        return true;
    }
    if (strspn(text, "0123456789+-") != strlen(text))
        return false;
    char *end = NULL;
    errno = 0;
    long long value = strtoll(text, &end, 10);
    if (*end || errno == ERANGE)
        return false;
    *out = pv_int((int64_t)value);
    return pv_frame_fits(*out, dtype);
}

static bool pv_frame_parse_cell(const char *text, prpl_val_t dtype, prpl_val_t *out) {
    switch (pv_frame_type(dtype)) {
    case PV_TEXT:
        *out = pv_text(prpl_rt_strdup(text));
        return true;
    case PV_BOOL:
        if (!strcmp(text, "true"))
            *out = pv_bool(true);
        else if (!strcmp(text, "false"))
            *out = pv_bool(false);
        else
            return false;
        return true;
    case PV_INT:
    case PV_FLOAT:
        return pv_frame_parse_number(text, dtype, out);
    default:
        return false;
    }
}

typedef struct {
    pv_frame_t table;
    const char *marker;
    int64_t row, col;
    bool filling, quoted, closed, started, skip_lf;
    prpl_sbuf_t cell;
} pv_csv_reader;

static bool pv_csv_header(pv_csv_reader *r, const char *name) {
    if (!*name)
        return false;
    for (int64_t i = 0; i < r->col; ++i)
        if (!strcmp(r->table.cols[i].name.as.s, name))
            return false;
    r->table.cols[r->col].name = pv_text(prpl_rt_strdup(name));
    return true;
}

static bool pv_csv_store(pv_csv_reader *r, const char *text) {
    pv_column_t col = r->table.cols[r->col];
    prpl_val_t item = pv_frame_placeholder(col.dtype);
    if (strcmp(text, r->marker)) {
        if (!pv_frame_parse_cell(text, col.dtype, &item))
            return false;
        pv_frame_mark(col.bits, r->row - 1);
    }
    pv_list_push_mut(col.data.as.list, item);
    return true;
}

// The count pass fixes the output sizes. The fill pass reuses one scratch cell.
static bool pv_csv_finish(pv_csv_reader *r, bool newline) {
    if (r->col >= r->table.width)
        return false;
    const char *text = r->cell.len ? r->cell.data : "";
    if (!r->row && !r->filling && !pv_csv_header(r, text))
        return false;
    if (r->row && r->filling && !pv_csv_store(r, text))
        return false;
    r->cell.len = 0;
    r->started = r->closed = false;
    ++r->col;
    if (!newline)
        return true;
    if (r->col != r->table.width || r->row == INT64_MAX)
        return false;
    r->col = 0;
    ++r->row;
    return true;
}

static void pv_csv_bytes(pv_csv_reader *r, const char *ch, size_t n) {
    if (n == 0u)
        return;
    if ((r->row == 0) != r->filling)
        sb_append_n(&r->cell, ch, n);
    r->started = true;
}

static bool pv_csv_delimiter(pv_csv_reader *r, char ch) {
    if (ch == ',')
        return pv_csv_finish(r, false);
    r->skip_lf = ch == '\r';
    if (!r->started && !r->col)
        return true;
    return pv_csv_finish(r, true);
}

static bool pv_csv_feed(pv_csv_reader *r, const char *s) {
    const char *end = s + strlen(s);
    while (*s) {
        if (r->skip_lf) {
            r->skip_lf = false;
            if (*s == '\n') {
                ++s;
                continue;
            }
        }
        if (r->quoted) {
            if (*s == '"') {
                r->quoted = false;
                r->closed = true;
                ++s;
            } else {
                const char *next = pv_simd_csv_scan_quoted(s, end);
                pv_csv_bytes(r, s, (size_t)(next - s));
                s = next;
            }
        } else if (*s == '"') {
            if (r->closed)
                pv_csv_bytes(r, s, 1u);
            else if (r->started)
                return false;
            r->started = r->quoted = true;
            r->closed = false;
            ++s;
        } else if (*s == ',' || *s == '\r' || *s == '\n') {
            if (!pv_csv_delimiter(r, *s))
                return false;
            ++s;
        } else if (r->closed) {
            return false;
        } else {
            const char *next = pv_simd_csv_scan_plain(s, end);
            pv_csv_bytes(r, s, (size_t)(next - s));
            s = next;
        }
    }
    return true;
}

static bool pv_csv_walk(pv_csv_reader *r, prpl_val_t chunks) {
    bool first = true;
    for (int64_t i = 0; i < chunks.as.list->len; ++i) {
        const char *s = pv_at(chunks.as.list, i).as.s;
        if (!*s)
            continue;
        if (first && !strncmp(s, "\xef\xbb\xbf", 3))
            s += 3;
        first = false;
        if (!pv_csv_feed(r, s))
            return false;
    }
    if (r->quoted)
        return false;
    if ((r->started || r->col) && !pv_csv_finish(r, true))
        return false;
    return r->row > 0;
}

static prpl_val_t pv_frame_read_csv(const prpl_val_t *args, int line) {
    if (!pv_csv_marker(args[2]))
        return pv_frame_fail(PRPL_MSG_FRAME_MARKER, line);
    int64_t n = pv_frame_len(args[1]);
    if (n <= 0 || (uint64_t)n > SIZE_MAX / sizeof(pv_column_t) ||
        !pv_frame_all(args[0], PV_TEXT, pv_frame_len(args[0])))
        return pv_frame_fail(PRPL_MSG_FRAME_CSV, line);
    pv_frame_t t = {.width = n, .cols = prpl_rt_alloc((size_t)n * sizeof(pv_column_t))};
    pv_csv_reader count = {.table = t};
    if (!pv_csv_walk(&count, args[0]))
        return pv_frame_fail(PRPL_MSG_FRAME_CSV, line);
    t.rows = count.row - 1;
    t.index = pv_frame_list(t.rows);
    for (int64_t i = 0; i < t.rows; ++i)
        pv_list_push_mut(t.index.as.list, pv_int(i));
    for (int64_t i = 0; i < n; ++i) {
        t.cols[i].dtype = pv_at(args[1].as.list, i);
        if (pv_frame_type(t.cols[i].dtype) == PV_NULL)
            return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
        t.cols[i].bits = pv_frame_bits(t.rows, line);
        t.cols[i].data = pv_frame_list(t.rows);
    }
    pv_csv_reader fill = {.table = t, .marker = args[2].as.s, .filling = true};
    if (!pv_csv_walk(&fill, args[0]) || fill.row != count.row)
        return pv_frame_fail(PRPL_MSG_FRAME_CSV, line);
    return pv_frame_assemble(t);
}

static void pv_csv_quote(prpl_sbuf_t *out, const char *s) {
    sb_append_n(out, "\"", 1);
    while (*s) {
        const char *end = strchr(s, '"');
        if (!end) {
            sb_append(out, s);
            break;
        }
        sb_append_n(out, s, (size_t)(end - s));
        sb_append_n(out, "\"\"", 2);
        s = end + 1;
    }
    sb_append_n(out, "\"", 1);
}

static const char *pv_csv_write_cell(prpl_sbuf_t *out, pv_column_t col, int64_t i,
                                     const char *marker) {
    if (!pv_frame_present(col, i)) {
        sb_append(out, marker);
        return NULL;
    }
    prpl_val_t item = pv_at(col.data.as.list, i);
    if (item.tag == PV_FLOAT && !isfinite(item.as.f))
        return PRPL_MSG_FRAME_CSV;
    size_t before = out->len;
    if (item.tag == PV_TEXT) {
        if (!strcmp(marker, item.as.s))
            return PRPL_MSG_FRAME_MARKER;
        pv_csv_quote(out, item.as.s);
    } else {
        pv_fmt_into(out, item, false);
        if (!strcmp(marker, out->data + before))
            return PRPL_MSG_FRAME_MARKER;
    }
    return NULL;
}

static prpl_val_t pv_frame_to_csv(const prpl_val_t *args, int line) {
    if (!pv_csv_marker(args[1]))
        return pv_frame_fail(PRPL_MSG_FRAME_MARKER, line);
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, "copy", args);
    if (err)
        return pv_frame_fail(err, line);
    if (t.width == 0)
        return pv_frame_fail(PRPL_MSG_FRAME_CSV, line);
    prpl_sbuf_t out = {0};
    for (int64_t j = 0; j < t.width; ++j) {
        if (!*t.cols[j].name.as.s)
            return pv_frame_fail(PRPL_MSG_FRAME_CSV, line);
        if (j)
            sb_append_n(&out, ",", 1);
        pv_csv_quote(&out, t.cols[j].name.as.s);
    }
    sb_append_n(&out, "\n", 1);
    for (int64_t i = 0; i < t.rows; ++i) {
        for (int64_t j = 0; j < t.width; ++j) {
            if (j)
                sb_append_n(&out, ",", 1);
            err = pv_csv_write_cell(&out, t.cols[j], i, args[1].as.s);
            if (err)
                return pv_frame_fail(err, line);
        }
        sb_append_n(&out, "\n", 1);
    }
    return pv_text(out.data);
}
#endif
