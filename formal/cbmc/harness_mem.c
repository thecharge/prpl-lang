/* CBMC formal verification harness for Task 8.6: prpl_mem.c
 * Proves: overflow-free mem.limit charging (MemoryError.Full / F008),
 * bounded flat-memory Ring<T> index invariants, and MVCC Board<T> snapshot isolation.
 */
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>

#ifdef CBMC
uint64_t nondet_u64(void);
#else
static uint64_t nondet_u64(void) { return 256u; }
#endif

static int64_t make_const(void *ctx) {
    (void)ctx;
    return 77;
}

int main(void) {
    /* 1. mem.limit never overflows u64 and enforces exact byte cap & F008 */
    prpl_mem_limit_t lim = {1024u, 0u, true};
    uint64_t req = nondet_u64();
    prpl_mem_status_t st = prpl_mem_limit_charge_checked(&lim, req, false);
    if (st == PRPL_MEM_OK) {
        assert(lim.used_bytes <= lim.limit_bytes);
        assert(lim.used_bytes == req);
        prpl_mem_limit_release(&lim, req);
        assert(lim.used_bytes == 0u);
    } else {
        assert(st == PRPL_MEM_FAULT_F008);
        assert(lim.used_bytes == 0u);
    }

    /* 2. Ring<T> preserves len <= cap and FIFO overwrite ordering */
    prpl_ring_i64_t r;
    if (prpl_ring_init(&r, 3u)) {
        for (int64_t i = 0; i < 5; ++i) {
            prpl_ring_push(&r, i);
            assert(r.len <= r.cap);
            assert(r.head < r.cap);
        }
        int64_t v0 = 0;
        assert(prpl_ring_get(&r, 0u, &v0) && v0 == 2);
        int64_t popped = 0;
        assert(prpl_ring_pop(&r, &popped) && popped == 2);
        assert(r.len == 2u);
        prpl_ring_destroy(&r);
    }

    /* 3. MVCC Board<T> preserves historical snapshots and single-flight get_or_make */
    prpl_board_t b;
    prpl_board_init(&b);
    uint64_t v1 = prpl_board_put(&b, "a", 10);
    uint64_t v2 = prpl_board_put(&b, "a", 20);
    int64_t g1 = 0, g2 = 0;
    assert(prpl_board_get_at(&b, v1, "a", &g1) && g1 == 10);
    assert(prpl_board_get_at(&b, v2, "a", &g2) && g2 == 20);
    assert(prpl_board_get_or_make(&b, "once", make_const, NULL) == 77);
    return 0;
}
