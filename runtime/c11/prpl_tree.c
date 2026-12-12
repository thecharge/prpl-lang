/* Tasks 8.2 & 8.4: Pure-MIT C11 `tree` 64 KiB hierarchical arena allocator,
 * O(1) scope reset, O(1) page adoption (head/tail splice), NO_SPILL volatile
 * zero-wipe, isolated package arena attribution, and std/pool / @pin memory.
 */
#include "prpl_rt.h"

#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#if defined(__linux__) && !defined(CBMC)
#include <sys/mman.h>
#include <sys/prctl.h>
#endif

static void prpl_tree_harden_page(prpl_tree_page_t *p, bool forbid_spill) {
#if defined(__linux__) && !defined(CBMC)
    if (forbid_spill && p) {
        (void)prctl(PR_SET_DUMPABLE, 0, 0, 0, 0);
#ifdef MADV_DONTDUMP
        (void)madvise(p, sizeof(*p), MADV_DONTDUMP);
#endif
        (void)mlock(p, sizeof(*p));
    }
#else
    (void)p;
    (void)forbid_spill;
#endif
}

static void prpl_tree_unharden_page(prpl_tree_page_t *p, bool forbid_spill) {
#if defined(__linux__) && !defined(CBMC)
    if (forbid_spill && p) {
        (void)munlock(p, sizeof(*p));
    }
#else
    (void)p;
    (void)forbid_spill;
#endif
}

static prpl_tree_page_t *alloc_page(void) {
    prpl_tree_page_t *p = (prpl_tree_page_t *)malloc(sizeof(prpl_tree_page_t));
    if (!p) {
        return NULL;
    }
    p->next = NULL;
    p->used = 0;
    p->cap = PRPL_TREE_PAGE_SIZE;
    return p;
}

void prpl_tree_init(prpl_tree_region_t *reg, uint16_t owner_pkg_id) {
    if (!reg) {
        return;
    }
    reg->owner_pkg_id = owner_pkg_id;
    reg->head = NULL;
    reg->tail = NULL;
    reg->page_count = 0;
    reg->total_bytes = 0;
}

void *prpl_tree_alloc(prpl_tree_region_t *reg, size_t size) {
    if (!reg || size > PRPL_TREE_PAGE_SIZE) {
        return NULL;
    }
    size_t req = size == 0u ? 16u : size;
    size_t aligned = (req + 15u) & ~(size_t)15u;
    if (aligned > PRPL_TREE_PAGE_SIZE) {
        return NULL;
    }
    if (!reg->head || (reg->head->cap - reg->head->used) < aligned) {
        prpl_tree_page_t *p = alloc_page();
        if (!p) {
            return NULL;
        }
        const prpl_owner_entry_t *owner = prpl_owner_get(reg->owner_pkg_id);
        if (owner && owner->spill_policy == PRPL_SPILL_FORBID) {
            prpl_tree_harden_page(p, true);
        }
        p->next = reg->head;
        reg->head = p;
        if (!reg->tail) {
            reg->tail = p;
        }
        reg->page_count++;
    }
    void *ptr = reg->head->data + reg->head->used;
    reg->head->used += aligned;
    reg->total_bytes += aligned;
    prpl_owner_add_bytes(reg->owner_pkg_id, (uint64_t)aligned);
    return ptr;
}

/* True O(1) page adoption via tail-to-head splice (Task 8.2). */
void prpl_tree_adopt(prpl_tree_region_t *parent, prpl_tree_region_t *child) {
    if (!parent || !child || !child->head || parent == child) {
        return;
    }
    child->tail->next = parent->head;
    parent->head = child->head;
    if (!parent->tail) {
        parent->tail = child->tail;
    }
    parent->page_count += child->page_count;
    parent->total_bytes += child->total_bytes;
    child->head = NULL;
    child->tail = NULL;
    child->page_count = 0;
    child->total_bytes = 0;
}

void prpl_tree_reset(prpl_tree_region_t *reg) {
    if (!reg) {
        return;
    }
    const prpl_owner_entry_t *owner = prpl_owner_get(reg->owner_pkg_id);
    bool wipe = owner && owner->spill_policy == PRPL_SPILL_FORBID;
    for (prpl_tree_page_t *p = reg->head; p != NULL; p = p->next) {
        if (wipe && p->used > 0u) {
            prpl_volatile_zero(p->data, p->used);
        }
        p->used = 0;
    }
    reg->total_bytes = 0;
}

void prpl_tree_free(prpl_tree_region_t *reg) {
    if (!reg) {
        return;
    }
    const prpl_owner_entry_t *owner = prpl_owner_get(reg->owner_pkg_id);
    bool wipe = owner && owner->spill_policy == PRPL_SPILL_FORBID;
    prpl_tree_page_t *p = reg->head;
    while (p) {
        prpl_tree_page_t *next = p->next;
        if (wipe && p->used > 0u) {
            prpl_volatile_zero(p->data, p->used);
        }
        prpl_tree_unharden_page(p, wipe);
        free(p);
        p = next;
    }
    reg->head = NULL;
    reg->tail = NULL;
    reg->page_count = 0;
    reg->total_bytes = 0;
}

static bool pool_ptr_index(const prpl_pool_t *pool, const void *ptr, size_t *out_idx) {
    if (!pool || !ptr || !pool->buf || pool->slot_size == 0u || pool->capacity == 0u) {
        return false;
    }
    for (size_t i = 0; i < pool->capacity; ++i) {
        if ((const void *)(pool->buf + (i * pool->slot_size)) == ptr) {
            *out_idx = i;
            return true;
        }
    }
    return false;
}

bool prpl_pool_init(prpl_pool_t *pool, size_t slot_size, size_t capacity) {
    if (!pool || slot_size == 0u || capacity == 0u) {
        return false;
    }
    const size_t align = _Alignof(max_align_t) > 16u ? _Alignof(max_align_t) : 16u;
    if (slot_size > SIZE_MAX - align) {
        return false;
    }
    size_t aligned_slot = (slot_size + (align - 1u)) & ~(align - 1u);
    if (capacity > (SIZE_MAX / aligned_slot)) {
        return false;
    }
    pool->buf = (uint8_t *)calloc(capacity, aligned_slot);
    pool->used = (uint8_t *)calloc(capacity, 1u);
    pool->pinned = (uint8_t *)calloc(capacity, 1u);
    if (!pool->buf || !pool->used || !pool->pinned) {
        free(pool->buf);
        free(pool->used);
        free(pool->pinned);
        pool->buf = NULL;
        pool->used = NULL;
        pool->pinned = NULL;
        pool->slot_size = 0;
        pool->capacity = 0;
        return false;
    }
    pool->slot_size = aligned_slot;
    pool->capacity = capacity;
    return true;
}

void *prpl_pool_acquire(prpl_pool_t *pool) {
    if (!pool || !pool->buf || !pool->used) {
        return NULL;
    }
    for (size_t i = 0; i < pool->capacity; ++i) {
        if (!pool->used[i]) {
            pool->used[i] = 1u;
            pool->pinned[i] = 0u;
            return pool->buf + (i * pool->slot_size);
        }
    }
    return NULL;
}

bool prpl_pool_pin(prpl_pool_t *pool, void *ptr, bool pin) {
    size_t idx = 0;
    if (!pool_ptr_index(pool, ptr, &idx) || !pool->used[idx]) {
        return false;
    }
    pool->pinned[idx] = pin ? 1u : 0u;
    return true;
}

bool prpl_pool_is_pinned(const prpl_pool_t *pool, const void *ptr) {
    size_t idx = 0;
    if (!pool_ptr_index(pool, ptr, &idx)) {
        return false;
    }
    return pool->used[idx] != 0u && pool->pinned[idx] != 0u;
}

bool prpl_pool_release(prpl_pool_t *pool, void *ptr) {
    size_t idx = 0;
    if (!pool_ptr_index(pool, ptr, &idx) || !pool->used[idx]) {
        return false;
    }
    if (pool->pinned[idx] != 0u) {
        return false; /* @pin slots cannot be released until unpinned */
    }
    pool->used[idx] = 0u;
    return true;
}

void prpl_pool_destroy(prpl_pool_t *pool) {
    if (!pool) {
        return;
    }
    free(pool->buf);
    free(pool->used);
    free(pool->pinned);
    pool->buf = NULL;
    pool->used = NULL;
    pool->pinned = NULL;
    pool->slot_size = 0;
    pool->capacity = 0;
}
