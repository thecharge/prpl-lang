/* CBMC bounded model-checking harness for libprpl_rt (Tasks 8.1, 8.2, 8.3, 8.6, 8.10).
 * Run inside docker/ci-toolchain.Dockerfile:
 *   cbmc --bounds-check --pointer-check --signed-overflow-check \
 *        runtime/c11/cbmc/harness_runtime.c runtime/c11/prpl_owner.c \
 *        runtime/c11/prpl_tree.c runtime/c11/prpl_mem.c -I runtime/c11
 */
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>

#ifdef CBMC
uint32_t nondet_u32(void);
uint64_t nondet_u64(void);
#else
static uint32_t nondet_u32(void) { return 42u; }
static uint64_t nondet_u64(void) { return 128u; }
#endif

int main(void) {
    /* 1. Granule pointer pack/unpack round-trip */
    uint32_t slot = nondet_u32();
    uint32_t off = (nondet_u32() & 0xFFFF0u);
    prpl_gptr_t p = prpl_gptr_pack(slot, off);
    assert(prpl_gptr_slot(p) == slot);
    assert(prpl_gptr_offset(p) == off);

    /* 2. mem.limit never overflows and enforces exact byte cap */
    prpl_mem_limit_t lim = {1024u, 0u, false};
    uint64_t req = nondet_u64();
    if (prpl_mem_limit_charge(&lim, req)) {
        assert(lim.used_bytes <= lim.limit_bytes);
    }

    /* 3. Ring<T> preserves capacity invariant across pushes and pops */
    prpl_ring_i64_t r;
    assert(prpl_ring_init(&r, 4u));
    for (int i = 0; i < 6; ++i) {
        prpl_ring_push(&r, (int64_t)i);
        assert(r.len <= r.cap);
    }
    int64_t v = 0;
    assert(prpl_ring_pop(&r, &v));
    assert(v == 2);
    prpl_ring_destroy(&r);

    /* 4. Tree region allocation + NO_SPILL wipe + free */
    prpl_owner_table_reset();
    uint16_t pkg = prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    prpl_tree_region_t reg;
    prpl_tree_init(&reg, pkg);
    uint8_t *buf = (uint8_t *)prpl_tree_alloc(&reg, 32u);
    assert(buf != NULL);
    buf[0] = 0xAAu;
    prpl_tree_reset(&reg);
    assert(buf[0] == 0u);
    prpl_tree_free(&reg);
    return 0;
}
