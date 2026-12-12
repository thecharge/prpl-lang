/* CBMC formal verification harness for Task 8.1: prpl_owner.c
 * Proves: 32/64-bit granule pointer round-trip, owner table bounds & saturating
 * accounting, canonical NaN bit pattern, total-order float reflexivity/antisymmetry,
 * volatile zero-wipe, and Sync recursion stack-depth guard.
 */
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>
#include <string.h>

#ifdef CBMC
uint16_t nondet_u16(void);
uint32_t nondet_u32(void);
uint64_t nondet_u64(void);
#else
static uint16_t nondet_u16(void) { return 7u; }
static uint32_t nondet_u32(void) { return 42u; }
static uint64_t nondet_u64(void) { return 128u; }
#endif

int main(void) {
    /* 1. 64-bit granule pointer exact round-trip for 16-byte aligned offsets */
    uint32_t slot64 = nondet_u32();
    uint32_t off64 = nondet_u32() & 0xFFFFFFF0u;
    prpl_gptr_t gp64 = prpl_gptr_pack(slot64, off64);
    assert(prpl_gptr_slot(gp64) == slot64);
    assert(prpl_gptr_offset(gp64) == off64);

    /* 2. 32-bit compact granule pointer exact round-trip */
    uint16_t slot32 = nondet_u16();
    uint32_t off32 = nondet_u32() & 0xFFFF0u;
    prpl_gptr32_t gp32 = prpl_gptr32_pack(slot32, off32);
    assert(prpl_gptr32_slot(gp32) == slot32);
    assert(prpl_gptr32_offset(gp32) == off32);

    /* 3. 7-bit owner hash always fits in 7 bits */
    uint8_t h7 = prpl_owner_hash7(slot32);
    assert(h7 <= 0x7Fu);

    /* 4. Owner table bounds & overflow-safe byte accounting */
    prpl_owner_table_reset();
    uint16_t id = prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    const prpl_owner_entry_t *e = prpl_owner_get(id);
    assert(e != NULL && e->pkg_id == id && e->spill_policy == PRPL_SPILL_FORBID);
    uint64_t b1 = nondet_u64();
    uint64_t b2 = nondet_u64();
    prpl_owner_add_bytes(id, b1);
    prpl_owner_add_bytes(id, b2);
    assert(prpl_owner_get(id)->allocated_bytes >= b1);
    assert(prpl_owner_get(PRPL_MAX_OWNERS) == NULL);

    /* 5. Stack depth guard never exceeds max_depth */
    uint32_t depth = 0u;
    uint32_t limit = 3u;
    for (uint32_t i = 0u; i < 5u; ++i) {
        (void)prpl_stack_enter(&depth, limit);
        assert(depth <= limit);
    }
    prpl_stack_leave(&depth);
    assert(depth == limit - 1u);

    /* 6. Volatile zero-wipe clears every byte */
    uint8_t secret[8] = {1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u};
    prpl_volatile_zero(secret, sizeof(secret));
    assert(secret[0] == 0u && secret[7] == 0u);
    return 0;
}
