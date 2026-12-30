struct prpl_vring {
    unsigned depth;
    prpl_vring_t *forward;
    prpl_val_t *slots;
    prpl_owner *storage;
    int64_t cap;
    int64_t head;
    int64_t len;
};

struct prpl_vboard {
    unsigned depth;
    prpl_vboard_t *forward;
    prpl_board_map *table;
    prpl_board_map *spare;
};

// Each scope owns an independent allocation chain. Detach it while promoting roots.
typedef struct {
    prpl_arena_mark_t mark;
#if defined(PRPL_MEM_ENGINE_SLAB) && !defined(PRPL_EMBEDDED_NO_STD)
    uint8_t *buffer;
    size_t capacity;
#endif
} prpl_storage;

static prpl_storage prpl_storage_take(void) {
    prpl_storage storage = {.mark = prpl_arena_save()};
#ifndef PRPL_EMBEDDED_NO_STD
    prpl_owners = NULL;
#endif
#if defined(PRPL_EMBEDDED_NO_STD)
    // The fixed slab has no second address space.
#elif defined(PRPL_PACKAGE_COUNT)
    memset(prpl_cursors, 0, sizeof(prpl_cursors));
#elif defined(PRPL_MEM_ENGINE_SLAB)
    storage.buffer = g_prpl_slab_buf;
    storage.capacity = g_prpl_slab_cap;
    g_prpl_slab_buf = NULL;
    g_prpl_slab_cap = g_prpl_slab_used = 0;
#elif defined(PRPL_MEM_ENGINE_HEAP)
    g_prpl_heap_head = NULL;
#else
    g_prpl_tree_head = NULL;
#endif
    return storage;
}

static void prpl_storage_restore(prpl_storage storage) {
    prpl_owners = storage.mark.owners;
#if defined(PRPL_EMBEDDED_NO_STD)
    (void)storage;
#elif defined(PRPL_PACKAGE_COUNT)
    memcpy(prpl_cursors, storage.mark.saved, sizeof(prpl_cursors));
#elif defined(PRPL_MEM_ENGINE_SLAB)
    g_prpl_slab_buf = storage.buffer;
    g_prpl_slab_cap = storage.capacity;
    g_prpl_slab_used = storage.mark.used;
#elif defined(PRPL_MEM_ENGINE_HEAP)
    g_prpl_heap_head = storage.mark.page;
#else
    g_prpl_tree_head = storage.mark.page;
#endif
}

#if defined(__GLIBC__) && defined(PRPL_MEM_ENGINE_TREE)
#include <malloc.h>
#endif

static void prpl_storage_drop(prpl_storage child) {
    prpl_storage parent = prpl_storage_take();
    prpl_storage_restore(child);
    prpl_detached_cleanup = true;
    prpl_arena_rewind((prpl_arena_mark_t){.live = g_prpl_live_bytes});
    prpl_detached_cleanup = false;
#if defined(PRPL_MEM_ENGINE_SLAB) && !defined(PRPL_EMBEDDED_NO_STD)
    free(child.buffer);
#endif
    prpl_storage_restore(parent);
#if defined(__GLIBC__) && defined(PRPL_MEM_ENGINE_TREE)
    // Parent allocations can pin the freed pages below the process break.
    if (child.mark.live - parent.mark.live > 64 * PRPL_TREE_PAGE_BYTES)
        malloc_trim(0);
#endif
}

typedef struct prpl_change {
    struct prpl_change *next;
    prpl_val_t handle;
    union {
        prpl_vring_t ring;
        prpl_vboard_t board;
    } saved;
} prpl_change;

typedef struct prpl_scope {
    prpl_storage parent;
    bool borrowed;
    struct prpl_scope *outer;
    prpl_change *changes;
    void (*committed)(void *);
    void *context;
} prpl_scope;

#define PRPL_HAS_ARENA_SCOPE 1
static PRPL_TLS prpl_scope *prpl_current_scope;
static PRPL_TLS unsigned prpl_depth;
static PRPL_TLS unsigned prpl_read_depth;
static PRPL_TLS bool prpl_read_conflict;
static PRPL_TLS const prpl_vboard_t *prpl_isolated_board;

static inline void prpl_check_isolation(const prpl_vboard_t *board) {
    if (prpl_isolated_board && board != prpl_isolated_board)
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_READ_ONLY_WRITE, 0);
}

static void prpl_require_writable(unsigned depth) {
    if (depth < prpl_read_depth) {
        prpl_read_conflict = true;
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_READ_ONLY_WRITE, 0);
    }
}

#ifndef PRPL_EMBEDDED_NO_STD
// Explicit exit skips normal scope completion. Never retire storage borrowed from a server.
static void prpl_drop_scope_parents(void) {
    while (prpl_current_scope && !prpl_current_scope->borrowed) {
        prpl_scope *scope = prpl_current_scope;
        prpl_current_scope = scope->outer;
        --prpl_depth;
        prpl_storage_drop(scope->parent);
    }
}
#endif

static void prpl_rollback_scopes_to(void *target);

static void prpl_scope_begin(prpl_scope *scope) {
#ifndef PRPL_EMBEDDED_NO_STD
    prpl_drop_parents = prpl_drop_scope_parents;
#endif
#ifdef PRPL_HAS_SETJMP
    prpl_unwind_scopes = prpl_rollback_scopes_to;
#endif
    scope->borrowed = false;
    scope->parent = prpl_storage_take();
    scope->outer = prpl_current_scope;
    scope->changes = NULL;
    scope->committed = NULL;
    scope->context = NULL;
    prpl_current_scope = scope;
    prpl_active_scope_ptr = scope;
    ++prpl_depth;
}

static prpl_change *prpl_log_write(prpl_val_t handle) {
    prpl_change *change = prpl_rt_alloc(sizeof(*change));
    change->handle = handle;
    change->next = prpl_current_scope->changes;
    prpl_current_scope->changes = change;
    return change;
}

static void prpl_board_write(prpl_vboard_t *board) {
    prpl_require_writable(board->depth);
    if (board->depth == prpl_depth)
        return;
    prpl_board_map *table = pv_board_snapshot(board->table);
    prpl_log_write((prpl_val_t){.tag = PV_BOARD, .as.board = board})->saved.board = *board;
    board->depth = prpl_depth;
    board->table = table;
}

static void prpl_ring_storage(prpl_vring_t *ring, int64_t cap) {
    ring->slots = prpl_rt_alloc((size_t)cap * sizeof(*ring->slots));
    ring->storage = prpl_rt_alloc((size_t)cap * sizeof(*ring->storage));
    for (int64_t i = 0; i < cap; ++i) {
        ring->storage[i].next = prpl_owners;
        prpl_owners = &ring->storage[i];
    }
    ring->cap = cap;
}

static void prpl_ring_write(prpl_vring_t *ring) {
    prpl_require_writable(ring->depth);
    if (ring->depth == prpl_depth)
        return;
    prpl_vring_t copy = *ring;
    prpl_ring_storage(&copy, ring->cap);
    for (int64_t i = 0; i < ring->len; ++i) {
        int64_t slot = (ring->head + i) % ring->cap;
        copy.slots[slot] = pv_store_owned(&copy.storage[slot], ring->slots[slot]);
    }
    prpl_log_write((prpl_val_t){.tag = PV_RING, .as.ring = ring})->saved.ring = *ring;
    copy.depth = prpl_depth;
    *ring = copy;
}
