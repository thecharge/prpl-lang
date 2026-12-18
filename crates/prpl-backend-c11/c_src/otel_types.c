/* ===== End-to-End OpenTelemetry Runtime (0 ns when mode=off, W3C traceparent, 512 KiB flush) =====
 */
#define PRPL_OTEL_RT_OFF 0
#define PRPL_OTEL_RT_FILE 1
#define PRPL_OTEL_RT_STREAM 2
#define PRPL_OTEL_FLUSH_BUF_BYTES 524288u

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
} prpl_otel_span_t;

static int g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
static prpl_vrec_t *g_prpl_http_mocks = NULL;
static int g_prpl_snap_seq = 0;
#ifndef PRPL_EMBEDDED_NO_STD
static bool prpl_trace_storage;
static _Atomic uint64_t prpl_cow_writes, prpl_intern_writes, prpl_intern_hits;
#endif
static prpl_otel_span_t prpl_otel_span_enter(const char *name);
static void prpl_otel_span_exit(prpl_otel_span_t *sp);
