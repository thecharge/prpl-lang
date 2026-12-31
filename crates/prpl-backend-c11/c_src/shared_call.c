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

/* Versioned checked borrow-only prpl_view / prpl_scope multi-buffer ABI. */
enum { PRPL_SCOPE_MAX_DEPTH = 64 };
static PRPL_TLS prpl_arena_mark_t g_prpl_scope_marks[PRPL_SCOPE_MAX_DEPTH];
static PRPL_TLS uint64_t g_prpl_scope_epochs[PRPL_SCOPE_MAX_DEPTH];
static PRPL_TLS uint64_t g_prpl_scope_next_epoch = 1;
static PRPL_TLS uint32_t g_prpl_scope_depth = 0;

static bool prpl_scope_epoch_live(uint64_t epoch) {
    if (epoch == 0)
        return true;
    for (uint32_t i = 0; i < g_prpl_scope_depth; i++) {
        if (g_prpl_scope_epochs[i] == epoch)
            return true;
    }
    return false;
}

PRPL_EXPORT prpl_status prpl_scope_begin_v1(prpl_scope_t *scope) {
    if (!scope || scope->active != 0 || g_prpl_scope_depth >= PRPL_SCOPE_MAX_DEPTH)
        return PRPL_V1_STATE;
    if (!prpl_try_init()) {
        prpl_shared_set_init_fault();
        return PRPL_V1_FAULT;
    }
    uint64_t epoch = g_prpl_scope_next_epoch++;
    if (epoch == 0)
        epoch = g_prpl_scope_next_epoch++;
    uint32_t depth = g_prpl_scope_depth++;
    g_prpl_scope_marks[depth] = prpl_arena_save();
    g_prpl_scope_epochs[depth] = epoch;
    scope->epoch = epoch;
    scope->depth = depth;
    scope->active = 1u;
    return PRPL_V1_OK;
}

PRPL_EXPORT prpl_status prpl_scope_end_v1(prpl_scope_t *scope) {
    if (!scope || scope->active != 1u)
        return PRPL_V1_STATE;
    if (g_prpl_scope_depth == 0 || scope->depth != g_prpl_scope_depth - 1u ||
        g_prpl_scope_epochs[scope->depth] != scope->epoch)
        return PRPL_V1_EPOCH;
    g_prpl_scope_depth--;
    prpl_arena_rewind(g_prpl_scope_marks[scope->depth]);
    g_prpl_scope_epochs[scope->depth] = 0;
    scope->active = 0;
    scope->epoch = 0;
    return PRPL_V1_OK;
}

static prpl_status prpl_view_check_bounds(const prpl_view *v, uint32_t width) {
    if (v->bytes > PTRDIFF_MAX || v->offset > v->bytes || v->count > PTRDIFF_MAX / width)
        return PRPL_V1_BOUNDS;
    if (v->bytes && (!v->base || (uintptr_t)v->base > UINTPTR_MAX - v->bytes))
        return PRPL_V1_BOUNDS;
    if (!v->count)
        return PRPL_V1_OK;
    if (!v->base)
        return PRPL_V1_BOUNDS;
    uint64_t available = v->bytes - v->offset;
    if (available < width || v->stride == INT64_MIN)
        return PRPL_V1_BOUNDS;
    uint64_t step = (uint64_t)(v->stride < 0 ? -v->stride : v->stride);
    uint64_t span = v->stride < 0 ? v->offset : available - width;
    if (step < width || v->count - 1u > span / step)
        return PRPL_V1_BOUNDS;
    return PRPL_V1_OK;
}

static prpl_status prpl_view_check_align(const prpl_view *v, uint32_t width) {
    if (v->align == 0 || (v->align & (v->align - 1u)) != 0 || v->align < width)
        return PRPL_V1_ALIGNMENT;
    if (v->count && (((uintptr_t)v->base + v->offset) % v->align != 0))
        return PRPL_V1_ALIGNMENT;
    if (v->count > 1 && (v->stride % (int64_t)v->align != 0))
        return PRPL_V1_ALIGNMENT;
    return PRPL_V1_OK;
}

PRPL_EXPORT prpl_status prpl_view_validate(const prpl_view *view, bool writable) {
    if (!view)
        return PRPL_V1_INVALID;
    if (view->version != PRPL_VIEW_ABI_VERSION)
        return PRPL_V1_VERSION;
    if (writable) {
        if (view->ownership != PRPL_OWN_BORROW_RW)
            return PRPL_V1_OWNERSHIP;
    } else if (view->ownership != PRPL_OWN_BORROW_RO && view->ownership != PRPL_OWN_BORROW_RW) {
        return PRPL_V1_OWNERSHIP;
    }
    if (!prpl_scope_epoch_live(view->epoch))
        return PRPL_V1_EPOCH;
    uint32_t width = prpl_buffer_width(view->kind);
    if (!width || view->kind == PRPL_V1_UTF8)
        return PRPL_V1_INVALID;
    prpl_status st = prpl_view_check_bounds(view, width);
    if (st != PRPL_V1_OK)
        return st;
    return prpl_view_check_align(view, width);
}

static bool prpl_view_span(const prpl_view *v, uintptr_t *lo, uintptr_t *hi) {
    if (!v || !v->count || !v->base)
        return false;
    uint32_t width = prpl_buffer_width(v->kind);
    if (!width)
        return false;
    uintptr_t first = (uintptr_t)v->base + (uintptr_t)v->offset;
    uint64_t step = (uint64_t)(v->stride < 0 ? -v->stride : v->stride);
    uint64_t delta = (v->count - 1u) * step;
    if (v->stride < 0) {
        *lo = first - (uintptr_t)delta;
        *hi = first + width;
    } else {
        *lo = first;
        *hi = first + (uintptr_t)delta + width;
    }
    return true;
}

PRPL_EXPORT bool prpl_views_alias(const prpl_view *a, const prpl_view *b) {
    uintptr_t lo_a = 0, hi_a = 0, lo_b = 0, hi_b = 0;
    if (!prpl_view_span(a, &lo_a, &hi_a) || !prpl_view_span(b, &lo_b, &hi_b))
        return false;
    return lo_a < hi_b && lo_b < hi_a;
}

static bool prpl_view_kind_matches(uint32_t kind, bool want_float) {
    if (want_float)
        return kind == PRPL_V1_F32 || kind == PRPL_V1_F64;
    return kind == PRPL_V1_I8 || kind == PRPL_V1_U8 || kind == PRPL_V1_I32 || kind == PRPL_V1_U32 ||
           kind == PRPL_V1_I64;
}

static prpl_status prpl_view_validate_input(const prpl_view *v, bool want_float) {
    prpl_status st = prpl_view_validate(v, false);
    if (st != PRPL_V1_OK)
        return st;
    return prpl_view_kind_matches(v->kind, want_float) ? PRPL_V1_OK : PRPL_V1_INVALID;
}

static prpl_status prpl_view_validate_output(const prpl_view *out, bool want_float,
                                             const prpl_view *const *inputs, size_t n_inputs) {
    prpl_status st = prpl_view_validate(out, true);
    if (st != PRPL_V1_OK)
        return st;
    if (!prpl_view_kind_matches(out->kind, want_float))
        return PRPL_V1_INVALID;
    for (size_t i = 0; i < n_inputs; i++) {
        if (prpl_views_alias(out, inputs[i]))
            return PRPL_V1_ALIAS;
    }
    return PRPL_V1_OK;
}

static int64_t prpl_view_read_int(const uint8_t *pos, uint32_t kind) {
    if (kind == PRPL_V1_I8) {
        int8_t v = 0;
        memcpy(&v, pos, sizeof(v));
        return (int64_t)v;
    }
    if (kind == PRPL_V1_U8)
        return (int64_t)(*pos);
    if (kind == PRPL_V1_I32) {
        int32_t v = 0;
        memcpy(&v, pos, sizeof(v));
        return (int64_t)v;
    }
    if (kind == PRPL_V1_U32) {
        uint32_t v = 0;
        memcpy(&v, pos, sizeof(v));
        return (int64_t)v;
    }
    int64_t v = 0;
    memcpy(&v, pos, sizeof(v));
    return v;
}

static prpl_val_t prpl_view_to_int_list(const prpl_view *v) {
    prpl_val_t list = pv_list_new();
    for (uint64_t i = 0; i < v->count; i++) {
        const uint8_t *pos = (const uint8_t *)v->base + v->offset + (int64_t)i * v->stride;
        pv_list_push_mut(list.as.list, pv_int(prpl_view_read_int(pos, v->kind)));
    }
    return list;
}

static prpl_val_t prpl_view_to_float_list(const prpl_view *v) {
    prpl_val_t list = pv_list_new();
    for (uint64_t i = 0; i < v->count; i++) {
        const uint8_t *pos = (const uint8_t *)v->base + v->offset + (int64_t)i * v->stride;
        double value = 0.0;
        if (v->kind == PRPL_V1_F32) {
            float f = 0.0f;
            memcpy(&f, pos, sizeof(f));
            value = (double)f;
        } else {
            memcpy(&value, pos, sizeof(value));
        }
        pv_list_push_mut(list.as.list, pv_float(value));
    }
    return list;
}

static bool prpl_view_write_int(uint8_t *pos, uint32_t kind, int64_t val) {
    if (kind == PRPL_V1_I8) {
        if (val < INT8_MIN || val > INT8_MAX)
            return false;
        int8_t v = (int8_t)val;
        memcpy(pos, &v, sizeof(v));
        return true;
    }
    if (kind == PRPL_V1_U8) {
        if (val < 0 || val > UINT8_MAX)
            return false;
        *pos = (uint8_t)val;
        return true;
    }
    if (kind == PRPL_V1_I32) {
        if (val < INT32_MIN || val > INT32_MAX)
            return false;
        int32_t v = (int32_t)val;
        memcpy(pos, &v, sizeof(v));
        return true;
    }
    if (kind == PRPL_V1_U32) {
        if (val < 0 || (uint64_t)val > UINT32_MAX)
            return false;
        uint32_t v = (uint32_t)val;
        memcpy(pos, &v, sizeof(v));
        return true;
    }
    memcpy(pos, &val, sizeof(val));
    return true;
}

static prpl_status prpl_view_from_int_list(prpl_val_t result, prpl_view *out, uint64_t *out_len) {
    if (result.tag != PV_LIST || !result.as.list)
        return PRPL_V1_INVALID;
    uint64_t count = (uint64_t)result.as.list->len;
    if (count > out->count)
        return PRPL_V1_CAPACITY;
    for (uint64_t i = 0; i < count; i++) {
        prpl_val_t item = pv_at(result.as.list, (int64_t)i);
        if (item.tag != PV_INT)
            return PRPL_V1_INVALID;
        uint8_t *pos = (uint8_t *)out->base + out->offset + (int64_t)i * out->stride;
        if (!prpl_view_write_int(pos, out->kind, item.as.i))
            return PRPL_V1_BOUNDS;
    }
    *out_len = count;
    return PRPL_V1_OK;
}

static prpl_status prpl_view_from_float_list(prpl_val_t result, prpl_view *out, uint64_t *out_len) {
    if (result.tag != PV_LIST || !result.as.list)
        return PRPL_V1_INVALID;
    uint64_t count = (uint64_t)result.as.list->len;
    if (count > out->count)
        return PRPL_V1_CAPACITY;
    for (uint64_t i = 0; i < count; i++) {
        prpl_val_t item = pv_at(result.as.list, (int64_t)i);
        if (item.tag != PV_FLOAT && item.tag != PV_INT)
            return PRPL_V1_INVALID;
        double d = item.tag == PV_FLOAT ? item.as.f : (double)item.as.i;
        uint8_t *pos = (uint8_t *)out->base + out->offset + (int64_t)i * out->stride;
        if (out->kind == PRPL_V1_F32) {
            float f = (float)d;
            memcpy(pos, &f, sizeof(f));
        } else {
            memcpy(pos, &d, sizeof(d));
        }
    }
    *out_len = count;
    return PRPL_V1_OK;
}
