/* Thread-local fault status and diagnostics for shared-library FFI exports. */
static PRPL_TLS uint32_t g_prpl_shared_status = PRPL_V1_OK;
static PRPL_TLS char g_prpl_shared_fault_code[32];
static PRPL_TLS char g_prpl_shared_fault_msg[256];

static uint32_t prpl_shared_classify_fault(const char *code) {
    if (!code || !code[0])
        return PRPL_V1_FAULT;
    if (strcmp(code, PRPL_CODE_F002) == 0)
        return PRPL_V1_FAULT_OVERFLOW;
    if (strcmp(code, PRPL_CODE_F004) == 0)
        return PRPL_V1_FAULT_DIV_ZERO;
    if (strcmp(code, PRPL_CODE_F003) == 0)
        return PRPL_V1_FAULT_INDEX;
    if (strcmp(code, PRPL_CODE_F008) == 0 || strcmp(code, "MEM_FULL") == 0)
        return PRPL_V1_FAULT_OOM;
    return PRPL_V1_FAULT;
}

static void prpl_shared_clear_fault(void) {
    g_prpl_shared_status = PRPL_V1_OK;
    g_prpl_shared_fault_code[0] = '\0';
    g_prpl_shared_fault_msg[0] = '\0';
}

static void prpl_shared_record_fault(void) {
    const char *code = g_prpl_fault_code ? g_prpl_fault_code : PRPL_CODE_F001;
    const char *msg = g_prpl_fault_msg[0] ? g_prpl_fault_msg : "runtime fault";
    g_prpl_shared_status = prpl_shared_classify_fault(code);
    snprintf(g_prpl_shared_fault_code, sizeof(g_prpl_shared_fault_code), "%s", code);
    snprintf(g_prpl_shared_fault_msg, sizeof(g_prpl_shared_fault_msg), "%s", msg);
}

static void prpl_shared_set_init_fault(void) {
    g_prpl_shared_status = PRPL_V1_FAULT;
    snprintf(g_prpl_shared_fault_code, sizeof(g_prpl_shared_fault_code), "%s", PRPL_CODE_F001);
    snprintf(g_prpl_shared_fault_msg, sizeof(g_prpl_shared_fault_msg), "%s",
             "shared runtime initialization failed");
}

PRPL_EXPORT uint32_t prpl_last_status(void) { return g_prpl_shared_status; }

PRPL_EXPORT const char *prpl_last_fault_code(void) {
    return g_prpl_shared_status == PRPL_V1_OK ? NULL : g_prpl_shared_fault_code;
}

PRPL_EXPORT const char *prpl_last_error(void) {
    return g_prpl_shared_status == PRPL_V1_OK ? NULL : g_prpl_shared_fault_msg;
}

PRPL_EXPORT int64_t prpl_live_bytes(void) { return g_prpl_live_bytes; }

/* A checked entry point for PRPL int[] -> int[] functions. Runtime lists use
 * boxed values, so this conversion materializes both sides explicitly. */
static prpl_val_t prpl_buffer_to_list(const prpl_layout_v1 *l) {
    prpl_val_t list = pv_list_new();
    for (uint64_t i = 0; i < l->count; i++) {
        const uint8_t *pos = (const uint8_t *)l->base + l->offset + (int64_t)i * l->stride;
        int64_t value;
        memcpy(&value, pos, sizeof(value));
        pv_list_push_mut(list.as.list, pv_int(value));
    }
    return list;
}

static uint32_t prpl_buffer_from_list(prpl_val_t result, prpl_buffer_v1 *out) {
    if (result.tag != PV_LIST || !result.as.list)
        return PRPL_V1_INVALID;
    uint64_t count = (uint64_t)result.as.list->len;
    if (count > PTRDIFF_MAX / sizeof(int64_t))
        return PRPL_V1_BOUNDS;
    size_t size = (size_t)count * sizeof(int64_t);
    int64_t *data = size ? malloc(size) : NULL;
    if (size && !data)
        return PRPL_V1_ALLOCATION;
    for (uint64_t i = 0; i < count; i++) {
        prpl_val_t item = pv_at(result.as.list, (int64_t)i);
        if (item.tag != PV_INT) {
            free(data);
            return PRPL_V1_INVALID;
        }
        data[i] = item.as.i;
    }
    prpl_layout_v1 layout = {1, PRPL_V1_I64, 0, 0, size, 0, count, 8, data};
    uint32_t status = prpl_buffer_import_v1(&layout, data, free, PRPL_V1_NO_COPY, out);
    if (status != PRPL_V1_OK)
        free(data);
    return status == PRPL_V1_OK ? PRPL_V1_COPIED : status;
}

static uint32_t prpl_buffer_call(prpl_closure_fn_t function, const prpl_buffer_v1 *input,
                                 prpl_buffer_v1 *out) {
    prpl_shared_clear_fault();
    if (!input || !input->owner || !out || out->owner)
        return PRPL_V1_STATE;
    if (input->layout.kind != PRPL_V1_I64)
        return PRPL_V1_INVALID;
    uint32_t status = prpl_buffer_check(&input->layout, PRPL_V1_NO_COPY);
    if (status != PRPL_V1_OK)
        return status;
    if (!prpl_try_init()) {
        prpl_shared_set_init_fault();
        return PRPL_V1_FAULT;
    }
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_mem_budget_t *budget = g_prpl_mem;
    int depth = g_prpl_otel_depth;
    prpl_unwind_frame_t frame = {0};
    frame.prev = g_prpl_unwind;
    prpl_enter_frame(&frame);
    if (setjmp(frame.jb) == 0) {
        prpl_val_t argument = prpl_buffer_to_list(&input->layout);
        prpl_val_t result = function(NULL, 1, &argument);
        status = prpl_buffer_from_list(result, out);
    } else {
        prpl_shared_record_fault();
        g_prpl_in_fault = false;
        g_prpl_mem = budget;
        g_prpl_otel_depth = depth;
        status = PRPL_V1_FAULT;
    }
    g_prpl_unwind = frame.prev;
    prpl_arena_rewind(mark);
    return status;
}
