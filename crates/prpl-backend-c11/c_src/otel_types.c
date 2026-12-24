/* ===== End-to-End OpenTelemetry Runtime (0 ns when mode=off, W3C traceparent, 512 KiB flush) =====
 */
#define PRPL_OTEL_RT_OFF 0
#define PRPL_OTEL_RT_FILE 1
#define PRPL_OTEL_RT_STREAM 2
#define PRPL_OTEL_FLUSH_BUF_BYTES 524288u

#ifdef PRPL_EMBEDDED_NO_STD
typedef struct {
    bool active;
} prpl_otel_span_t;
#else
typedef struct {
    const char *name;
    uint64_t span_id;
    uint64_t parent_span_id;
    uint64_t start_mono_ns;
    uint64_t start_unix_ns;
    int64_t bytes_in;
    int64_t matches;
    uint64_t socket_read_ns;
    bool active;
    bool error;
} prpl_otel_span_t;
#endif

static int g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static PRPL_TLS uint64_t g_prpl_otel_stack[64];
static PRPL_TLS prpl_otel_span_t g_prpl_otel_open[64];
typedef struct {
    uint64_t hi, lo, parent;
    unsigned flags;
} prpl_trace_context;
static PRPL_TLS prpl_trace_context prpl_request_trace;
static prpl_trace_context prpl_otel_parse_parent(const char *tp);
static prpl_trace_context prpl_otel_new_request(void);
static void prpl_otel_format_active_traceparent(char *out, size_t cap);
#endif
static prpl_vrec_t *g_prpl_http_mocks = NULL;
static int g_prpl_snap_seq = 0;
#ifndef PRPL_EMBEDDED_NO_STD
static bool prpl_trace_storage;
static _Atomic uint64_t prpl_cow_writes, prpl_intern_writes, prpl_intern_hits;
#endif
static prpl_otel_span_t prpl_otel_span_enter(const char *name);
static void prpl_otel_span_exit(prpl_otel_span_t *sp);
static void prpl_otel_unwind_to(int target_depth, bool is_error);
