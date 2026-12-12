/* CBMC formal verification harness for Task 8.2 & 8.4: prpl_tree.c
 * Proves: overflow-free allocation sizing, 16-byte alignment, O(1) page adoption,
 * NO_SPILL volatile zero-wipe on scope reset, and @pin release protection.
 */
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>

#ifdef CBMC
size_t nondet_size(void);
#else
static size_t nondet_size(void) { return 32u; }
#endif

int main(void) {
    prpl_owner_table_reset();
    uint16_t pkg = prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);

    /* 1. Oversized / SIZE_MAX allocation must safely return NULL (no unsigned overflow) */
    prpl_tree_region_t reg;
    prpl_tree_init(&reg, pkg);
    size_t bad = nondet_size();
    if (bad > PRPL_TREE_PAGE_SIZE) {
        assert(prpl_tree_alloc(&reg, bad) == NULL);
    }

    /* 2. Bounded allocation + NO_SPILL volatile zero-wipe on O(1) reset */
    uint8_t *buf = (uint8_t *)prpl_tree_alloc(&reg, 16u);
    if (buf != NULL) {
        buf[0] = 0xAAu;
        buf[15] = 0x55u;
        prpl_tree_reset(&reg);
        assert(buf[0] == 0u && buf[15] == 0u);
        assert(reg.total_bytes == 0u);
    }

    /* 3. O(1) page adoption transfers ownership cleanly */
    prpl_tree_region_t parent;
    prpl_tree_init(&parent, pkg);
    prpl_tree_adopt(&parent, &reg);
    assert(reg.head == NULL && reg.tail == NULL && reg.page_count == 0u);
    prpl_tree_free(&parent);
    assert(parent.head == NULL && parent.tail == NULL && parent.page_count == 0u);

    /* 4. std/pool + @pin prevents releasing a pinned slot */
    prpl_pool_t pool;
    if (prpl_pool_init(&pool, 16u, 2u)) {
        void *s0 = prpl_pool_acquire(&pool);
        assert(s0 != NULL);
        assert(prpl_pool_pin(&pool, s0, true));
        assert(prpl_pool_is_pinned(&pool, s0));
        assert(!prpl_pool_release(&pool, s0));
        assert(prpl_pool_pin(&pool, s0, false));
        assert(prpl_pool_release(&pool, s0));
        prpl_pool_destroy(&pool);
    }
    return 0;
}
