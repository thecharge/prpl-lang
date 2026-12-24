// The probe drives one request at a time. Counters stay outside the release runtime.
typedef struct {
    size_t input, raw, charges, bytes, decode_charges, decode_bytes;
    size_t projected, reused, frame_allocs, frame_growth, frame_capacity;
    size_t body_allocs, copies, copied;
    size_t spare;
    bool sent;
    const char *response;
    int64_t start, decode_ns;
} body_cost;
static PRPL_TLS body_cost observed;
static PRPL_TLS uintptr_t last_spare;

static void body_report(const char *data, size_t size) {
    fprintf(stderr,
            "body %zu %zu %zu %zu %zu %zu %zu %zu %zu %zu %zu %zu %zu %zu %d %zu %lld %zu\n",
            observed.input, observed.raw, observed.charges, observed.bytes, observed.decode_charges,
            observed.decode_bytes, observed.projected, observed.reused, observed.frame_allocs,
            observed.frame_growth, observed.frame_capacity, observed.body_allocs, observed.copies,
            observed.copied, data == observed.response, size, (long long)observed.decode_ns,
            observed.spare);
    observed.sent = true;
}
