/* Host file handles share the stream registry and its shutdown cleanup. */
static prpl_val_t pv_open_handle(const pv_builtin_args *call, bool create) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    (void)create;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    if (call->argc != 1 || call->argv[0].tag != PV_TEXT)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
    prpl_fs_node_t *node = calloc(1, sizeof(*node));
    if (!node)
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    node->fp = fopen(call->argv[0].as.s, create ? "wb" : "rb");
    if (!node->fp) {
        free(node);
        return pv_err("IoError", create ? PRPL_MSG_CANNOT_WRITE_FILE : PRPL_MSG_CANNOT_READ_FILE);
    }
    int64_t id = prpl_fs_register(node, true);
    if (!id) {
        prpl_fs_node_close(node);
        free(node);
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    }
    prpl_val_t handle = pv_null();
    handle.tag = PV_FILE;
    handle.as.i = id;
    return handle;
#endif
}

static prpl_val_t pv_invoke_open(const pv_builtin_args *call) {
    return pv_open_handle(call, false);
}

static prpl_val_t pv_invoke_create(const pv_builtin_args *call) {
    return pv_open_handle(call, true);
}

static prpl_val_t pv_invoke_close(const pv_builtin_args *call) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    if (call->argc == 1 && call->argv[0].tag == PV_FILE)
        prpl_fs_release(call->argv[0].as.i);
#else
    (void)call;
#endif
    return pv_null();
}

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
// Read only while the descriptor is pinned. Release the registry before any fallible arena growth.
static bool prpl_read_part(int64_t id, char *bytes, size_t capacity, size_t *used, bool *done) {
    prpl_fs_lock();
    prpl_fs_node_t *node = g_prpl_fs_nodes;
    while (node && node->handle != id)
        node = node->next;
    bool ok = node && node->fp && id > 0;
    while (ok && *used < capacity) {
        int ch = fgetc(node->fp);
        if (ch == EOF || ch == 0) {
            ok = ch == EOF && feof(node->fp) && !ferror(node->fp);
            *done = true;
            break;
        }
        bytes[(*used)++] = (char)ch;
        if (ch == '\n') {
            *done = true;
            break;
        }
    }
    prpl_fs_unlock();
    return ok;
}

static prpl_val_t pv_read_handle_line(prpl_val_t handle) {
    if (handle.tag != PV_FILE)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    prpl_sbuf_t line = {0};
    bool done = false;
    while (!done) {
        char bytes[8192];
        size_t used = 0;
        if (!prpl_read_part(handle.as.i, bytes, sizeof(bytes), &used, &done))
            return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
        if (used)
            sb_append_n(&line, bytes, used);
    }
    if (!line.len)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    while (line.len && (line.data[line.len - 1] == '\r' || line.data[line.len - 1] == '\n'))
        line.data[--line.len] = 0;
    return pv_text(line.data);
}
#endif

static prpl_val_t pv_invoke_read_line(const pv_builtin_args *call) {
    (void)call;
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    if (call->argc == 1)
        return pv_read_handle_line(call->argv[0]);
#ifdef PRPL_TEST_RUNNER
    /* The test host uses the child's input stream only for snapshot verdicts. */
    return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
#else
    prpl_fs_node_t node = {.fp = stdin, .is_stdin = true};
    prpl_file_lines_frame_t frame = {.node = &node, .lcap = 256, .remaining = -1};
    node.buf1 = malloc(frame.lcap);
    if (!node.buf1)
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    prpl_val_t value;
    bool ok = pv_file_lines_step(&frame, &value);
    prpl_fs_node_close(&node);
    if (ok)
        return value;
#endif
#endif
    return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
}

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
static bool pv_row_iter_next(prpl_val_t source, int64_t *idx, prpl_val_t *out) {
    if (source.tag == PV_STREAM)
        return pv_stream_next(source.as.stream, out);
    if (source.tag == PV_LIST && source.as.list && *idx < source.as.list->len) {
        *out = pv_at(source.as.list, (*idx)++);
        return true;
    }
    return false;
}

static bool pv_fp_write_buf(FILE *fp, const prpl_sbuf_t *sb) {
    return !sb->len || fwrite(sb->data, 1u, sb->len, fp) == sb->len;
}

static bool pv_val_json_encodable(prpl_val_t value, int depth) {
    if (depth > 128)
        return false;
    if (value.tag == PV_LIST && value.as.list) {
        for (int64_t i = 0; i < value.as.list->len; ++i)
            if (!pv_val_json_encodable(pv_at(value.as.list, i), depth + 1))
                return false;
        return true;
    }
    if (value.tag == PV_REC && value.as.rec) {
        for (int64_t i = 0; i < value.as.rec->len; ++i)
            if (!pv_val_json_encodable(value.as.rec->entries[i].val, depth + 1))
                return false;
        return true;
    }
    if (value.tag == PV_FLOAT)
        return (value.as.f - value.as.f) == 0.0;
    return value.tag == PV_NULL || value.tag == PV_TEXT || value.tag == PV_DECIMAL ||
           value.tag == PV_BOOL || value.tag == PV_INT;
}

static prpl_val_t pv_abort_stream_write(FILE *fp, const char *path, prpl_val_t err) {
    fclose(fp);
    remove(path);
    return err;
}

static prpl_val_t pv_write_table_row(FILE *fp, const char *path, prpl_val_t header, prpl_val_t rec,
                                     bool write_keys, char sep) {
    prpl_sbuf_t line_buf = {0};
    const char *err = data_write_row(&line_buf, header, rec, write_keys, sep);
    if (err)
        return pv_abort_stream_write(fp, path, data_error(err));
    if (!pv_fp_write_buf(fp, &line_buf))
        return pv_abort_stream_write(fp, path, pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE));
    return pv_null();
}

static prpl_val_t pv_write_table_rows(FILE *fp, const char *path, prpl_val_t rows, char sep) {
    int64_t idx = 0;
    prpl_val_t header = pv_null(), rec = pv_null();
    bool has_header = false;
    while (pv_row_iter_next(rows, &idx, &rec)) {
        if (rec.tag != PV_REC || !rec.as.rec->len)
            return pv_abort_stream_write(fp, path, data_error(PRPL_MSG_EXPECTED_NONEMPTY_RECORDS));
        if (!has_header) {
            header = rec;
            has_header = true;
            prpl_val_t hr = pv_write_table_row(fp, path, header, header, true, sep);
            if (hr.tag == PV_ERR)
                return hr;
        }
        if (rec.as.rec->len != header.as.rec->len)
            return pv_abort_stream_write(fp, path, data_error(PRPL_MSG_INCONSISTENT_COLUMNS));
        prpl_val_t rr = pv_write_table_row(fp, path, header, rec, false, sep);
        if (rr.tag == PV_ERR)
            return rr;
    }
    return fclose(fp) == 0 ? pv_bool(true) : pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
}

static prpl_val_t pv_write_jsonl_rows(FILE *fp, const char *path, prpl_val_t rows) {
    int64_t idx = 0;
    prpl_val_t item = pv_null();
    while (pv_row_iter_next(rows, &idx, &item)) {
        if (!pv_val_json_encodable(item, 0))
            return pv_abort_stream_write(
                fp, path, data_error(PRPL_MSG_EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST));
        prpl_sbuf_t sb = {0};
        pv_json_fmt_into(&sb, item);
        sb_append_n(&sb, "\n", 1);
        if (!pv_fp_write_buf(fp, &sb))
            return pv_abort_stream_write(fp, path, pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE));
    }
    return fclose(fp) == 0 ? pv_bool(true) : pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
}

static prpl_val_t pv_stream_write_json_seq(FILE *fp, const char *path, prpl_val_t val) {
    if (fputc('[', fp) == EOF)
        return pv_abort_stream_write(fp, path, pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE));
    int64_t idx = 0, count = 0;
    prpl_val_t item = pv_null();
    while (pv_row_iter_next(val, &idx, &item)) {
        if (!pv_val_json_encodable(item, 0))
            return pv_abort_stream_write(
                fp, path, data_error(PRPL_MSG_EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST));
        prpl_sbuf_t sb = {0};
        if (count++ > 0)
            sb_append_n(&sb, ",", 1);
        pv_json_fmt_into(&sb, item);
        if (!pv_fp_write_buf(fp, &sb))
            return pv_abort_stream_write(fp, path, pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE));
    }
    bool ended = fputs("]", fp) != EOF;
    if (fclose(fp) != 0 || !ended)
        return pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
    return pv_bool(true);
}

static prpl_val_t pv_write_json_value(FILE *fp, const char *path, prpl_val_t val) {
    if (val.tag == PV_STREAM || val.tag == PV_LIST)
        return pv_stream_write_json_seq(fp, path, val);
    if (!pv_val_json_encodable(val, 0))
        return pv_abort_stream_write(fp, path,
                                     data_error(PRPL_MSG_EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST));
    prpl_sbuf_t sb = {0};
    pv_json_fmt_into(&sb, val);
    bool ok = pv_fp_write_buf(fp, &sb);
    return (fclose(fp) == 0 && ok) ? pv_bool(true) : pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
}

typedef enum { PRPL_TABLE, PRPL_JSON, PRPL_JSONL } prpl_row_format;

static prpl_val_t pv_write_rows(const pv_builtin_args *call, prpl_row_format format, char sep) {
    if (call->argc != 2 || call->argv[1].tag != PV_TEXT)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
    prpl_val_t value = call->argv[0];
    if (format != PRPL_JSON && value.tag != PV_LIST && value.tag != PV_STREAM)
        return data_error(PRPL_MSG_EXPECTED_A_LIST_OF_RECORDS);
    const char *path = call->argv[1].as.s;
    prpl_val_t rows = pv_stream_open(value);
    FILE *fp = fopen(path, "wb");
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_WRITE_FILE);
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    prpl_enter_frame(&guard);
    if (setjmp(guard.jb) != 0) {
        g_prpl_unwind = guard.prev;
        fclose(fp);
        pv_stream_finish(rows);
        prpl_rethrow_fault();
        return pv_null();
    }
    prpl_val_t result;
    if (format == PRPL_TABLE)
        result = pv_write_table_rows(fp, path, rows, sep);
    else if (format == PRPL_JSONL)
        result = pv_write_jsonl_rows(fp, path, rows);
    else
        result = pv_write_json_value(fp, path, rows);
    g_prpl_unwind = guard.prev;
    pv_stream_finish(rows);
    if (g_prpl_in_fault)
        prpl_rethrow_fault();
    return result;
}
#endif

static prpl_val_t pv_invoke_write_csv(const pv_builtin_args *call) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    return pv_write_rows(call, PRPL_TABLE, ',');
#endif
}

static prpl_val_t pv_invoke_write_psv(const pv_builtin_args *call) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    return pv_write_rows(call, PRPL_TABLE, '|');
#endif
}

static prpl_val_t pv_invoke_write_tsv(const pv_builtin_args *call) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    return pv_write_rows(call, PRPL_TABLE, '\t');
#endif
}

static prpl_val_t pv_invoke_write_json(const pv_builtin_args *call) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    return pv_write_rows(call, PRPL_JSON, 0);
#endif
}

static prpl_val_t pv_invoke_write_jsonl(const pv_builtin_args *call) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD)
    (void)call;
    return pv_err("IoError", PRPL_MSG_FILESYSTEM_CAPABILITY_DISABLED_IN_WASI);
#else
    return pv_write_rows(call, PRPL_JSONL, 0);
#endif
}
