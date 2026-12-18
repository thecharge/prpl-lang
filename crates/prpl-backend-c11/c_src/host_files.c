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
    prpl_fs_node_t node = {.fp = stdin, .is_stdin = true};
    prpl_file_lines_frame_t frame = {.node = &node, .lcap = 256};
    node.buf1 = malloc(frame.lcap);
    if (!node.buf1)
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    prpl_val_t value;
    bool ok = pv_file_lines_step(&frame, &value);
    prpl_fs_node_close(&node);
    if (ok)
        return value;
#endif
    return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
}

static prpl_val_t pv_invoke_write_csv(const pv_builtin_args *call) {
    if (call->argc != 2 || call->argv[1].tag != PV_TEXT)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
    prpl_val_t rows = call->argv[0];
    if (rows.tag == PV_STREAM)
        rows = pv_stream_collect(rows);
    prpl_val_t encoded = data_table_encode(rows, ',');
    if (encoded.tag == PV_ERR)
        return encoded;
    prpl_val_t args[] = {call->argv[1], encoded};
    return pv_invoke_write(&(pv_builtin_args){2, args, call->line});
}
