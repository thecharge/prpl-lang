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
    prpl_arena_mark_t m = {NULL, prpl_slab_offset, g_prpl_live_bytes, prpl_owners,
                           prpl_owned_bytes};
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    if (mark.used <= prpl_slab_offset) {
        prpl_slab_offset = mark.used;
    }
    g_prpl_arena_resets++;
}

static void prpl_rt_cleanup(void) {}
static void prpl_rt_thread_cleanup(void) {}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_charge_raw(n);
    size_t need = n > 0 ? n : 1u;
    void *p = malloc(need);
    if (!p) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return NULL;
    }
    return p;
}

static void *prpl_rt_alloc(size_t n) {
    size_t need = n > 0 ? n : 1u;
    void *p = prpl_rt_alloc_raw(need);
    if (p)
        memset(p, 0, need);
    if (!p) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return NULL;
    }
    return p;
}
#else
#if !defined(PRPL_MEM_ENGINE_SLAB) && !defined(PRPL_MEM_ENGINE_HEAP) &&                            \
    !defined(PRPL_MEM_ENGINE_TREE)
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

#if defined(PRPL_MEM_ENGINE_SLAB)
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
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_slab_buf + mark.used, g_prpl_slab_used - mark.used);
        }
        ASAN_POISON_MEMORY_REGION(g_prpl_slab_buf + mark.used, g_prpl_slab_used - mark.used);
        g_prpl_slab_used = mark.used;
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_slab_buf) {
        if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
            g_prpl_cleanup_registered = true;
            atexit(prpl_rt_cleanup);
        }
        size_t cap = PRPL_SLAB_BYTES;
        if (n + 64u > cap)
            cap = n + 65536u;
        g_prpl_slab_buf = (uint8_t *)malloc(cap);
        if (!g_prpl_slab_buf) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_SLAB_OUT_OF_MEMORY, 0);
            return NULL;
        }
        g_prpl_slab_cap = cap;
        g_prpl_slab_used = 0;
    }
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    if (need > g_prpl_slab_cap - g_prpl_slab_used) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_SLAB_CAPACITY_EXCEEDED, 0);
        return NULL;
    }
    void *ptr = g_prpl_slab_buf + g_prpl_slab_used;
    g_prpl_slab_used += need;
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr)
        memset(ptr, 0, need);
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
        if (g_prpl_spill_forbid && node->bytes > 0u) {
            prpl_volatile_zero_rt(node->data, node->bytes);
        }
        free(node);
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    prpl_heap_node_t *node = (prpl_heap_node_t *)malloc(sizeof(prpl_heap_node_t) + need);
    if (!node) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return NULL;
    }
    node->bytes = need;
    node->next = g_prpl_heap_head;
    g_prpl_heap_head = node;
    return node->data;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr)
        memset(ptr, 0, need);
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}

#else
/* ===== Memory Engine: Hierarchical Scoped Tree Arena (default) ===== */
typedef struct prpl_tree_pg {
    struct prpl_tree_pg *next;
    size_t cap;
    size_t used;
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
    void *block = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (block == MAP_FAILED)
        return NULL;
    prpl_tree_pg_t *page = block;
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
        prpl_rt_free_page(cur);
        cur = next;
    }
    prpl_release_spares();
}

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m;
    m.owned = prpl_owned_bytes;
    m.owners = prpl_owners;
    m.live = g_prpl_live_bytes;
    m.page = g_prpl_tree_head;
    m.used = g_prpl_tree_head ? g_prpl_tree_head->used : 0u;
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    prpl_owner_unwind(mark.owners);
    if (!prpl_detached_cleanup)
        pv_mem_release((g_prpl_live_bytes - prpl_owned_bytes) - (mark.live - mark.owned));
    while (g_prpl_tree_head && g_prpl_tree_head != mark.page) {
        prpl_tree_pg_t *pg = g_prpl_tree_head;
        g_prpl_tree_head = pg->next;
        if (pg->cap <= 2u * PRPL_TREE_PAGE_BYTES && g_prpl_tree_cache_len < prpl_spare_pages) {
            if (g_prpl_spill_forbid && pg->used > 0u)
                prpl_volatile_zero_rt(pg->data, pg->used);
            ASAN_POISON_MEMORY_REGION(pg->data, pg->used);
            pg->used = 0u;
            pg->next = g_prpl_tree_cache;
            g_prpl_tree_cache = pg;
            g_prpl_tree_cache_len++;
        } else {
            prpl_rt_free_page(pg);
        }
    }
    if (g_prpl_tree_head && g_prpl_tree_head == mark.page && g_prpl_tree_head->used > mark.used) {
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_tree_head->data + mark.used,
                                  g_prpl_tree_head->used - mark.used);
        }
        ASAN_POISON_MEMORY_REGION(g_prpl_tree_head->data + mark.used,
                                  g_prpl_tree_head->used - mark.used);
        g_prpl_tree_head->used = mark.used;
    }
    g_prpl_arena_resets++;
}

// Group medium buffers into one reusable class. Larger buffers leave the arena on rewind.
static size_t prpl_page_capacity(size_t need) {
    if (need <= PRPL_TREE_PAGE_BYTES)
        return PRPL_TREE_PAGE_BYTES;
    if (need <= 2u * PRPL_TREE_PAGE_BYTES)
        return 2u * PRPL_TREE_PAGE_BYTES;
    return need;
}

static prpl_tree_pg_t *prpl_take_spare(size_t cap) {
    prpl_tree_pg_t **link = &g_prpl_tree_cache;
    while (*link && (*link)->cap != cap)
        link = &(*link)->next;
    if (!*link)
        return NULL;
    prpl_tree_pg_t *page = *link;
    *link = page->next;
    --g_prpl_tree_cache_len;
    return page;
}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_charge_raw(n);
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    size_t raw = n > 0 ? n : 1u;
    if (raw > SIZE_MAX - 16u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return NULL;
    }
    size_t need = (raw + 15u) & ~(size_t)15u;
    if (!g_prpl_tree_head || need > g_prpl_tree_head->cap - g_prpl_tree_head->used) {
        size_t cap = prpl_page_capacity(need);
        prpl_tree_pg_t *pg = prpl_take_spare(cap);
        if (!pg) {
            if (cap > SIZE_MAX - sizeof(prpl_tree_pg_t)) {
                prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
                return NULL;
            }
            pg = prpl_tree_new_page(cap);
            if (!pg) {
                prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
                return NULL;
            }
            pg->cap = cap;
            pg->used = 0u;
        }
        pg->next = g_prpl_tree_head;
        g_prpl_tree_head = pg;
    }
    void *ptr = g_prpl_tree_head->data + g_prpl_tree_head->used;
    g_prpl_tree_head->used += need;
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr)
        memset(ptr, 0, need);
    ASAN_UNPOISON_MEMORY_REGION(ptr, need);
    return ptr;
}
#endif
#endif

static bool pv_charge_list_allocation(int64_t count, size_t item_size);

static inline prpl_uvec_i64_t prpl_uvec_i64_fill(int64_t n, int64_t val) {
    prpl_uvec_i64_t v;
    v.len = n > 0 ? n : 0;
    if (!pv_charge_list_allocation(v.len, sizeof(int64_t)))
        return (prpl_uvec_i64_t){0};
    v.data = v.len > 0 ? (int64_t *)prpl_rt_alloc_raw((size_t)v.len * sizeof(int64_t)) : NULL;
    if (v.data) {
        if (val == 0) {
            memset(v.data, 0, (size_t)v.len * sizeof(int64_t));
        } else {
            for (int64_t i = 0; i < v.len; ++i)
                v.data[i] = val;
        }
    }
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
    int8_t m;
    int8_t s;
    int8_t kg;
    int8_t a;
    int8_t rad;
} prpl_qty_t;
typedef prpl_val_t (*prpl_closure_fn_t)(prpl_vrec_t *env, int argc, const prpl_val_t *argv);
typedef bool (*prpl_step_val_fn_t)(void *frame, prpl_val_t *out);

typedef struct prpl_unwind_frame {
    uint64_t defer_mask;
    jmp_buf jb;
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

static PRPL_TLS prpl_unwind_frame_t *g_prpl_unwind = NULL;
static PRPL_TLS prpl_mem_budget_t *g_prpl_mem = NULL;
static PRPL_TLS int64_t g_prpl_global_budget = -1;

static PRPL_TLS int64_t g_prpl_allocated_bytes = 0;
static PRPL_TLS bool g_prpl_in_fault = false;
static PRPL_TLS const char *g_prpl_fault_code = NULL;
static PRPL_TLS char g_prpl_fault_msg[256];
static PRPL_TLS int g_prpl_fault_line = 0;

static void prpl_unwind_raise(const char *code, const char *msg, int line) {
    if (g_prpl_unwind) {
        g_prpl_in_fault = true;
        g_prpl_fault_code = code;
        snprintf(g_prpl_fault_msg, sizeof(g_prpl_fault_msg), "%s", msg ? msg : "");
        g_prpl_fault_line = line;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
        longjmp(g_prpl_unwind->jb, 1);
#else
        return;
#endif
    }
    fprintf(stderr, PRPL_MSG_FAULT_LINE, code, msg ? msg : "", line);
    exit(2);
}

static void prpl_rethrow_fault(void) {
    if (!g_prpl_in_fault)
        return;
    if (g_prpl_unwind) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
        longjmp(g_prpl_unwind->jb, 1);
#else
        return;
#endif
    }
    fprintf(stderr, PRPL_MSG_FAULT_LINE, g_prpl_fault_code ? g_prpl_fault_code : "F001",
            g_prpl_fault_msg, g_prpl_fault_line);
    exit(2);
}

static void pv_init_global_budget(void) {
    const char *env = getenv(PRPL_ENV_MEM_BUDGET);
    if (env && env[0]) {
        g_prpl_global_budget = strtoll(env, NULL, 10);
    }
}

static void pv_mem_account(int64_t bytes) {
    if (bytes <= 0)
        return;
    if (bytes > INT64_MAX - g_prpl_live_bytes) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return;
    }
    if (bytes > INT64_MAX - g_prpl_allocated_bytes)
        g_prpl_allocated_bytes = INT64_MAX;
    else
        g_prpl_allocated_bytes += bytes;
    if (!g_prpl_mem) {
        if (g_prpl_global_budget >= 0 && bytes > g_prpl_global_budget - g_prpl_live_bytes) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_MEMORY_BUDGET_EXCEEDED_OUTSIDE_MEM_LIMIT, 0);
            return;
        }
        prpl_claim(bytes);
        g_prpl_live_bytes += bytes;
        return;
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
            g_prpl_fault_line = 0;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
            if (g_prpl_unwind)
                longjmp(g_prpl_unwind->jb, 2);
            longjmp(b->jb, 2);
#else
            return;
#endif
        }
    }
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        if (b == g_prpl_mem)
            prpl_claim(bytes);
        b->used += bytes;
    }
    g_prpl_live_bytes += bytes;
}

static bool pv_charge_list_allocation(int64_t count, size_t item_size) {
    if (count > (INT64_MAX - 16) / 8 || (uint64_t)count > SIZE_MAX / item_size) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return false;
    }
    return !g_prpl_in_fault;
}

static void pv_mem_release(int64_t bytes) {
    if (bytes <= 0)
        return;
    prpl_refund(bytes);
    g_prpl_live_bytes = (g_prpl_live_bytes > bytes) ? (g_prpl_live_bytes - bytes) : 0;
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        b->used = (b->used > bytes) ? (b->used - bytes) : 0;
    }
}

struct prpl_val {
    prpl_tag_t tag;
    union {
        int64_t i;
        uint64_t u;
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
        } cl;
    } as;
};

typedef struct {
    int64_t len;
    int64_t capacity;
    int64_t values[];
} prpl_int_buffer;

struct prpl_vlist {
    prpl_marks *marks;
    double *numbers;
    float *singles;
    int8_t *signed_bytes;
    bool matrix;
    bool wire_items;
    prpl_int_buffer *integers;
    prpl_val_t *items;
    int64_t len;
    int64_t cap;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    atomic_bool shared;
#else
    bool shared;
#endif
};

typedef struct {
    const char *key;
    prpl_val_t val;
} prpl_kv_t;

struct prpl_vrec {
    const char *wire_type;
    prpl_kv_t *entries;
    int64_t len;
    int64_t cap;
};

struct prpl_venum {
    const char *enum_name;
    const char *variant;
    prpl_vlist_t *fields;
};

struct prpl_verr {
    const char *kind;
    const char *msg;
    const char *path;
    prpl_vrec_t *fields;
};
