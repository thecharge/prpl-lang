/* ===== PRPL Pure-MIT ISO C11 Value Runtime (ASan/LSan/UBSan/TSan Clean) ===== */
#define PRPL_VAL_RUNTIME_DEFINED 1
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <setjmp.h>
#define PRPL_TLS _Thread_local
#else
typedef int jmp_buf[1];
#define setjmp(jb) ((void)(jb), 0)
#define longjmp(jb, v) ((void)(jb), (void)(v))
#define PRPL_TLS
#endif
#include <stddef.h>
#include <stdarg.h>

#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/prctl.h>
#endif

#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <immintrin.h>
#elif (defined(__SSE2__) || defined(_M_X64) || defined(_M_AMD64)) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <emmintrin.h>
#elif defined(__ARM_NEON) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <arm_neon.h>
#endif

static inline const uint8_t *prpl_memchr_simd(const uint8_t *hay, size_t len, uint8_t needle) {
    size_t i = 0u;
#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m256i vn = _mm256_set1_epi8((char)needle);
    while (i + 32u <= len) {
        __m256i chunk = _mm256_loadu_si256((const __m256i *)(hay + i));
        uint32_t mask = (uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 32u;
    }
#elif defined(__SSE2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m128i vn = _mm_set1_epi8((char)needle);
    while (i + 16u <= len) {
        __m128i chunk = _mm_loadu_si128((const __m128i *)(hay + i));
        uint32_t mask = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 16u;
    }
#endif
    for (; i < len; ++i) {
        if (hay[i] == needle) return hay + i;
    }
    return NULL;
}

static inline const uint8_t *prpl_memmem_simd(const uint8_t *hay, size_t hlen,
                                              const uint8_t *ned, size_t nlen) {
    if (nlen == 0u) return hay;
    if (nlen > hlen) return NULL;
    if (nlen == 1u) return prpl_memchr_simd(hay, hlen, ned[0]);
    uint8_t first = ned[0];
    uint8_t last = ned[nlen - 1u];
    size_t limit = hlen - nlen + 1u;
    size_t pos = 0u;
    while (pos < limit) {
        const uint8_t *hit = prpl_memchr_simd(hay + pos, limit - pos, first);
        if (!hit) return NULL;
        size_t idx = (size_t)(hit - hay);
        if (hay[idx + nlen - 1u] == last &&
            (nlen <= 2u || memcmp(hay + idx + 1u, ned + 1u, nlen - 2u) == 0)) {
            return hay + idx;
        }
        pos = idx + 1u;
    }
    return NULL;
}

static void prpl_volatile_zero_rt(void *p, size_t n) {
    size_t i = 0;
    if (((uintptr_t)p & 7u) == 0u) {
        volatile uint64_t *vp64 = (volatile uint64_t *)p;
        size_t words = n >> 3;
        for (size_t w = 0; w < words; ++w) vp64[w] = 0u;
        i = words << 3;
    }
    volatile uint8_t *vp = (volatile uint8_t *)p;
    for (; i < n; ++i) {
        vp[i] = 0u;
    }
}

#ifdef PRPL_EMBEDDED_NO_STD
typedef struct {
    void *page;
    size_t used;
} prpl_arena_mark_t;

static uint64_t g_prpl_arena_resets = 0;

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m = { NULL, prpl_slab_offset };
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    if (mark.used <= prpl_slab_offset) {
        prpl_slab_offset = mark.used;
    }
    g_prpl_arena_resets++;
}

static void prpl_rt_cleanup(void) {}
static void prpl_rt_thread_cleanup(void) {}

static void *prpl_rt_alloc_raw(size_t n) {
    size_t need = n > 0 ? n : 1u;
    void *p = malloc(need);
    if (!p) {
        prpl_fault("F008", "out of memory", 0);
        return NULL;
    }
    return p;
}

static void *prpl_rt_alloc(size_t n) {
    size_t need = n > 0 ? n : 1u;
    void *p = calloc(1, need);
    if (!p) {
        prpl_fault("F008", "out of memory", 0);
        return NULL;
    }
    return p;
}
#else
#if !defined(PRPL_MEM_ENGINE_SLAB) && !defined(PRPL_MEM_ENGINE_HEAP) && !defined(PRPL_MEM_ENGINE_TREE)
#define PRPL_MEM_ENGINE_TREE 1
#endif

static PRPL_TLS bool g_prpl_cleanup_registered = false;
static PRPL_TLS bool g_prpl_is_worker_thread = false;
static PRPL_TLS bool g_prpl_spill_forbid = false;
static PRPL_TLS bool g_prpl_spill_init = false;
static PRPL_TLS uint64_t g_prpl_arena_resets = 0;

static void prpl_rt_init_spill_policy(void) {
    if (g_prpl_spill_init) return;
    g_prpl_spill_init = true;
#ifdef PRPL_SPILL_FORBID
    g_prpl_spill_forbid = true;
#else
    const char *sp = getenv("PRPL_SPILL_POLICY");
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

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
typedef struct prpl_fs_node {
    FILE *fp;
    bool is_stdin;
    char *buf1;
    char *buf2;
    struct prpl_fs_node *next;
} prpl_fs_node_t;

static prpl_fs_node_t *g_prpl_fs_nodes = NULL;

static void prpl_fs_node_close(prpl_fs_node_t *node) {
    if (!node) return;
    if (node->fp) {
        if (!node->is_stdin) fclose(node->fp);
        node->fp = NULL;
    }
    if (node->buf1) { free(node->buf1); node->buf1 = NULL; }
    if (node->buf2) { free(node->buf2); node->buf2 = NULL; }
}

static void prpl_fs_cleanup_all(void) {
    prpl_fs_node_t *cur = g_prpl_fs_nodes;
    g_prpl_fs_nodes = NULL;
    while (cur) {
        prpl_fs_node_t *nxt = cur->next;
        prpl_fs_node_close(cur);
        free(cur);
        cur = nxt;
    }
}
#endif

#if defined(PRPL_MEM_ENGINE_SLAB)
/* ===== Memory Engine: Contiguous Fixed-Block Bump Slab (zero malloc in hot path) ===== */
#ifndef PRPL_SLAB_BYTES
#define PRPL_SLAB_BYTES (8u * 1024u * 1024u)
#endif
typedef struct {
    void *page;
    size_t used;
} prpl_arena_mark_t;

static PRPL_TLS uint8_t *g_prpl_slab_buf = NULL;
static PRPL_TLS size_t g_prpl_slab_cap = 0;
static PRPL_TLS size_t g_prpl_slab_used = 0;

static void prpl_rt_thread_cleanup(void) {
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

static void prpl_rt_cleanup(void) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_fs_cleanup_all();
#endif
    prpl_rt_thread_cleanup();
}

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m = { NULL, g_prpl_slab_used };
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    if (g_prpl_slab_buf && mark.used < g_prpl_slab_used) {
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_slab_buf + mark.used, g_prpl_slab_used - mark.used);
        }
        g_prpl_slab_used = mark.used;
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_rt_init_spill_policy();
    if (!g_prpl_slab_buf) {
        if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
            g_prpl_cleanup_registered = true;
            atexit(prpl_rt_cleanup);
        }
        size_t cap = PRPL_SLAB_BYTES;
        if (n + 64u > cap) cap = n + 65536u;
        g_prpl_slab_buf = (uint8_t *)malloc(cap);
        if (!g_prpl_slab_buf) { prpl_fault("F008", "slab out of memory", 0); return NULL; }
        g_prpl_slab_cap = cap;
        g_prpl_slab_used = 0;
    }
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    if (need > g_prpl_slab_cap - g_prpl_slab_used) {
        prpl_fault("F008", "slab capacity exceeded", 0);
        return NULL;
    }
    void *ptr = g_prpl_slab_buf + g_prpl_slab_used;
    g_prpl_slab_used += need;
    return ptr;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr) memset(ptr, 0, need);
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
} prpl_arena_mark_t;

static PRPL_TLS prpl_heap_node_t *g_prpl_heap_head = NULL;

static void prpl_rt_thread_cleanup(void) {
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

static void prpl_rt_cleanup(void) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_fs_cleanup_all();
#endif
    prpl_rt_thread_cleanup();
}

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m = { g_prpl_heap_head, 0u };
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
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
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    prpl_heap_node_t *node = (prpl_heap_node_t *)malloc(sizeof(prpl_heap_node_t) + need);
    if (!node) { prpl_fault("F008", "out of memory", 0); return NULL; }
    node->bytes = need;
    node->next = g_prpl_heap_head;
    g_prpl_heap_head = node;
    return node->data;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr) memset(ptr, 0, need);
    return ptr;
}

#else
/* ===== Memory Engine: Hierarchical Scoped Tree Arena (default) ===== */
#define PRPL_TREE_PAGE_BYTES 65536u
typedef struct prpl_tree_pg {
    struct prpl_tree_pg *next;
    size_t cap;
    size_t used;
    _Alignas(16) uint8_t data[1];
} prpl_tree_pg_t;

typedef struct {
    prpl_tree_pg_t *page;
    size_t used;
} prpl_arena_mark_t;

static PRPL_TLS prpl_tree_pg_t *g_prpl_tree_head = NULL;
static PRPL_TLS prpl_tree_pg_t *g_prpl_tree_cache = NULL;
static PRPL_TLS size_t g_prpl_tree_cache_len = 0;

static void prpl_rt_free_page(prpl_tree_pg_t *pg) {
    if (!pg) return;
    if (g_prpl_spill_forbid && pg->used > 0u) {
        prpl_volatile_zero_rt(pg->data, pg->used);
    }
    free(pg);
}

static void prpl_rt_thread_cleanup(void) {
    prpl_tree_pg_t *cur = g_prpl_tree_head;
    g_prpl_tree_head = NULL;
    while (cur) {
        prpl_tree_pg_t *next = cur->next;
        prpl_rt_free_page(cur);
        cur = next;
    }
    cur = g_prpl_tree_cache;
    g_prpl_tree_cache = NULL;
    g_prpl_tree_cache_len = 0;
    while (cur) {
        prpl_tree_pg_t *next = cur->next;
        prpl_rt_free_page(cur);
        cur = next;
    }
}

static void prpl_rt_cleanup(void) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_fs_cleanup_all();
#endif
    prpl_rt_thread_cleanup();
}

static prpl_arena_mark_t prpl_arena_save(void) {
    prpl_arena_mark_t m;
    m.page = g_prpl_tree_head;
    m.used = g_prpl_tree_head ? g_prpl_tree_head->used : 0u;
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    while (g_prpl_tree_head && g_prpl_tree_head != mark.page) {
        prpl_tree_pg_t *pg = g_prpl_tree_head;
        g_prpl_tree_head = pg->next;
        if (g_prpl_spill_forbid && pg->used > 0u) {
            prpl_volatile_zero_rt(pg->data, pg->used);
        }
        if (pg->cap == PRPL_TREE_PAGE_BYTES && g_prpl_tree_cache_len < 2u) {
            pg->used = 0u;
            pg->next = g_prpl_tree_cache;
            g_prpl_tree_cache = pg;
            g_prpl_tree_cache_len++;
        } else {
            free(pg);
        }
    }
    if (g_prpl_tree_head && g_prpl_tree_head == mark.page && g_prpl_tree_head->used > mark.used) {
        if (g_prpl_spill_forbid) {
            prpl_volatile_zero_rt(g_prpl_tree_head->data + mark.used,
                                  g_prpl_tree_head->used - mark.used);
        }
        g_prpl_tree_head->used = mark.used;
    }
    g_prpl_arena_resets++;
}

static void *prpl_rt_alloc_raw(size_t n) {
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered && !g_prpl_is_worker_thread) {
        g_prpl_cleanup_registered = true;
        atexit(prpl_rt_cleanup);
    }
    size_t raw = n > 0 ? n : 1u;
    if (raw > SIZE_MAX - 16u) {
        prpl_fault("F008", "allocation size overflow", 0);
        return NULL;
    }
    size_t need = (raw + 15u) & ~(size_t)15u;
    if (!g_prpl_tree_head || need > g_prpl_tree_head->cap - g_prpl_tree_head->used) {
        prpl_tree_pg_t *pg = NULL;
        if (need <= PRPL_TREE_PAGE_BYTES && g_prpl_tree_cache) {
            pg = g_prpl_tree_cache;
            g_prpl_tree_cache = pg->next;
            g_prpl_tree_cache_len--;
            pg->used = 0u;
        } else {
            size_t cap = need > PRPL_TREE_PAGE_BYTES ? need : PRPL_TREE_PAGE_BYTES;
            if (cap > SIZE_MAX - sizeof(prpl_tree_pg_t)) {
                prpl_fault("F008", "out of memory", 0);
                return NULL;
            }
            pg = (prpl_tree_pg_t *)malloc(sizeof(prpl_tree_pg_t) + cap);
            if (!pg) {
                prpl_fault("F008", "out of memory", 0);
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
    return ptr;
}

static void *prpl_rt_alloc(size_t n) {
    size_t raw = n > 0 ? n : 1u;
    size_t need = (raw + 15u) & ~(size_t)15u;
    void *ptr = prpl_rt_alloc_raw(need);
    if (ptr) memset(ptr, 0, need);
    return ptr;
}
#endif
#endif

typedef struct {
    const char *ptr;
    int64_t len;
} prpl_utext_t;

typedef struct {
    int64_t *data;
    int64_t len;
} prpl_uvec_i64_t;

typedef struct {
    prpl_utext_t *data;
    int64_t len;
} prpl_uvec_text_t;

static inline prpl_utext_t prpl_utext_from_cstr(const char *s) {
    prpl_utext_t t;
    t.ptr = s ? s : "";
    t.len = (int64_t)strlen(t.ptr);
    return t;
}

static inline prpl_uvec_i64_t prpl_uvec_i64_fill(int64_t n, int64_t val) {
    prpl_uvec_i64_t v;
    v.len = n > 0 ? n : 0;
    v.data = v.len > 0 ? (int64_t *)prpl_rt_alloc_raw((size_t)v.len * sizeof(int64_t)) : NULL;
    if (v.data) {
        if (val == 0) {
            memset(v.data, 0, (size_t)v.len * sizeof(int64_t));
        } else {
            for (int64_t i = 0; i < v.len; ++i) v.data[i] = val;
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
    PV_FLOAT,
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
    PV_BOARD
} prpl_tag_t;

typedef struct prpl_val prpl_val_t;
typedef struct prpl_vlist prpl_vlist_t;
typedef struct prpl_vrec prpl_vrec_t;
typedef struct prpl_venum prpl_venum_t;
typedef struct prpl_verr prpl_verr_t;
typedef struct prpl_vstream prpl_vstream_t;
typedef struct prpl_vring prpl_vring_t;
typedef struct prpl_vboard prpl_vboard_t;
typedef struct { double val; int8_t m; int8_t s; int8_t kg; int8_t a; } prpl_qty_t;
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
static PRPL_TLS int64_t g_prpl_live_bytes = 0;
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
    fprintf(stderr, "%s: %s (line %d)\n", code, msg ? msg : "", line);
    exit(2);
}

static void prpl_rethrow_fault(void) {
    if (!g_prpl_in_fault) return;
    if (g_prpl_unwind) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
        longjmp(g_prpl_unwind->jb, 1);
#else
        return;
#endif
    }
    fprintf(stderr, "%s: %s (line %d)\n", g_prpl_fault_code ? g_prpl_fault_code : "F001", g_prpl_fault_msg, g_prpl_fault_line);
    exit(2);
}

static void pv_init_global_budget(void) {
    const char *env = getenv("PRPL_MEM_BUDGET");
    if (env && env[0]) {
        g_prpl_global_budget = strtoll(env, NULL, 10);
    }
}

static void pv_mem_account(int64_t bytes) {
    if (bytes <= 0) return;
    if (!g_prpl_mem) {
        if (g_prpl_global_budget >= 0 && g_prpl_live_bytes + bytes > g_prpl_global_budget) {
            prpl_fault("F008", "memory budget exceeded outside mem.limit", 0);
        }
        g_prpl_live_bytes += bytes;
        return;
    }
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        if (b->used + bytes > b->limit) {
            if (!b->tripped) {
                b->needed = bytes;
                b->tripped = true;
            }
            g_prpl_in_fault = true;
            g_prpl_fault_code = "MEM_FULL";
            snprintf(g_prpl_fault_msg, sizeof(g_prpl_fault_msg), "memory is full");
            g_prpl_fault_line = 0;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
            if (g_prpl_unwind) longjmp(g_prpl_unwind->jb, 2);
            longjmp(b->jb, 2);
#else
            return;
#endif
        }
    }
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        b->used += bytes;
    }
    g_prpl_live_bytes += bytes;
}

static void pv_mem_release(int64_t bytes) {
    if (bytes <= 0) return;
    g_prpl_live_bytes = (g_prpl_live_bytes > bytes) ? (g_prpl_live_bytes - bytes) : 0;
    for (prpl_mem_budget_t *b = g_prpl_mem; b != NULL; b = b->prev) {
        b->used = (b->used > bytes) ? (b->used - bytes) : 0;
    }
}

struct prpl_val {
    prpl_tag_t tag;
    union {
        int64_t i;
        double f;
        bool b;
        const char *s;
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

struct prpl_vlist {
    prpl_val_t *items;
    int64_t len;
    int64_t cap;
};

typedef struct {
    const char *key;
    prpl_val_t val;
} prpl_kv_t;

struct prpl_vrec {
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

static prpl_val_t pv_null(void) { prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_NULL; return v; }
static prpl_val_t pv_int(int64_t x) { prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_INT; v.as.i = x; return v; }
static prpl_val_t pv_float(double x) { prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_FLOAT; v.as.f = x; return v; }
static prpl_val_t pv_bool(bool x) { prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_BOOL; v.as.b = x; return v; }
static prpl_val_t pv_text(const char *s) { prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_TEXT; v.as.s = s ? s : ""; return v; }
static prpl_val_t pv_qty(double x, int8_t m, int8_t s, int8_t kg, int8_t a) {
    prpl_val_t v; memset(&v, 0, sizeof(v));
    if (m == 0 && s == 0 && kg == 0 && a == 0) { v.tag = PV_FLOAT; v.as.f = x; return v; }
    v.tag = PV_QTY; v.as.qty.val = x; v.as.qty.m = m; v.as.qty.s = s; v.as.qty.kg = kg; v.as.qty.a = a;
    return v;
}
static prpl_val_t pv_fn(prpl_closure_fn_t fn, prpl_vrec_t *env) {
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_FN; v.as.cl.fn = fn; v.as.cl.env = env; return v;
}
static prpl_val_t pv_err_path(const char *kind, const char *msg, const char *path) {
    prpl_verr_t *e = (prpl_verr_t *)prpl_rt_alloc(sizeof(prpl_verr_t));
    e->kind = kind ? kind : "Error";
    e->msg = msg ? prpl_rt_strdup(msg) : "";
    e->path = path ? prpl_rt_strdup(path) : "";
    e->fields = NULL;
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_ERR; v.as.err = e; return v;
}
static prpl_val_t pv_err(const char *kind, const char *msg) {
    return pv_err_path(kind, msg, "");
}

static prpl_vlist_t *pv_list_alloc(int64_t cap) {
    prpl_vlist_t *l = (prpl_vlist_t *)prpl_rt_alloc(sizeof(prpl_vlist_t));
    if (cap > 0) {
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_val_t))) {
            prpl_fault("F008", "list capacity overflow", 0);
            return l;
        }
        l->items = (prpl_val_t *)prpl_rt_alloc((size_t)cap * sizeof(prpl_val_t));
        l->cap = cap;
    }
    return l;
}

static prpl_val_t pv_list_new(void) {
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_LIST; v.as.list = pv_list_alloc(4); return v;
}

static void pv_list_push_mut(prpl_vlist_t *l, prpl_val_t item) {
    if (l->len >= l->cap) {
        if (l->cap > INT64_MAX / 2) { prpl_fault("F008", "list capacity overflow", 0); return; }
        int64_t ncap = l->cap == 0 ? 4 : l->cap * 2;
        if ((uint64_t)ncap > (uint64_t)(SIZE_MAX / sizeof(prpl_val_t))) {
            prpl_fault("F008", "list capacity overflow", 0);
            return;
        }
        prpl_val_t *ni = (prpl_val_t *)prpl_rt_alloc((size_t)ncap * sizeof(prpl_val_t));
        if (l->len > 0) memcpy(ni, l->items, (size_t)l->len * sizeof(prpl_val_t));
        l->items = ni;
        l->cap = ncap;
    }
    l->items[l->len++] = item;
}

static void pv_list_spread_mut(prpl_vlist_t *l, prpl_val_t src) {
    if (src.tag == PV_LIST && src.as.list) {
        for (int64_t i = 0; i < src.as.list->len; ++i) pv_list_push_mut(l, src.as.list->items[i]);
    }
}

static prpl_vrec_t *pv_rec_alloc(int64_t cap) {
    prpl_vrec_t *r = (prpl_vrec_t *)prpl_rt_alloc(sizeof(prpl_vrec_t));
    if (cap > 0) {
        if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_kv_t))) {
            prpl_fault("F008", "record capacity overflow", 0);
            return r;
        }
        r->entries = (prpl_kv_t *)prpl_rt_alloc((size_t)cap * sizeof(prpl_kv_t));
        r->cap = cap;
    }
    return r;
}

static prpl_val_t pv_rec_new(void) {
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_REC; v.as.rec = pv_rec_alloc(4); return v;
}

static void pv_rec_set_mut(prpl_vrec_t *r, const char *key, prpl_val_t val) {
    for (int64_t i = 0; i < r->len; ++i) {
        if (strcmp(r->entries[i].key, key) == 0) {
            r->entries[i].val = val;
            return;
        }
    }
    if (r->len >= r->cap) {
        if (r->cap > INT64_MAX / 2) { prpl_fault("F008", "record capacity overflow", 0); return; }
        int64_t ncap = r->cap == 0 ? 4 : r->cap * 2;
        if ((uint64_t)ncap > (uint64_t)(SIZE_MAX / sizeof(prpl_kv_t))) {
            prpl_fault("F008", "record capacity overflow", 0);
            return;
        }
        prpl_kv_t *ne = (prpl_kv_t *)prpl_rt_alloc((size_t)ncap * sizeof(prpl_kv_t));
        if (r->len > 0) memcpy(ne, r->entries, (size_t)r->len * sizeof(prpl_kv_t));
        r->entries = ne;
        r->cap = ncap;
    }
    r->entries[r->len].key = prpl_rt_strdup(key);
    r->entries[r->len].val = val;
    r->len++;
}

static void pv_rec_spread_mut(prpl_vrec_t *r, prpl_val_t src) {
    if (src.tag == PV_REC && src.as.rec) {
        for (int64_t i = 0; i < src.as.rec->len; ++i) {
            pv_rec_set_mut(r, src.as.rec->entries[i].key, src.as.rec->entries[i].val);
        }
    }
}

static prpl_val_t pv_clone(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list) {
        prpl_vlist_t *nl = pv_list_alloc(v.as.list->len > 0 ? v.as.list->len : 4);
        for (int64_t i = 0; i < v.as.list->len; ++i) pv_list_push_mut(nl, pv_clone(v.as.list->items[i]));
        prpl_val_t out; memset(&out, 0, sizeof(out)); out.tag = PV_LIST; out.as.list = nl; return out;
    }
    if (v.tag == PV_REC && v.as.rec) {
        prpl_vrec_t *nr = pv_rec_alloc(v.as.rec->len > 0 ? v.as.rec->len : 4);
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            pv_rec_set_mut(nr, v.as.rec->entries[i].key, pv_clone(v.as.rec->entries[i].val));
        }
        prpl_val_t out; memset(&out, 0, sizeof(out)); out.tag = PV_REC; out.as.rec = nr; return out;
    }
    return v;
}

static bool pv_truthy(prpl_val_t v) {
    switch (v.tag) {
        case PV_BOOL: return v.as.b;
        case PV_NULL: return false;
        case PV_INT: return v.as.i != 0;
        case PV_ERR: return false;
        default: return true;
    }
}

static bool pv_is_fail(prpl_val_t v) {
    if (v.tag == PV_NULL || v.tag == PV_ERR) return true;
    if (v.tag == PV_ENUM && v.as.en && v.as.en->enum_name) {
        size_t l = strlen(v.as.en->enum_name);
        if (l >= 5 && strcmp(v.as.en->enum_name + l - 5, "Error") == 0) return true;
    }
    return false;
}

static prpl_val_t pv_enum_new(const char *ename, const char *variant, int argc, const prpl_val_t *argv) {
    prpl_venum_t *en = (prpl_venum_t *)prpl_rt_alloc(sizeof(prpl_venum_t));
    en->enum_name = ename;
    en->variant = variant;
    en->fields = pv_list_alloc(argc > 0 ? argc : 1);
    for (int i = 0; i < argc; ++i) pv_list_push_mut(en->fields, argv[i]);
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_ENUM; v.as.en = en; return v;
}
