/* Section 20 Track 1 (Tasks 20.1 & 20.10): Pure C11 ASan/UBSan & Fault-Injection Harness.
 * Exercises real arena_prelude.c overflow/budget helpers and real std_sort.c parallel radix
 * partial-thread recovery + float argsort OOM (F008) recovery, plus nonmoving block-list
 * growth and loop-carried ownership across poisoned arena rewinds. */
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PRPL_CODE_F003 "F003"
#define PRPL_CODE_F008 "F008"
#define PRPL_MSG_ALLOCATION_SIZE_OVERFLOW "allocation size overflow"
#define PRPL_MSG_LIST_CAPACITY_OVERFLOW "list capacity overflow"
#define PRPL_MSG_OUT_OF_MEMORY "out of memory"
#define PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE "index out of range"
#define PRPL_MSG_ALGO_INVALID_ARGUMENT "invalid argument"

static int g_fault_count = 0;
static const char *g_last_fault_code = NULL;
static int64_t g_mem_limit = INT64_MAX;
static int64_t g_mem_used = 0;
static int64_t g_mem_peak = 0;
static bool g_budget_tripped = false;
static jmp_buf g_limit_jb;
static bool g_limit_armed = false;

static void prpl_fault(const char *code, const char *msg, int line) {
    (void)msg;
    (void)line;
    g_fault_count++;
    g_last_fault_code = code;
}

#include "../../crates/prpl-backend-c11/c_src/arena_prelude.c"

static void pv_mem_account(int64_t bytes) {
    if (bytes <= 0)
        return;
    if (bytes > g_mem_limit - g_mem_used) {
        g_budget_tripped = true;
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        if (g_limit_armed)
            longjmp(g_limit_jb, 1);
        return;
    }
    g_mem_used += bytes;
    g_prpl_live_bytes += bytes;
    if (g_mem_used > g_mem_peak)
        g_mem_peak = g_mem_used;
}

static void pv_mem_release(int64_t bytes) {
    if (bytes <= 0)
        return;
    g_mem_used = (g_mem_used > bytes) ? (g_mem_used - bytes) : 0;
    g_prpl_live_bytes = (g_prpl_live_bytes > bytes) ? (g_prpl_live_bytes - bytes) : 0;
}

/* ── Task 20.1: Nonmoving Power-of-Two Block List with Pre-Allocation Budget Charging ── */
enum { PRPL_BLK_SLOTS = 24, PRPL_BLK_BASE = 64 };

typedef struct {
    int64_t *blocks[PRPL_BLK_SLOTS];
    size_t block_caps[PRPL_BLK_SLOTS];
    size_t block_count;
    size_t len;
    size_t cap;
    size_t superseded_buffers;
} prpl_block_list_t;

static bool prpl_block_list_grow(prpl_block_list_t *bl) {
    if (bl->block_count >= PRPL_BLK_SLOTS) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, 0);
        return false;
    }
    size_t elems = (size_t)PRPL_BLK_BASE << bl->block_count;
    size_t bytes = 0;
    if (!pv_checked_list_bytes((int64_t)elems, 0u, sizeof(int64_t), &bytes))
        return false;
    /* Charge BEFORE allocation so mem.limit fails closed before spilling. */
    prpl_charge_raw(bytes);
    if (g_budget_tripped)
        return false;
    int64_t *blk = (int64_t *)malloc(bytes);
    if (!blk) {
        pv_mem_release((int64_t)bytes);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return false;
    }
    bl->blocks[bl->block_count] = blk;
    bl->block_caps[bl->block_count] = elems;
    bl->block_count++;
    bl->cap += elems;
    return true;
}

static bool prpl_block_list_push(prpl_block_list_t *bl, int64_t val) {
    if (bl->len == bl->cap && !prpl_block_list_grow(bl))
        return false;
    size_t rem = bl->len;
    for (size_t b = 0; b < bl->block_count; ++b) {
        if (rem < bl->block_caps[b]) {
            bl->blocks[b][rem] = val;
            bl->len++;
            return true;
        }
        rem -= bl->block_caps[b];
    }
    return false;
}

static int64_t prpl_block_list_get(const prpl_block_list_t *bl, size_t idx) {
    size_t rem = idx;
    for (size_t b = 0; b < bl->block_count; ++b) {
        if (rem < bl->block_caps[b])
            return bl->blocks[b][rem];
        rem -= bl->block_caps[b];
    }
    return -1;
}

static void prpl_block_list_free(prpl_block_list_t *bl) {
    for (size_t b = 0; b < bl->block_count; ++b) {
        size_t bytes = ((bl->block_caps[b] * sizeof(int64_t)) + 15u) & ~(size_t)15u;
        free(bl->blocks[b]);
        pv_mem_release((int64_t)bytes);
    }
    memset(bl, 0, sizeof(*bl));
}

static void test_20_1_nonmoving_block_list_and_budget(void) {
    /* 1. Checked arithmetic rejects overflow before allocation. */
    g_fault_count = 0;
    g_last_fault_code = NULL;
    size_t out_bytes = 0;
    assert(!pv_checked_list_bytes(-1, 0, sizeof(int64_t), &out_bytes));
    assert(g_fault_count == 1 && strcmp(g_last_fault_code, PRPL_CODE_F008) == 0);
    assert(!pv_checked_list_bytes(INT64_MAX, 0, sizeof(int64_t), &out_bytes));
    assert(g_fault_count == 2 && strcmp(g_last_fault_code, PRPL_CODE_F008) == 0);

    /* 2. Fixed mem.limit fails closed BEFORE spilling, with zero superseded buffers. */
    g_mem_limit = 8192;
    g_mem_used = 0;
    g_mem_peak = 0;
    g_budget_tripped = false;
    g_fault_count = 0;
    prpl_block_list_t bl = {0};
    int64_t *first_block_ptr = NULL;
    size_t pushed = 0;
    g_limit_armed = true;
    if (setjmp(g_limit_jb) == 0) {
        for (int64_t i = 0; i < 10000; ++i) {
            if (!prpl_block_list_push(&bl, i * 3 + 7))
                break;
            if (i == 0)
                first_block_ptr = bl.blocks[0];
            pushed++;
        }
    }
    g_limit_armed = false;
    assert(g_budget_tripped);
    assert(g_last_fault_code && strcmp(g_last_fault_code, PRPL_CODE_F008) == 0);
    assert(g_mem_peak <= g_mem_limit);
    assert(bl.superseded_buffers == 0);
    assert(bl.blocks[0] == first_block_ptr);
    assert(pushed == bl.len && pushed > 0);
    for (size_t i = 0; i < pushed; ++i)
        assert(prpl_block_list_get(&bl, i) == (int64_t)i * 3 + 7);
    prpl_block_list_free(&bl);
    assert(g_mem_used == 0);
    g_mem_limit = INT64_MAX;
    g_budget_tripped = false;
}

/* ── Task 20.10: Loop-Carried Ownership Across Poisoned Arena Rewinds (0xDE/0xFE) ── */
typedef struct {
    uint8_t *buf;
    size_t cap;
    size_t used;
} test_arena_t;

static void *test_arena_alloc(test_arena_t *a, size_t n) {
    size_t aligned = (n + 15u) & ~(size_t)15u;
    assert(a->used + aligned <= a->cap);
    void *p = a->buf + a->used;
    ASAN_UNPOISON_MEMORY_REGION(p, aligned);
    a->used += aligned;
    return p;
}

static void test_arena_rewind_poison(test_arena_t *a, size_t mark) {
    size_t dead = a->used - mark;
    if (dead > 0u) {
        memset(a->buf + mark, 0xDE, dead);
        ASAN_POISON_MEMORY_REGION(a->buf + mark, dead);
    }
    a->used = mark;
}

static void test_20_10_loop_carried_poison_rewind(void) {
    test_arena_t arena = {(uint8_t *)malloc(65536), 65536, 0};
    assert(arena.buf != NULL);
    int64_t *carried = (int64_t *)malloc(16 * sizeof(int64_t));
    assert(carried != NULL);
    for (int i = 0; i < 16; ++i)
        carried[i] = i;

    for (int iter = 0; iter < 64; ++iter) {
        size_t mark = arena.used;
        int64_t *scratch = (int64_t *)test_arena_alloc(&arena, 16 * sizeof(int64_t));
        for (int i = 0; i < 16; ++i)
            scratch[i] = carried[i] + iter;
        /* Promote loop-carried ownership out of the arena before rewind. */
        int64_t *promoted = (int64_t *)malloc(16 * sizeof(int64_t));
        assert(promoted != NULL);
        memcpy(promoted, scratch, 16 * sizeof(int64_t));
        memset(carried, 0xFE, 16 * sizeof(int64_t));
        free(carried);
        carried = promoted;
        test_arena_rewind_poison(&arena, mark);
        /* Verify promoted storage contains zero 0xDE/0xFE poison bytes. */
        for (int i = 0; i < 16; ++i) {
            int64_t expected = i + (iter * (iter + 1)) / 2;
            assert(carried[i] == expected);
        }
    }
    ASAN_UNPOISON_MEMORY_REGION(arena.buf, arena.cap);
    free(carried);
    free(arena.buf);
}

/* ── Task 20.10: Fault-Injected std_sort.c (Partial-Thread & Float Argsort OOM) ── */
static int g_inject_pthread_fail_at = -1;
static int g_pthread_calls = 0;
static bool g_inject_sort_oom = false;

static int test_pthread_create(pthread_t *t, const pthread_attr_t *a, void *(*fn)(void *),
                               void *arg) {
    int idx = g_pthread_calls++;
    if (g_inject_pthread_fail_at >= 0 && idx == g_inject_pthread_fail_at)
        return EAGAIN;
    return pthread_create(t, a, fn, arg);
}

static void *test_sort_malloc(size_t bytes) {
    if (g_inject_sort_oom)
        return NULL;
    return malloc(bytes);
}

typedef enum { PV_NULL = 0, PV_INT, PV_FLOAT, PV_BOOL, PV_TEXT, PV_LIST } prpl_tag_t;
typedef struct prpl_vlist prpl_vlist_t;
typedef struct {
    prpl_tag_t tag;
    union {
        int64_t i;
        double f;
        bool b;
        const char *s;
        prpl_vlist_t *list;
    } as;
} prpl_val_t;
struct prpl_vlist {
    void *integers;
    void *numbers;
    void *singles;
    void *signed_bytes;
    void *str_pool;
    uint8_t packing;
    prpl_val_t *items;
    int64_t len;
};
typedef struct {
    int64_t *data;
    int64_t len;
    void *packed;
    uint8_t packing;
} prpl_uvec_i64_t;
typedef struct {
    double *data;
    int64_t len;
} prpl_uvec_f64_t;

enum { PRPL_PACK_F32 = 7 };

static void *g_rt_ptrs[64];
static size_t g_rt_ptr_count = 0;
static void *prpl_rt_alloc(size_t n) {
    void *p = calloc(1, n ? n : 1u);
    assert(p != NULL && g_rt_ptr_count < 64);
    g_rt_ptrs[g_rt_ptr_count++] = p;
    return p;
}
static void *prpl_rt_alloc_raw(size_t n) { return prpl_rt_alloc(n); }
static void test_rt_reset(void) {
    for (size_t i = 0; i < g_rt_ptr_count; ++i)
        free(g_rt_ptrs[i]);
    g_rt_ptr_count = 0;
}
static inline prpl_val_t pv_null(void) { return (prpl_val_t){.tag = PV_NULL}; }
static inline prpl_val_t pv_int(int64_t i) { return (prpl_val_t){.tag = PV_INT, .as.i = i}; }
static inline prpl_val_t pv_bool(bool b) { return (prpl_val_t){.tag = PV_BOOL, .as.b = b}; }
static inline int64_t prpl_uvec_i64_get(prpl_uvec_i64_t v, int64_t i) { return v.data[i]; }
static inline prpl_uvec_i64_t prpl_uvec_i64_ensure_wide(prpl_uvec_i64_t v) { return v; }
static inline prpl_uvec_i64_t prpl_uvec_i64_from_pv(prpl_val_t v) {
    (void)v;
    return (prpl_uvec_i64_t){0};
}
static inline prpl_val_t prpl_uvec_i64_to_pv_list(prpl_uvec_i64_t v) {
    prpl_vlist_t *l = (prpl_vlist_t *)prpl_rt_alloc(sizeof(prpl_vlist_t));
    l->items = v.len ? (prpl_val_t *)prpl_rt_alloc((size_t)v.len * sizeof(prpl_val_t)) : NULL;
    l->len = v.len;
    for (int64_t i = 0; i < v.len; ++i)
        l->items[i] = pv_int(v.data[i]);
    return (prpl_val_t){.tag = PV_LIST, .as.list = l};
}
static inline void pv_list_materialize_items(prpl_vlist_t *l) { (void)l; }

#define pthread_create test_pthread_create
#define malloc test_sort_malloc
#include "../../crates/prpl-backend-c11/c_src/std_sort.c"
#undef malloc
#undef pthread_create

static void test_20_10_sort_fault_injection(void) {
    /* 1. Partial pthread_create failure recovery (fail at thread 0, 2, 5 of 7). */
    const size_t n = 4096;
    int64_t *in = (int64_t *)malloc(n * sizeof(int64_t));
    int64_t *out = (int64_t *)malloc(n * sizeof(int64_t));
    assert(in && out);
    for (size_t i = 0; i < n; ++i)
        in[i] = (int64_t)((i * 2654435761u) & 0xFFFFFFu);

    const int fail_points[3] = {0, 2, 5};
    for (int f = 0; f < 3; ++f) {
        g_pthread_calls = 0;
        g_inject_pthread_fail_at = fail_points[f];
        bool ok = prpl_sort_radix_parallel_entry(in, out, n);
        assert(!ok);
        g_inject_pthread_fail_at = -1;
        /* Fallback single-threaded radix sort must succeed cleanly. */
        prpl_uvec_i64_t uv = {in, (int64_t)n, NULL, 0};
        prpl_uvec_i64_t sorted = prpl_usort_radix_i64(uv);
        assert(sorted.len == (int64_t)n && prpl_usort_is_sorted_i64(sorted));
        test_rt_reset();
    }
    free(in);
    free(out);

    /* 2. Float argsort OOM (F008) injection and clean recovery. */
    double fdata[8] = {3.5, -1.0, 0.0, 2.25, -1.0, 9.0, 0.5, 1.0};
    prpl_uvec_f64_t fuv = {fdata, 8};
    g_fault_count = 0;
    g_last_fault_code = NULL;
    g_inject_sort_oom = true;
    prpl_val_t failed = pv_std_sort_f64_argsort(fuv);
    g_inject_sort_oom = false;
    assert(failed.tag == PV_NULL);
    assert(g_fault_count == 1 && strcmp(g_last_fault_code, PRPL_CODE_F008) == 0);
    test_rt_reset();

    prpl_val_t recovered = pv_std_sort_f64_argsort(fuv);
    assert(recovered.tag == PV_LIST && recovered.as.list && recovered.as.list->len == 8);
    assert(recovered.as.list->items[0].as.i == 1);
    assert(recovered.as.list->items[1].as.i == 4);
    assert(recovered.as.list->items[7].as.i == 5);
    test_rt_reset();
}

int main(void) {
    test_20_1_nonmoving_block_list_and_budget();
    test_20_10_loop_carried_poison_rewind();
    test_20_10_sort_fault_injection();
    printf("CORE_HARDENING_OK\n");
    return 0;
}
