// Each worker has its own arena. A server shares the tightest enclosing limit.
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
typedef void (*prpl_lane_action)(void *, size_t);
static void (*prpl_run_lanes)(size_t, prpl_lane_action, void *);
static PRPL_TLS _Atomic int64_t *prpl_credit;
static PRPL_TLS size_t prpl_dispatch_depth;
// Independent request workers already provide parallelism under load.
static PRPL_TLS _Atomic unsigned *prpl_request_readers;
static PRPL_TLS bool prpl_in_maintenance;
// Only independent pool lanes may reserve a page. Every reservation is charged up front.
// Nested jobs save and restore the caller's balance, even across different servers.
static PRPL_TLS int64_t prpl_reserve = -1;
static void prpl_claim(int64_t bytes) {
    if (!prpl_credit)
        return;
    if (prpl_reserve >= bytes) {
        prpl_reserve -= bytes;
        return;
    }
    int64_t available = atomic_load(prpl_credit);
    int64_t need = bytes - (prpl_reserve < 0 ? 0 : prpl_reserve);
    int64_t debit;
    unsigned attempts = 0;
    do {
        if (++attempts > PRPL_MAX_BUDGET_RETRIES) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_DISPATCH_LIMIT, g_prpl_allocation_line);
            return;
        }
        if (need > available) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_MEMORY_BUDGET_EXCEEDED_OUTSIDE_MEM_LIMIT,
                       g_prpl_allocation_line);
            return;
        }
        debit = need;
        if (prpl_reserve >= 0 && need < PRPL_TREE_PAGE_BYTES &&
            available >= 2 * PRPL_TREE_PAGE_BYTES)
            debit = PRPL_TREE_PAGE_BYTES;
    } while (!atomic_compare_exchange_strong(prpl_credit, &available, available - debit));
    if (prpl_reserve >= 0)
        prpl_reserve = debit - need;
}
static void prpl_refund(int64_t bytes) {
    if (prpl_credit)
        atomic_fetch_add(prpl_credit, bytes);
}
#else
#define prpl_claim(bytes) ((void)0)
#define prpl_refund(bytes) ((void)0)
#endif
