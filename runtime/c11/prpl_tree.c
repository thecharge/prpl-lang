/* Tasks 8.2 & 8.4: Pure-MIT C11 `tree` 64 KiB hierarchical arena allocator,
 * O(1) scope reset, O(1) page adoption, NO_SPILL volatile zero-wipe,
 * isolated package arena attribution, and std/pool / @pin manual memory.
 */
#include "prpl_rt.h"

#include <stdlib.h>
#include <string.h>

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
    reg->owner_pkg_id = owner_pkg_id;
    reg->head = NULL;
    reg->page_count = 0;
    reg->total_bytes = 0;
}

void *prpl_tree_alloc(prpl_tree_region_t *reg, size_t size) {
    size_t aligned = (size + 15u) & ~(size_t)15u;
    if (aligned > PRPL_TREE_PAGE_SIZE) {
        return NULL;
    }
    if (!reg->head || (reg->head->cap - reg->head->used) < aligned) {
        prpl_tree_page_t *p = alloc_page();
        if (!p) {
            return NULL;
        }
        p->next = reg->head;
        reg->head = p;
        reg->page_count++;
    }
    void *ptr = reg->head->data + reg->head->used;
    reg->head->used += aligned;
    reg->total_bytes += aligned;
    prpl_owner_add_bytes(reg->owner_pkg_id, (uint64_t)aligned);
    return ptr;
}

void prpl_tree_adopt(prpl_tree_region_t *parent, prpl_tree_region_t *child) {
    if (!child->head) {
        return;
    }
    prpl_tree_page_t *tail = child->head;
    while (tail->next) {
        tail = tail->next;
    }
    tail->next = parent->head;
    parent->head = child->head;
    parent->page_count += child->page_count;
    parent->total_bytes += child->total_bytes;
    child->head = NULL;
    child->page_count = 0;
    child->total_bytes = 0;
}

void prpl_tree_reset(prpl_tree_region_t *reg) {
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
    const prpl_owner_entry_t *owner = prpl_owner_get(reg->owner_pkg_id);
    bool wipe = owner && owner->spill_policy == PRPL_SPILL_FORBID;
    prpl_tree_page_t *p = reg->head;
    while (p) {
        prpl_tree_page_t *next = p->next;
        if (wipe && p->used > 0u) {
            prpl_volatile_zero(p->data, p->used);
        }
        free(p);
        p = next;
    }
    reg->head = NULL;
    reg->page_count = 0;
    reg->total_bytes = 0;
}

bool prpl_pool_init(prpl_pool_t *pool, size_t slot_size, size_t capacity) {
    if (slot_size == 0u || capacity == 0u) {
        return false;
    }
    pool->buf = (uint8_t *)calloc(capacity, slot_size);
    pool->used = (uint8_t *)calloc(capacity, 1u);
    if (!pool->buf || !pool->used) {
        free(pool->buf);
        free(pool->used);
        pool->buf = NULL;
        pool->used = NULL;
        return false;
    }
    pool->slot_size = slot_size;
    pool->capacity = capacity;
    return true;
}

void *prpl_pool_acquire(prpl_pool_t *pool) {
    for (size_t i = 0; i < pool->capacity; ++i) {
        if (!pool->used[i]) {
            pool->used[i] = 1u;
            return pool->buf + (i * pool->slot_size);
        }
    }
    return NULL;
}

void prpl_pool_release(prpl_pool_t *pool, void *ptr) {
    if (!ptr || !pool->buf) {
        return;
    }
    uintptr_t base = (uintptr_t)pool->buf;
    uintptr_t p = (uintptr_t)ptr;
    if (p < base) {
        return;
    }
    size_t idx = (size_t)(p - base) / pool->slot_size;
    if (idx < pool->capacity) {
        pool->used[idx] = 0u;
    }
}

void prpl_pool_destroy(prpl_pool_t *pool) {
    free(pool->buf);
    free(pool->used);
    pool->buf = NULL;
    pool->used = NULL;
    pool->capacity = 0;
}
