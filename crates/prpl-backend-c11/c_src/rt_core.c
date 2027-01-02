#ifdef PRPL_EMBEDDED_NO_STD
typedef struct {
    void *page;
    size_t used;
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;
static uint64_t g_prpl_arena_resets = 0;
static prpl_arena_mark_t prpl_arena_save(void) {
    return (prpl_arena_mark_t){NULL, prpl_slab_offset, g_prpl_live_bytes, prpl_owners,
                               prpl_owned_bytes};
}
static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    if (mark.used <= prpl_slab_offset)
        prpl_slab_offset = mark.used;
    g_prpl_arena_resets++;
}
static void prpl_rt_cleanup(void) {}
static void prpl_rt_thread_cleanup(void) {}
static void *prpl_rt_alloc_raw(size_t n) {
    prpl_charge_raw(n);
    size_t need = n > 0 ? n : 1u;
    void *p = malloc(need);
    if (!p) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        return NULL;
    }
    return p;
}
static void *prpl_rt_alloc(size_t n) {
    void *p = prpl_rt_alloc_raw(n > 0 ? n : 1u);
    if (p)
        memset(p, 0, n > 0 ? n : 1u);
    if (!p) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        return NULL;
    }
    return p;
}
#else
#if !defined(PRPL_PACKAGE_COUNT) && !defined(PRPL_MEM_ENGINE_SLAB) &&                              \
    !defined(PRPL_MEM_ENGINE_HEAP) && !defined(PRPL_MEM_ENGINE_TREE)
#define PRPL_MEM_ENGINE_TREE 1
#endif
#if !defined(PRPL_WASM_NO_FS) && !defined(__wasm__) && (defined(__unix__) || defined(__APPLE__))
#include <unistd.h>
typedef struct prpl_temp_dir {
    struct prpl_temp_dir *next;
    char path[];
} prpl_temp_dir_t;
static PRPL_TLS prpl_temp_dir_t *prpl_temp_dirs;

static void prpl_cleanup_temp_dirs(void) {
    while (prpl_temp_dirs) {
        prpl_temp_dir_t *dir = prpl_temp_dirs;
        prpl_temp_dirs = dir->next;
        /* Never recurse into files created by the program. */
        (void)rmdir(dir->path);
        free(dir);
    }
}
#else
static void prpl_cleanup_temp_dirs(void) {}
#endif

static PRPL_TLS void (*prpl_drop_parents)(void);
static void prpl_rt_thread_cleanup(void);

static void prpl_rt_cleanup(void) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_fs_cleanup_all();
#endif
    if (prpl_drop_parents)
        prpl_drop_parents();
    prpl_rt_thread_cleanup();
}

static PRPL_TLS bool g_prpl_cleanup_registered = false;
static PRPL_TLS bool g_prpl_is_worker_thread = false;
static PRPL_TLS bool g_prpl_spill_forbid = false;
static PRPL_TLS bool g_prpl_spill_init = false;
static PRPL_TLS uint64_t g_prpl_arena_resets = 0;

static void prpl_rt_init_spill_policy(void) {
    if (g_prpl_spill_init)
        return;
    g_prpl_spill_init = true;
#ifdef PRPL_SPILL_FORBID
    g_prpl_spill_forbid = true;
#else
    const char *sp = getenv(PRPL_ENV_SPILL_POLICY);
    if (sp && strcmp(sp, "forbid") == 0) {
        g_prpl_spill_forbid = true;
    }
#endif
#if defined(__linux__) && !defined(__wasm__)
    if (g_prpl_spill_forbid) {
        (void)prctl(PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
#endif
}

/* Validate before alignment and leave room for allocator metadata on 32-bit hosts. */
static size_t prpl_aligned_request(size_t n) {
    if (n > SIZE_MAX - 65536u || n > (size_t)INT64_MAX - 16u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return 0;
    }
    return ((n ? n : 1u) + 15u) & ~(size_t)15u;
}

#if defined(PRPL_PACKAGE_COUNT)
// Independent bump cursors let a caller retain a result in its original package.
// A mark records every cursor because a nested call can allocate in several packages.
typedef struct prpl_package_page {
    struct prpl_package_page *previous;
    size_t capacity, filled;
    _Alignas(16) uint8_t bytes[];
} prpl_package_page;

typedef struct {
    prpl_package_page *head;
    size_t used;
} prpl_cursor;

static PRPL_TLS prpl_cursor prpl_cursors[PRPL_PACKAGE_COUNT];
static PRPL_TLS size_t prpl_package_id;

typedef struct {
    prpl_cursor saved[PRPL_PACKAGE_COUNT];
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t mark = {
        .live = g_prpl_live_bytes, .owners = prpl_owners, .owned = prpl_owned_bytes};
    memcpy(mark.saved, prpl_cursors, sizeof(prpl_cursors));
    return mark;
}

static void prpl_cursor_rewind(prpl_cursor *cursor, prpl_cursor mark) {
    while (cursor->head && cursor->head != mark.head) {
        prpl_package_page *page = cursor->head;
        if (g_prpl_spill_forbid)
            prpl_volatile_zero_rt(page->bytes, cursor->used);
        prpl_slots_drop(cursor->used);
        cursor->head = page->previous;
        cursor->used = cursor->head ? cursor->head->filled : 0;
        free(page);
    }
    if (cursor->used > mark.used) {
        size_t delta = cursor->used - mark.used;
        uint8_t *start = cursor->head->bytes + mark.used;
        if (g_prpl_spill_forbid)
            prpl_volatile_zero_rt(start, delta);
        ASAN_POISON_MEMORY_REGION(start, delta);
        prpl_slots_drop(delta);
        cursor->used = mark.used;
    }
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    for (size_t i = 0; i < PRPL_PACKAGE_COUNT; ++i)
        prpl_cursor_rewind(&prpl_cursors[i], mark.saved[i]);
    g_prpl_arena_resets++;
}

static void prpl_rt_thread_cleanup(void) {
    prpl_owner_unwind(NULL);
    prpl_release_marks();
    prpl_cleanup_temp_dirs();
    for (size_t i = 0; i < PRPL_PACKAGE_COUNT; ++i)
        prpl_cursor_rewind(&prpl_cursors[i], (prpl_cursor){0});
}

static size_t prpl_cursor_capacity(prpl_cursor *cursor, size_t need) {
    switch (prpl_engine[prpl_package_id]) {
    case PRPL_P_FIXED:
        if (cursor->head || PRPL_PACKAGE_FIXED_BYTES > SIZE_MAX || need > PRPL_PACKAGE_FIXED_BYTES)
            return 0;
        return (size_t)PRPL_PACKAGE_FIXED_BYTES;
    case PRPL_P_SLAB:
        if (cursor->head || need > SIZE_MAX - 65536u)
            return 0;
        return need + 64u > 8388608u ? need + 65536u : 8388608u;
    case PRPL_P_HEAP:
        return need;
    default:
        return need > PRPL_TREE_PAGE_BYTES ? need : PRPL_TREE_PAGE_BYTES;
    }
}

static void *prpl_rt_alloc_raw(size_t n) {
    size_t need = prpl_aligned_request(n);
    if (!need)
        return NULL;
    prpl_cursor *cursor = &prpl_cursors[prpl_package_id];
    size_t capacity = 0;
    if (!cursor->head || need > cursor->head->capacity - cursor->used) {
        capacity = prpl_cursor_capacity(cursor, need);
        if (!capacity || capacity > SIZE_MAX - sizeof(prpl_package_page)) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_SLAB_CAPACITY_EXCEEDED, g_prpl_allocation_line);
            return NULL;
        }
    }
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (capacity) {
        if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
            g_prpl_cleanup_registered = true;
            atexit(prpl_rt_cleanup);
        }
        prpl_package_page *page = malloc(sizeof(*page) + capacity);
        if (!page) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
            return NULL;
        }
        if (cursor->head)
            cursor->head->filled = cursor->used;
        page->previous = cursor->head;
        page->capacity = capacity;
        cursor->head = page;
        cursor->used = 0;
    }
    void *ptr = cursor->head->bytes + cursor->used;
    cursor->used += need;
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    prpl_slots_take(need);
#ifdef PRPL_PROFILE_SLOTS
    atomic_fetch_add(&prpl_package_bytes[prpl_package_id], need);
#endif
    return ptr;
}
#elif defined(PRPL_MEM_ENGINE_SLAB)
/* ===== Memory Engine: Contiguous Fixed-Block Bump Slab (zero malloc in hot path) ===== */
#ifndef PRPL_SLAB_BYTES
#define PRPL_SLAB_BYTES (8u * 1024u * 1024u)
#endif
typedef struct {
    void *page;
    size_t used;
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;

static PRPL_TLS uint8_t *g_prpl_slab_buf = NULL;
static PRPL_TLS size_t g_prpl_slab_cap = 0;
static PRPL_TLS size_t g_prpl_slab_used = 0;

static void prpl_rt_thread_cleanup(void) {
    prpl_owner_unwind(NULL);
    prpl_release_marks();
    prpl_cleanup_temp_dirs();
    if (g_prpl_slab_buf) {
        prpl_slots_drop(g_prpl_slab_used);
        if (g_prpl_spill_forbid && g_prpl_slab_used > 0u) {
            prpl_volatile_zero_rt(g_prpl_slab_buf, g_prpl_slab_used);
        }
        free(g_prpl_slab_buf);
        g_prpl_slab_buf = NULL;
        g_prpl_slab_cap = 0;
        g_prpl_slab_used = 0;
    }
}
static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m = {NULL, g_prpl_slab_used, g_prpl_live_bytes, prpl_owners,
                           prpl_owned_bytes};
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    if (g_prpl_slab_buf && mark.used < g_prpl_slab_used) {
        prpl_slots_drop(g_prpl_slab_used - mark.used);
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_slab_buf + mark.used, g_prpl_slab_used - mark.used);
        }
        ASAN_POISON_MEMORY_REGION(g_prpl_slab_buf + mark.used, g_prpl_slab_used - mark.used);
        g_prpl_slab_used = mark.used;
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    size_t need = prpl_aligned_request(n);
    if (!need)
        return NULL;
    size_t cap = PRPL_SLAB_BYTES;
#ifndef PRPL_FIXED_SLAB
    if (n + 64u > cap)
        cap = n + 65536u;
#endif
    size_t available = g_prpl_slab_buf ? g_prpl_slab_cap - g_prpl_slab_used : cap;
    if (need > available) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_SLAB_CAPACITY_EXCEEDED, g_prpl_allocation_line);
        return NULL;
    }
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_slab_buf) {
        if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
            g_prpl_cleanup_registered = true;
            atexit(prpl_rt_cleanup);
        }
        g_prpl_slab_buf = (uint8_t *)malloc(cap);
        if (!g_prpl_slab_buf) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_SLAB_OUT_OF_MEMORY, g_prpl_allocation_line);
            return NULL;
        }
        g_prpl_slab_cap = cap;
        g_prpl_slab_used = 0;
    }
    void *ptr = g_prpl_slab_buf + g_prpl_slab_used;
    g_prpl_slab_used += need;
    prpl_slots_take(need);
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}

#elif defined(PRPL_MEM_ENGINE_HEAP)
/* ===== Memory Engine: Direct OS Heap (malloc/free per allocation, scope-tracked) ===== */
typedef struct prpl_heap_node {
    struct prpl_heap_node *next;
    size_t bytes;
    _Alignas(16) uint8_t data[1];
} prpl_heap_node_t;

typedef struct {
    prpl_heap_node_t *page;
    size_t used;
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;

static PRPL_TLS prpl_heap_node_t *g_prpl_heap_head = NULL;

static void prpl_rt_thread_cleanup(void) {
    prpl_owner_unwind(NULL);
    prpl_release_marks();
    prpl_cleanup_temp_dirs();
    prpl_heap_node_t *cur = g_prpl_heap_head;
    g_prpl_heap_head = NULL;
    while (cur) {
        prpl_heap_node_t *next = cur->next;
        prpl_slots_drop(cur->bytes);
        if (g_prpl_spill_forbid && cur->bytes > 0u) {
            prpl_volatile_zero_rt(cur->data, cur->bytes);
        }
        free(cur);
        cur = next;
    }
}
static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m = {g_prpl_heap_head, 0u, g_prpl_live_bytes, prpl_owners, prpl_owned_bytes};
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    while (g_prpl_heap_head && g_prpl_heap_head != mark.page) {
        prpl_heap_node_t *node = g_prpl_heap_head;
        g_prpl_heap_head = node->next;
        prpl_slots_drop(node->bytes);
        if (g_prpl_spill_forbid && node->bytes > 0u) {
            prpl_volatile_zero_rt(node->data, node->bytes);
        }
        free(node);
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    size_t need = prpl_aligned_request(n);
    if (!need)
        return NULL;
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    prpl_heap_node_t *node = (prpl_heap_node_t *)malloc(sizeof(prpl_heap_node_t) + need);
    if (!node) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        return NULL;
    }
    node->bytes = need;
    node->next = g_prpl_heap_head;
    g_prpl_heap_head = node;
    prpl_slots_take(need);
    return node->data;
}

#else
/* ===== Memory Engine: Hierarchical Scoped Tree Arena (default) ===== */
typedef struct prpl_tree_pg {
    struct prpl_tree_pg *next;
    size_t cap, used, dirty;
    _Alignas(16) uint8_t data[1];
} prpl_tree_pg_t;
typedef struct {
    prpl_tree_pg_t *page;
    size_t used;
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;
static PRPL_TLS prpl_tree_pg_t *g_prpl_tree_head = NULL;
static PRPL_TLS prpl_tree_pg_t *g_prpl_tree_cache = NULL;
static PRPL_TLS size_t g_prpl_tree_cache_len = 0;
enum { PRPL_TREE_DEFAULT_SPARES = 2 };
static PRPL_TLS size_t prpl_spare_pages = PRPL_TREE_DEFAULT_SPARES;

// A libc group can retain many retired pages while one long-lived allocation survives.
// Give each Linux arena page independent backing. Warm requests take pages from the cache.
static prpl_tree_pg_t *prpl_tree_new_page(size_t cap) {
    size_t size = sizeof(prpl_tree_pg_t) + cap;
#ifdef PRPL_LARGE_OWNERS
    prpl_tree_pg_t *page = prpl_map_payload(size);
    if (!page)
        return NULL;
    ASAN_POISON_MEMORY_REGION(page->data, size - offsetof(prpl_tree_pg_t, data));
    return page;
#else
    return malloc(size);
#endif
}

static void prpl_rt_free_page(prpl_tree_pg_t *pg) {
    if (!pg)
        return;
    if (g_prpl_spill_forbid && pg->used > 0u) {
        prpl_volatile_zero_rt(pg->data, pg->used);
    }
#ifdef PRPL_LARGE_OWNERS
    size_t size = sizeof(*pg) + pg->cap;
    ASAN_UNPOISON_MEMORY_REGION(pg, size);
    munmap(pg, size);
#else
    free(pg);
#endif
}

static void prpl_release_spares(void) {
    prpl_tree_pg_t *cur = g_prpl_tree_cache;
    g_prpl_tree_cache = NULL;
    g_prpl_tree_cache_len = 0;
    while (cur) {
        prpl_tree_pg_t *next = cur->next;
        prpl_rt_free_page(cur);
        cur = next;
    }
}

static void prpl_rt_thread_cleanup(void) {
    prpl_owner_unwind(NULL);
    prpl_release_marks();
    prpl_cleanup_temp_dirs();
    prpl_tree_pg_t *cur = g_prpl_tree_head;
    g_prpl_tree_head = NULL;
    while (cur) {
        prpl_tree_pg_t *next = cur->next;
        prpl_slots_drop(cur->used);
        prpl_rt_free_page(cur);
        cur = next;
    }
    prpl_release_spares();
}

static void prpl_trim_spares(void) {
    while (g_prpl_tree_cache && g_prpl_tree_cache_len > prpl_spare_pages) {
        prpl_tree_pg_t *pg = g_prpl_tree_cache;
        g_prpl_tree_cache = pg->next;
        g_prpl_tree_cache_len--;
        prpl_rt_free_page(pg);
    }
}
static prpl_arena_mark_t prpl_arena_save(void) {
    return (prpl_arena_mark_t){.owned = prpl_owned_bytes,
                               .owners = prpl_owners,
                               .live = g_prpl_live_bytes,
                               .page = g_prpl_tree_head,
                               .used = g_prpl_tree_head ? g_prpl_tree_head->used : 0u};
}
static size_t prpl_spare_cap_bytes(void) {
    return (prpl_spare_pages == PRPL_TREE_DEFAULT_SPARES && !g_prpl_is_worker_thread ? 16u : 2u) *
           PRPL_TREE_PAGE_BYTES;
}
static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    while (g_prpl_tree_head && g_prpl_tree_head != mark.page) {
        prpl_tree_pg_t *pg = g_prpl_tree_head;
        g_prpl_tree_head = pg->next;
        prpl_slots_drop(pg->used);
        if (pg->cap <= prpl_spare_cap_bytes() && g_prpl_tree_cache_len < prpl_spare_pages) {
            if (g_prpl_spill_forbid && pg->used > 0u)
                prpl_volatile_zero_rt(pg->data, pg->used);
            ASAN_POISON_MEMORY_REGION(pg->data, pg->used);
            if (pg->used > pg->dirty)
                pg->dirty = pg->used;
            pg->used = 0u;
            pg->next = g_prpl_tree_cache;
            g_prpl_tree_cache = pg;
            g_prpl_tree_cache_len++;
        } else {
            prpl_rt_free_page(pg);
        }
    }
    if (g_prpl_tree_head && g_prpl_tree_head == mark.page && g_prpl_tree_head->used > mark.used) {
        prpl_slots_drop(g_prpl_tree_head->used - mark.used);
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_tree_head->data + mark.used,
                                  g_prpl_tree_head->used - mark.used);
        }
        ASAN_POISON_MEMORY_REGION(g_prpl_tree_head->data + mark.used,
                                  g_prpl_tree_head->used - mark.used);
        if (g_prpl_tree_head->used > g_prpl_tree_head->dirty)
            g_prpl_tree_head->dirty = g_prpl_tree_head->used;
        g_prpl_tree_head->used = mark.used;
    }
    g_prpl_arena_resets++;
}
static size_t prpl_page_capacity(size_t need) {
    if (need <= PRPL_TREE_PAGE_BYTES)
        return PRPL_TREE_PAGE_BYTES;
    if (need <= 2u * PRPL_TREE_PAGE_BYTES)
        return 2u * PRPL_TREE_PAGE_BYTES;
    return need;
}
static prpl_tree_pg_t *prpl_take_spare(size_t cap) {
    prpl_tree_pg_t **link = &g_prpl_tree_cache;
    while (*link && ((*link)->cap < cap || (*link)->cap > cap * 2u))
        link = &(*link)->next;
    if (!*link)
        return NULL;
    prpl_tree_pg_t *page = *link;
    *link = page->next;
    --g_prpl_tree_cache_len;
    return page;
}
static void *prpl_rt_alloc_raw_ex(size_t n, bool *zeroed) {
    size_t need = prpl_aligned_request(n);
    if (!need)
        return NULL;
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    if (!g_prpl_tree_head || need > g_prpl_tree_head->cap - g_prpl_tree_head->used) {
        size_t cap = prpl_page_capacity(need);
        prpl_tree_pg_t *pg = prpl_take_spare(cap);
        if (!pg) {
            if (cap > SIZE_MAX - sizeof(prpl_tree_pg_t)) {
                prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
                return NULL;
            }
            pg = prpl_tree_new_page(cap);
            if (!pg) {
                prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
                return NULL;
            }
            pg->cap = cap;
            pg->used = pg->dirty = 0u;
        }
        pg->next = g_prpl_tree_head;
        g_prpl_tree_head = pg;
    }
    size_t old_used = g_prpl_tree_head->used;
    void *ptr = g_prpl_tree_head->data + old_used;
    g_prpl_tree_head->used = old_used + need;
#ifdef PRPL_LARGE_OWNERS
    if (zeroed)
        *zeroed = old_used >= g_prpl_tree_head->dirty;
#else
    (void)zeroed;
#endif
    prpl_slots_take(need);
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}
static void *prpl_rt_alloc_raw(size_t n) { return prpl_rt_alloc_raw_ex(n, NULL); }
#endif
static void *prpl_rt_alloc(size_t n) {
    size_t sz = ((n ? n : 1u) + 15u) & ~(size_t)15u;
#if defined(PRPL_MEM_ENGINE_TREE) && defined(PRPL_LARGE_OWNERS)
    bool zeroed = false;
    void *ptr = prpl_rt_alloc_raw_ex(n, &zeroed);
    if (ptr && !zeroed)
        memset(ptr, 0, sz);
#elif defined(PRPL_LARGE_OWNERS)
    void *ptr = prpl_rt_alloc_raw(n);
    if (ptr && sz <= 16u * PRPL_TREE_PAGE_BYTES)
        memset(ptr, 0, sz);
#else
    void *ptr = prpl_rt_alloc_raw(n);
    if (ptr)
        memset(ptr, 0, sz);
#endif
    return ptr;
}
#endif
static bool pv_charge_list_allocation(int64_t count, size_t item_size);
static inline prpl_uvec_i64_t prpl_uvec_i64_fill(int64_t n, int64_t val) {
    prpl_uvec_i64_t v = {NULL, n > 0 ? n : 0, NULL, 0};
    if (!pv_charge_list_allocation(v.len, sizeof(int64_t)) || v.len == 0)
        return (prpl_uvec_i64_t){0};
    v.data = (int64_t *)(val == 0 ? prpl_rt_alloc((size_t)v.len * sizeof(int64_t))
                                  : prpl_rt_alloc_raw((size_t)v.len * sizeof(int64_t)));
    if (v.data && val != 0)
        for (int64_t i = 0; i < v.len; ++i)
            v.data[i] = val;
    return v;
}

static char *prpl_rt_strdup(const char *s) {
    size_t n = strlen(s);
    char *copy = (char *)prpl_rt_alloc(n + 1);
    memcpy(copy, s, n + 1);
    return copy;
}

typedef enum {
    PV_NULL = 0,
    PV_INT,
    PV_UINT,
    PV_WORD,
    PV_FLOAT,
    PV_DECIMAL,
    PV_BOOL,
    PV_TEXT,
    PV_LIST,
    PV_REC,
    PV_ENUM,
    PV_ERR,
    PV_FN,
    PV_STREAM,
    PV_QTY,
    PV_RING,
    PV_BOARD,
    PV_FILE,
    PV_CSV
} prpl_tag_t;

typedef struct prpl_val prpl_val_t;
typedef struct prpl_vlist prpl_vlist_t;
typedef struct prpl_vrec prpl_vrec_t;
typedef struct prpl_venum prpl_venum_t;
typedef struct prpl_verr prpl_verr_t;
typedef struct prpl_vstream prpl_vstream_t;
typedef struct prpl_vring prpl_vring_t;
typedef struct prpl_vboard prpl_vboard_t;
typedef struct {
    double val;
    int8_t m, s, kg, a, rad;
} prpl_qty_t;
typedef prpl_val_t (*prpl_closure_fn_t)(prpl_vrec_t *env, int argc, const prpl_val_t *argv);
typedef bool (*prpl_step_val_fn_t)(void *frame, prpl_val_t *out);

typedef struct prpl_unwind_frame {
#ifdef PRPL_PACKAGE_COUNT
    size_t package;
#endif
    int allocation_line;
    int otel_depth;
    size_t call_depth;
    uint64_t defer_mask;
    jmp_buf jb;
    void *scope;
    struct prpl_unwind_frame *prev;
} prpl_unwind_frame_t;

typedef struct prpl_mem_budget {
    int64_t used;
    int64_t limit;
    int64_t needed;
    bool tripped;
    jmp_buf jb;
    struct prpl_mem_budget *prev;
} prpl_mem_budget_t;

static PRPL_TLS int g_prpl_otel_depth = 0;
static void prpl_otel_unwind_to(int target_depth, bool is_error);
static PRPL_TLS void *prpl_active_scope_ptr = NULL;
static PRPL_TLS void (*prpl_unwind_scopes)(void *target) = NULL;
PRPL_ROOT_TLS prpl_unwind_frame_t *g_prpl_unwind = NULL;
static inline void prpl_enter_frame(prpl_unwind_frame_t *frame) {
#ifdef PRPL_PACKAGE_COUNT
    frame->package = prpl_package_id;
#endif
    frame->allocation_line = g_prpl_allocation_line;
    frame->otel_depth = g_prpl_otel_depth;
    frame->call_depth = g_prpl_call_depth;
    frame->scope = prpl_active_scope_ptr;
    (void)prpl_unwind_scopes;
    g_prpl_unwind = frame;
}

#if defined(PRPL_HAS_SETJMP)
static void prpl_jump_to_handler(prpl_unwind_frame_t *frame, int status) {
#ifdef PRPL_PACKAGE_COUNT
    prpl_package_id = frame->package;
#endif
    if (prpl_unwind_scopes)
        prpl_unwind_scopes(frame->scope);
    g_prpl_allocation_line = frame->allocation_line;
    g_prpl_call_depth = frame->call_depth;
    prpl_otel_unwind_to(frame->otel_depth, true);
    longjmp(frame->jb, status);
}
#endif
static PRPL_TLS prpl_mem_budget_t *g_prpl_mem = NULL;
#ifndef PRPL_PACKAGE_BUDGET
#define PRPL_PACKAGE_BUDGET (-1LL)
#endif
static PRPL_TLS int64_t g_prpl_global_budget = PRPL_PACKAGE_BUDGET;

static PRPL_TLS int64_t g_prpl_allocated_bytes = 0;
PRPL_ROOT_TLS bool g_prpl_in_fault = false;
static PRPL_TLS const char *g_prpl_fault_code = NULL;
static PRPL_TLS char g_prpl_fault_msg[256];
static PRPL_TLS int g_prpl_fault_line = 0;

// Freestanding targets return to generated C after a fault. A later call in
// the same expression must not run while the caller is unwinding.
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_CALL_VALUE(...) (g_prpl_in_fault ? pv_null() : (__VA_ARGS__))
#else
#define PRPL_CALL_VALUE(...) (__VA_ARGS__)
#endif

static void prpl_unwind_raise(const char *code, const char *msg, int line) {
    if (g_prpl_unwind) {
        // On targets without longjmp the rest of the C expression may still run.
        if (g_prpl_in_fault)
            return;
        g_prpl_in_fault = true;
        g_prpl_fault_code = code;
        snprintf(g_prpl_fault_msg, sizeof(g_prpl_fault_msg), "%s", msg ? msg : "");
        g_prpl_fault_line = line;
#if defined(PRPL_HAS_SETJMP)
        prpl_jump_to_handler(g_prpl_unwind, 1);
#else
        return;
#endif
    }
    prpl_uncaught(code, msg ? msg : "", line);
}

static void prpl_rethrow_fault(void) {
    if (!g_prpl_in_fault)
        return;
    if (g_prpl_unwind) {
#if defined(PRPL_HAS_SETJMP)
        prpl_jump_to_handler(g_prpl_unwind, 1);
#else
        return;
#endif
    }
    prpl_uncaught(g_prpl_fault_code ? g_prpl_fault_code : PRPL_CODE_F001, g_prpl_fault_msg,
                  g_prpl_fault_line);
}

// Each deferred action gets a fresh handler. A failed action must neither
// cancel earlier actions nor replace a fault already being unwound.
typedef struct {
    prpl_unwind_frame_t frame;
    bool pending;
    const char *code;
    char message[sizeof(g_prpl_fault_msg)];
    int line;
} prpl_defer_guard_t;

static inline void prpl_begin_defer(prpl_defer_guard_t *guard) {
    guard->pending = g_prpl_in_fault;
    if (guard->pending) {
        guard->code = g_prpl_fault_code;
        memcpy(guard->message, g_prpl_fault_msg, sizeof(guard->message));
        guard->line = g_prpl_fault_line;
        g_prpl_in_fault = false;
    }
    guard->frame.prev = g_prpl_unwind;
    prpl_enter_frame(&guard->frame);
}

static inline void prpl_end_defer(const prpl_defer_guard_t *guard) {
    g_prpl_unwind = guard->frame.prev;
    if (guard->pending) {
        g_prpl_in_fault = true;
        g_prpl_fault_code = guard->code;
        memcpy(g_prpl_fault_msg, guard->message, sizeof(guard->message));
        g_prpl_fault_line = guard->line;
    }
}

static void pv_init_global_budget(void) {
    const char *env = getenv(PRPL_ENV_MEM_BUDGET);
    if (env && env[0]) {
        int64_t requested = strtoll(env, NULL, 10);
        if (requested >= 0 && (g_prpl_global_budget < 0 || requested < g_prpl_global_budget))
            g_prpl_global_budget = requested;
    }
}

static void pv_mem_account(int64_t bytes) {
    if (bytes <= 0)
        return;
    if (bytes > INT64_MAX - g_prpl_live_bytes) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    if (!g_prpl_mem) {
        if (g_prpl_global_budget >= 0 && bytes > g_prpl_global_budget - g_prpl_live_bytes) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_MEMORY_BUDGET_EXCEEDED_OUTSIDE_MEM_LIMIT,
                       g_prpl_allocation_line);
            return;
        }
    }
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        if (bytes > b->limit - b->used) {
            if (!b->tripped) {
                b->needed = bytes;
                b->tripped = true;
            }
            g_prpl_in_fault = true;
            g_prpl_fault_code = "MEM_FULL";
            snprintf(g_prpl_fault_msg, sizeof(g_prpl_fault_msg), "memory is full");
            g_prpl_fault_line = g_prpl_allocation_line;
#if defined(PRPL_HAS_SETJMP)
            if (g_prpl_unwind)
                prpl_jump_to_handler(g_prpl_unwind, 2);
            longjmp(b->jb, 2);
#else
            return;
#endif
        }
    }
    prpl_claim(bytes);
    if (bytes > INT64_MAX - g_prpl_allocated_bytes)
        g_prpl_allocated_bytes = INT64_MAX;
    else
        g_prpl_allocated_bytes += bytes;
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        b->used += bytes;
    }
    g_prpl_live_bytes += bytes;
    prpl_observe_charge((uint64_t)g_prpl_live_bytes);
}

static bool pv_charge_list_allocation(int64_t count, size_t item_size) {
    if (count > (INT64_MAX - 16) / 8 || (uint64_t)count > SIZE_MAX / item_size) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    return !g_prpl_in_fault;
}

static void pv_mem_release(int64_t bytes) {
    if (bytes <= 0)
        return;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    if (prpl_credit && prpl_reserve >= 0) {
        int64_t room = (int64_t)PRPL_TREE_PAGE_BYTES - prpl_reserve;
        int64_t keep = room > 0 ? (bytes <= room ? bytes : room) : 0;
        prpl_reserve += keep;
        if (bytes > keep)
            prpl_refund(bytes - keep);
    } else
        prpl_refund(bytes);
#else
    prpl_refund(bytes);
#endif
    g_prpl_live_bytes = (g_prpl_live_bytes > bytes) ? (g_prpl_live_bytes - bytes) : 0;
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev)
        b->used = (b->used > bytes) ? (b->used - bytes) : 0;
}
typedef enum { PRPL_PLAIN_TEXT, PRPL_JSON_SOURCE, PRPL_JSON_STRING } prpl_text_origin;
struct prpl_val {
    prpl_tag_t tag : 16;
    prpl_text_origin origin : 16;
    union {
        uint32_t array_rank;
        uint32_t text_bytes;
    };
    union {
        int64_t i;
        uint64_t u;
        const prpl_word *word;
        double f;
        bool b;
        const char *s;
        struct {
            const char *text;
            uint32_t id;
        } intern;
        prpl_vlist_t *list;
        prpl_vrec_t *rec;
        prpl_venum_t *en;
        prpl_verr_t *err;
        prpl_vstream_t *stream;
        prpl_qty_t qty;
        prpl_vring_t *ring;
        prpl_vboard_t *board;
        struct {
            prpl_closure_fn_t fn;
            prpl_vrec_t *env;
#ifdef PRPL_PACKAGE_COUNT
            size_t package;
#endif
        } cl;
    } as;
};
typedef struct {
    int64_t len, capacity;
    int64_t values[];
} prpl_int_buffer;
#ifndef PRPL_PACK_ENUM_DEFINED
#define PRPL_PACK_ENUM_DEFINED
enum {
    PRPL_WIDE,
    PRPL_PACK_I8,
    PRPL_PACK_U8,
    PRPL_PACK_I16,
    PRPL_PACK_U16,
    PRPL_PACK_I32,
    PRPL_PACK_U32,
    PRPL_PACK_F32
};
#endif
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
typedef atomic_bool prpl_shared_flag;
#else
typedef bool prpl_shared_flag;
#endif
struct prpl_vlist {
    prpl_marks *marks;
    double *numbers;
    float *singles;
    int8_t *signed_bytes;
    prpl_str_pool_t *str_pool;
    prpl_col_list_t *cols;
    bool matrix, wire_items, indexed;
    uint8_t packing;
    prpl_shared_flag shared;
    union {
        prpl_int_buffer *integers;
        void *packed;
    };
    prpl_val_t *items;
    union {
        uint32_t *set_slots;
        prpl_owner *buffer;
    };
    int64_t len, cap;
};
typedef struct {
    const char *key;
    prpl_val_t val;
} prpl_kv_t;
typedef struct {
    prpl_owner *buffer;
    prpl_shared_flag shared;
} prpl_map_index;
struct prpl_vrec {
    const char *wire_type;
    prpl_kv_t *entries;
    int64_t len, cap;
    prpl_map_index *map;
    prpl_shared_flag shared;
};
struct prpl_venum {
    const char *enum_name, *variant;
    prpl_vlist_t *fields;
};
struct prpl_verr {
    const char *kind, *msg, *path;
    prpl_vrec_t *fields;
};
