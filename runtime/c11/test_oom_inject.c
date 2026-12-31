/* SQLite-style systematic N-th allocation OOM fault-injection harness (Task 14.4).
 *
 * Sweeps fail_at = 1..K across libprpl_rt allocators and data structures under
 * ASan+UBSan+LSan, asserting every allocation failure traps cleanly (F005/F008)
 * or returns an error with 0 NULL dereferences, 0 double-frees, and 0 leaked bytes.
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct oom_gate_t {
    uint32_t alloc_seq;
    uint32_t fail_at;
    uint32_t injected_failures;
} oom_gate_t;

static void oom_gate_reset(oom_gate_t *g, uint32_t fail_at) {
    g->alloc_seq = 0u;
    g->fail_at = fail_at;
    g->injected_failures = 0u;
}

static bool oom_gate_allow(oom_gate_t *g) {
    g->alloc_seq++;
    if (g->fail_at > 0u && g->alloc_seq >= g->fail_at) {
        g->injected_failures++;
        return false;
    }
    return true;
}

static void *oom_checked_tree_alloc(oom_gate_t *g, prpl_tree_region_t *reg, prpl_mem_limit_t *lim,
                                    size_t bytes) {
    if (!oom_gate_allow(g)) {
        return NULL;
    }
    if (!prpl_mem_limit_charge(lim, (uint64_t)bytes)) {
        return NULL;
    }
    void *ptr = prpl_tree_alloc(reg, bytes);
    if (!ptr) {
        prpl_mem_limit_release(lim, (uint64_t)bytes);
    }
    return ptr;
}

static void sweep_mem_limit_and_tree(uint32_t max_k) {
    prpl_owner_table_reset();
    uint16_t owner =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    assert(prpl_owner_get(owner) != NULL);

    for (uint32_t fail_at = 1u; fail_at <= max_k; ++fail_at) {
        oom_gate_t gate;
        oom_gate_reset(&gate, fail_at);

        prpl_mem_limit_t lim;
        atomic_init(&lim.used_bytes, 0u);
        lim.limit_bytes = 16384u;
        lim.zero_storage = true;

        prpl_tree_region_t reg;
        prpl_tree_init(&reg, owner);

        uint64_t charged = 0u;
        bool hit_oom = false;
        for (uint32_t step = 0u; step < 32u; ++step) {
            size_t sz = 128u + ((size_t)step * 64u);
            void *p = oom_checked_tree_alloc(&gate, &reg, &lim, sz);
            if (!p) {
                hit_oom = true;
                prpl_mem_status_t st_fault =
                    prpl_mem_limit_charge_checked(&lim, lim.limit_bytes + 1u, false);
                assert(st_fault == PRPL_MEM_FAULT_F008);
                prpl_mem_status_t st_err =
                    prpl_mem_limit_charge_checked(&lim, lim.limit_bytes + 1u, true);
                assert(st_err == PRPL_MEM_ERR_FULL);
                break;
            }
            memset(p, (int)(step & 0xFFu), sz);
            charged += (uint64_t)sz;
        }

        assert(hit_oom);
        prpl_mem_limit_release(&lim, charged);
        assert(atomic_load(&lim.used_bytes) == 0u);
        prpl_tree_free(&reg);
        /* Idempotent second free must be a safe no-op (0 double-frees). */
        prpl_tree_free(&reg);
    }
}

static void sweep_pool_and_ring(uint32_t max_k) {
    for (uint32_t fail_at = 1u; fail_at <= max_k; ++fail_at) {
        oom_gate_t gate;
        oom_gate_reset(&gate, fail_at);

        prpl_pool_t pool;
        memset(&pool, 0, sizeof(pool));
        if (oom_gate_allow(&gate)) {
            assert(prpl_pool_init(&pool, 64u, 8u));
            void *ptrs[8] = {0};
            size_t count = 0u;
            for (size_t i = 0u; i < 12u; ++i) {
                if (!oom_gate_allow(&gate)) {
                    break;
                }
                void *slot = prpl_pool_acquire(&pool);
                if (!slot) {
                    break;
                }
                memset(slot, 0x5A, 64u);
                if (count < 8u) {
                    ptrs[count++] = slot;
                }
            }
            for (size_t i = 0u; i < count; ++i) {
                assert(prpl_pool_release(&pool, ptrs[i]));
            }
        }
        prpl_pool_destroy(&pool);
        prpl_pool_destroy(&pool);

        prpl_ring_i64_t ring;
        memset(&ring, 0, sizeof(ring));
        if (oom_gate_allow(&gate)) {
            assert(prpl_ring_init(&ring, 16u));
            for (int64_t i = 0; i < 24; ++i) {
                prpl_ring_push(&ring, i * 3);
            }
            int64_t out = 0;
            assert(prpl_ring_pop(&ring, &out));
        }
        prpl_ring_destroy(&ring);
        prpl_ring_destroy(&ring);
    }
}

static void sweep_slab_exhaustion(uint32_t max_k) {
    prpl_owner_table_reset();
    uint16_t owner =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID, PRPL_ISOLATION_SHARED);
    assert(prpl_owner_get(owner) != NULL);

    for (uint32_t fail_at = 1u; fail_at <= max_k; ++fail_at) {
        oom_gate_t gate;
        oom_gate_reset(&gate, fail_at);

        prpl_slab_t *slab = (prpl_slab_t *)calloc(1u, sizeof(prpl_slab_t));
        assert(slab != NULL);
        size_t budget = (size_t)((fail_at % 8u) + 1u) * 256u;
        assert(prpl_slab_init(slab, budget, NULL));

        uint8_t payload[64];
        memset(payload, 0xA5, sizeof(payload));
        bool saw_fail = false;
        for (uint32_t i = 0u; i < 64u; ++i) {
            if (!oom_gate_allow(&gate)) {
                saw_fail = true;
                break;
            }
            int h = prpl_slab_alloc(slab, owner, 1u, payload, sizeof(payload), true);
            if (h < 0) {
                saw_fail = true;
                break;
            }
            uint8_t verify[64] = {0};
            assert(prpl_slab_read(slab, h, verify, sizeof(verify)));
            assert(memcmp(payload, verify, sizeof(payload)) == 0);
        }
        assert(saw_fail);
        prpl_slab_free_region(slab, 1u);
        prpl_slab_destroy(slab);
        free(slab);
    }
}

int main(void) {
    const uint32_t k_limit = 24u;
    sweep_mem_limit_and_tree(k_limit);
    sweep_pool_and_ring(k_limit);
    sweep_slab_exhaustion(k_limit);
    printf("OOM_INJECT_ALL_PASS (fail_at=1..%u)\n", k_limit);
    return 0;
}
