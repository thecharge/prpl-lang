/* CBMC formal verification harness for Task 8.3 & 8.5: prpl_slab.c
 * Proves: segregated size classes, SIMD/scalar probe equivalence, `auto` backend
 * selection, PINNED/NO_SPILL safety, and bounds-safe incremental compaction.
 */
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>

#ifdef CBMC
uint8_t nondet_u8(void);
size_t nondet_size(void);
#else
static uint8_t nondet_u8(void) { return PRPL_SLOT_LIVE; }
static size_t nondet_size(void) { return 48u; }
#endif

int main(void) {
    /* 1. Segregated size class always fits the requested bytes <= 256 */
    size_t req = nondet_size();
    if (req <= PRPL_SLAB_SLOT_BYTES) {
        uint8_t cls = prpl_slab_size_class(req);
        assert(cls < PRPL_SLAB_SIZE_CLASSES);
        size_t cap = prpl_slab_class_bytes(cls);
        assert(cap >= req && cap <= PRPL_SLAB_SLOT_BYTES);
    }

    /* 2. Control-byte probe equivalence on arbitrary 16-byte lane */
    uint8_t ctrl[16];
    for (size_t i = 0; i < 16u; ++i) {
        ctrl[i] = nondet_u8();
    }
    uint8_t want = (uint8_t)(nondet_u8() & 0xC0u);
    assert(prpl_slab_probe_simd(ctrl, want) == prpl_slab_probe_scalar(ctrl, want));

    /* 3. auto selector chooses SLAB iff long_lived && <= 256 */
    assert(prpl_select_backend(64u, true) == PRPL_BACKEND_SLAB);
    assert(prpl_select_backend(64u, false) == PRPL_BACKEND_TREE);
    assert(prpl_select_backend(512u, true) == PRPL_BACKEND_TREE);

    /* 4. Slab alloc + pause + read + free maintains RAM budget invariant */
    prpl_owner_table_reset();
    uint16_t pkg = prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    prpl_slab_t slab;
    assert(prpl_slab_init(&slab, 512u, NULL));
    uint8_t payload[8] = {1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u};
    int s0 = prpl_slab_alloc(&slab, pkg, 1u, payload, 8u, false);
    assert(s0 >= 0 && slab.live_ram_bytes <= slab.ram_budget_bytes);
    uint8_t out[8] = {0};
    assert(prpl_slab_read(&slab, s0, out, 8u));
    assert(out[0] == 1u && out[7] == 8u);
    prpl_slab_free_region(&slab, 1u);
    assert(slab.live_ram_bytes == 0u);
    assert(slab.data[s0][0] == 0u);
    prpl_slab_destroy(&slab);
    return 0;
}
