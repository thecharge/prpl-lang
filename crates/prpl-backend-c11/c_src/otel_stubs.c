#ifndef PRPL_OTEL_STUBS_DEFINED
#define PRPL_OTEL_STUBS_DEFINED 1
typedef struct {
    bool active;
} prpl_otel_span_t;

static inline void prpl_otel_rt_init(void) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    (void)prpl_dispatch_depth;
    (void)prpl_request_readers;
    (void)prpl_in_maintenance;
#endif
}

static inline void prpl_otel_rt_flush(void) {}

static inline prpl_otel_span_t prpl_otel_span_enter(const char *name) {
    (void)name;
    prpl_otel_span_t sp = {false};
    return sp;
}

static inline void prpl_otel_span_exit(prpl_otel_span_t *sp) { (void)sp; }

static inline void prpl_otel_unwind_to(int target_depth, bool is_error) {
    (void)target_depth;
    (void)is_error;
}

static inline void prpl_otel_json_esc(const char *src, char *dst, size_t cap) {
    size_t i = 0;
    if (src && cap > 0u) {
        while (src[i] && i + 1u < cap) {
            dst[i] = src[i];
            ++i;
        }
    }
    if (cap > 0u)
        dst[i] = '\0';
}

static inline void prpl_val_rt_reset_all(void) {
#ifdef PRPL_EMBEDDED_NO_STD
    prpl_owners = NULL;
    prpl_owned_bytes = 0;
#ifdef PRPL_HAS_ARENA_SCOPE
    prpl_current_scope = NULL;
    prpl_depth = prpl_read_depth = 0;
    prpl_read_conflict = false;
    prpl_isolated_board = NULL;
#endif
    g_prpl_live_bytes = 0;
#endif
}
#endif
