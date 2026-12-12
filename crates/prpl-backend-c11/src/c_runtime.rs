//! Pure-MIT strict ISO C11 value runtime (`Task 6.6`):
//! arena-tracked `prpl_val_t`, checked `F001`–`F008` faults, value-copy lists/records,
//! byte-for-byte `prpl-vm` formatting, closures, destructuring, spread, negative indexing,
//! slicing, built-ins, and Day-1 type methods — `-Wall -Wextra -Werror` and ASan/LSan/UBSan clean.

/// Self-contained strict ISO C11 runtime header for full PRPL values and built-ins.
pub const PRPL_VAL_RUNTIME_PART1: &str = r#"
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

static void prpl_volatile_zero_rt(void *p, size_t n) {
    volatile uint8_t *vp = (volatile uint8_t *)p;
    for (size_t i = 0; i < n; ++i) {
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
    prpl_arena_mark_t m = { NULL, 0u };
    return m;
}

static void prpl_arena_rewind(prpl_arena_mark_t mark) {
    (void)mark;
    g_prpl_arena_resets++;
}

static void prpl_rt_cleanup(void) {}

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
static PRPL_TLS bool g_prpl_cleanup_registered = false;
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

static void prpl_rt_free_page(prpl_tree_pg_t *pg) {
    if (!pg) return;
    if (g_prpl_spill_forbid && pg->used > 0u) {
        prpl_volatile_zero_rt(pg->data, pg->used);
    }
    free(pg);
}

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
typedef struct prpl_fs_node {
    FILE *fp;
    char *buf1;
    char *buf2;
    struct prpl_fs_node *next;
} prpl_fs_node_t;

static prpl_fs_node_t *g_prpl_fs_nodes = NULL;

static void prpl_fs_node_close(prpl_fs_node_t *node) {
    if (!node) return;
    if (node->fp) { fclose(node->fp); node->fp = NULL; }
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

static void prpl_rt_cleanup(void) {
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_fs_cleanup_all();
#endif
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

static void *prpl_rt_alloc(size_t n) {
    prpl_rt_init_spill_policy();
    if (!g_prpl_cleanup_registered) {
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
    memset(ptr, 0, need);
    return ptr;
}
#endif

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
"#;

/// Part 2 of the pure-MIT ISO C11 runtime: arithmetic, comparisons, formatting, indexing, slicing, built-ins, and methods.
pub const PRPL_VAL_RUNTIME_PART2: &str = r#"
typedef struct {
    char *data;
    size_t len;
    size_t cap;
} prpl_sbuf_t;

static void sb_append_n(prpl_sbuf_t *sb, const char *s, size_t n) {
    if (n > SIZE_MAX - sb->len - 1u) {
        prpl_fault("F008", "string buffer overflow", 0);
        return;
    }
    size_t req = sb->len + n + 1u;
    if (req > sb->cap) {
        size_t ncap = sb->cap == 0 ? 64u : sb->cap;
        while (ncap < req) {
            if (ncap > SIZE_MAX / 2u) { ncap = req; break; }
            ncap *= 2u;
        }
        char *nd = (char *)prpl_rt_alloc(ncap);
        if (sb->len > 0) memcpy(nd, sb->data, sb->len);
        sb->data = nd;
        sb->cap = ncap;
    }
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
    sb->data[sb->len] = '\0';
}

static void sb_append(prpl_sbuf_t *sb, const char *s) { sb_append_n(sb, s, strlen(s)); }

static void pv_fmt_float(prpl_sbuf_t *sb, double f) {
    char tmp[64];
    if (isnan(f)) { sb_append(sb, "NaN"); return; }
    if (isinf(f)) { sb_append(sb, f < 0 ? "-inf" : "inf"); return; }
    if (f == 0.0) f = 0.0;
    snprintf(tmp, sizeof(tmp), "%.15g", f);
    if (strtod(tmp, NULL) != f) {
        snprintf(tmp, sizeof(tmp), "%.16g", f);
        if (strtod(tmp, NULL) != f) {
            snprintf(tmp, sizeof(tmp), "%.17g", f);
        }
    }
    if (!strchr(tmp, '.') && !strchr(tmp, 'e') && !strchr(tmp, 'E')) {
        size_t l = strlen(tmp);
        if (l + 2 < sizeof(tmp)) { tmp[l] = '.'; tmp[l + 1] = '0'; tmp[l + 2] = '\0'; }
    }
    sb_append(sb, tmp);
}

static void pv_fmt_into(prpl_sbuf_t *sb, prpl_val_t v, bool quoted) {
    char tmp[64];
    switch (v.tag) {
        case PV_NULL: sb_append(sb, "null"); break;
        case PV_INT: snprintf(tmp, sizeof(tmp), "%" PRId64, v.as.i); sb_append(sb, tmp); break;
        case PV_FLOAT: pv_fmt_float(sb, v.as.f); break;
        case PV_QTY: {
            pv_fmt_float(sb, v.as.qty.val);
            sb_append(sb, " ");
            const char *names[4] = { "m", "s", "kg", "A" };
            int8_t exps[4] = { v.as.qty.m, v.as.qty.s, v.as.qty.kg, v.as.qty.a };
            bool first_p = true;
            for (int k = 0; k < 4; ++k) {
                if (exps[k] > 0) {
                    if (!first_p) sb_append(sb, "*");
                    first_p = false;
                    sb_append(sb, names[k]);
                    if (exps[k] > 1) { snprintf(tmp, sizeof(tmp), "^%d", (int)exps[k]); sb_append(sb, tmp); }
                }
            }
            if (first_p) sb_append(sb, "1");
            for (int k = 0; k < 4; ++k) {
                if (exps[k] < 0) {
                    sb_append(sb, "/");
                    sb_append(sb, names[k]);
                    if (exps[k] < -1) { snprintf(tmp, sizeof(tmp), "^%d", (int)(-exps[k])); sb_append(sb, tmp); }
                }
            }
            break;
        }
        case PV_BOOL: sb_append(sb, v.as.b ? "true" : "false"); break;
        case PV_TEXT:
            if (quoted) { sb_append(sb, "\""); sb_append(sb, v.as.s); sb_append(sb, "\""); }
            else { sb_append(sb, v.as.s); }
            break;
        case PV_LIST:
            sb_append(sb, "[");
            if (v.as.list) {
                for (int64_t i = 0; i < v.as.list->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    pv_fmt_into(sb, v.as.list->items[i], true);
                }
            }
            sb_append(sb, "]");
            break;
        case PV_REC:
            sb_append(sb, "{ ");
            if (v.as.rec) {
                for (int64_t i = 0; i < v.as.rec->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    sb_append(sb, v.as.rec->entries[i].key);
                    sb_append(sb, ": ");
                    pv_fmt_into(sb, v.as.rec->entries[i].val, true);
                }
            }
            sb_append(sb, " }");
            break;
        case PV_ENUM:
            sb_append(sb, v.as.en->enum_name);
            sb_append(sb, ".");
            sb_append(sb, v.as.en->variant);
            if (v.as.en->fields && v.as.en->fields->len > 0) {
                sb_append(sb, "(");
                for (int64_t i = 0; i < v.as.en->fields->len; ++i) {
                    if (i > 0) sb_append(sb, ", ");
                    pv_fmt_into(sb, v.as.en->fields->items[i], true);
                }
                sb_append(sb, ")");
            }
            break;
        case PV_ERR:
            sb_append(sb, v.as.err->msg);
            break;
        case PV_FN:
            sb_append(sb, "<fn>");
            break;
        case PV_STREAM:
            sb_append(sb, "<stream>");
            break;
        case PV_RING:
            sb_append(sb, "<ring>");
            break;
        case PV_BOARD:
            sb_append(sb, "<board>");
            break;
    }
}

static const char *pv_to_str(prpl_val_t v) {
    if (v.tag == PV_TEXT) return v.as.s;
    prpl_sbuf_t sb = { NULL, 0, 0 };
    pv_fmt_into(&sb, v, false);
    return sb.data ? sb.data : "";
}

static prpl_val_t pv_concat_parts(int n, const prpl_val_t *parts) {
    prpl_sbuf_t sb = { NULL, 0, 0 };
    for (int i = 0; i < n; ++i) pv_fmt_into(&sb, parts[i], false);
    return pv_text(sb.data ? sb.data : "");
}

static void pv_print_parts(int n, const prpl_val_t *parts) {
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_in_fault) return;
#endif
    prpl_sbuf_t sb = { NULL, 0, 0 };
    for (int i = 0; i < n; ++i) pv_fmt_into(&sb, parts[i], false);
    printf("%s\n", sb.data ? sb.data : "");
}

static bool pv_eq_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag != b.tag) return false;
    switch (a.tag) {
        case PV_NULL: return true;
        case PV_INT: return a.as.i == b.as.i;
        case PV_FLOAT: return a.as.f == b.as.f;
        case PV_BOOL: return a.as.b == b.as.b;
        case PV_TEXT: return strcmp(a.as.s, b.as.s) == 0;
        case PV_LIST:
            if (!a.as.list || !b.as.list || a.as.list->len != b.as.list->len) return false;
            for (int64_t i = 0; i < a.as.list->len; ++i) {
                if (!pv_eq_raw(a.as.list->items[i], b.as.list->items[i])) return false;
            }
            return true;
        case PV_REC:
            if (!a.as.rec || !b.as.rec || a.as.rec->len != b.as.rec->len) return false;
            for (int64_t i = 0; i < a.as.rec->len; ++i) {
                const char *k = a.as.rec->entries[i].key;
                bool found = false;
                for (int64_t j = 0; j < b.as.rec->len; ++j) {
                    if (strcmp(b.as.rec->entries[j].key, k) == 0) {
                        if (!pv_eq_raw(a.as.rec->entries[i].val, b.as.rec->entries[j].val)) return false;
                        found = true; break;
                    }
                }
                if (!found) return false;
            }
            return true;
        case PV_ENUM:
            if (strcmp(a.as.en->enum_name, b.as.en->enum_name) != 0 ||
                strcmp(a.as.en->variant, b.as.en->variant) != 0) return false;
            if (a.as.en->fields->len != b.as.en->fields->len) return false;
            for (int64_t i = 0; i < a.as.en->fields->len; ++i) {
                if (!pv_eq_raw(a.as.en->fields->items[i], b.as.en->fields->items[i])) return false;
            }
            return true;
        default: return false;
    }
}

static int pv_cmp_raw(prpl_val_t a, prpl_val_t b) {
    if (a.tag == PV_INT && b.tag == PV_INT) return (a.as.i > b.as.i) - (a.as.i < b.as.i);
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return (a.as.f > b.as.f) - (a.as.f < b.as.f);
    if (a.tag == PV_TEXT && b.tag == PV_TEXT) return strcmp(a.as.s, b.as.s);
    if (a.tag == PV_BOOL && b.tag == PV_BOOL) return (int)a.as.b - (int)b.as.b;
    return strcmp(pv_to_str(a), pv_to_str(b));
}

static prpl_val_t pv_neg(prpl_val_t a, int line) {
    if (a.tag == PV_INT) {
        if (a.as.i == INT64_MIN) prpl_fault("F002", "whole-number overflow", line);
        return pv_int(-a.as.i);
    }
    if (a.tag == PV_FLOAT) return pv_float(-a.as.f);
    return a;
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line);

static prpl_val_t pv_add(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_add_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f + b.as.f);
    if (a.tag == PV_TEXT && b.tag == PV_TEXT) {
        prpl_val_t parts[2] = { a, b };
        return pv_concat_parts(2, parts);
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 0, line);
    return pv_int(0);
}

static prpl_val_t pv_sub(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_sub_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f - b.as.f);
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 1, line);
    return pv_int(0);
}

static prpl_val_t pv_mul(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_mul_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(a.as.f * b.as.f);
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        double av = a.tag == PV_QTY ? a.as.qty.val : (a.tag == PV_FLOAT ? a.as.f : (double)a.as.i);
        double bv = b.tag == PV_QTY ? b.as.qty.val : (b.tag == PV_FLOAT ? b.as.f : (double)b.as.i);
        int8_t am = a.tag == PV_QTY ? a.as.qty.m : 0, bm = b.tag == PV_QTY ? b.as.qty.m : 0;
        int8_t as = a.tag == PV_QTY ? a.as.qty.s : 0, bs = b.tag == PV_QTY ? b.as.qty.s : 0;
        int8_t ak = a.tag == PV_QTY ? a.as.qty.kg : 0, bk = b.tag == PV_QTY ? b.as.qty.kg : 0;
        int8_t aa = a.tag == PV_QTY ? a.as.qty.a : 0, ba = b.tag == PV_QTY ? b.as.qty.a : 0;
        return pv_qty(av * bv, (int8_t)(am + bm), (int8_t)(as + bs), (int8_t)(ak + bk), (int8_t)(aa + ba));
    }
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 2, line);
    return pv_int(0);
}

static prpl_val_t pv_div(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) {
        if (b.as.f == 0.0) prpl_fault("F004", "division by zero", line);
        return pv_float(a.as.f / b.as.f);
    }
    if (a.tag == PV_QTY || b.tag == PV_QTY) {
        double av = a.tag == PV_QTY ? a.as.qty.val : (a.tag == PV_FLOAT ? a.as.f : (double)a.as.i);
        double bv = b.tag == PV_QTY ? b.as.qty.val : (b.tag == PV_FLOAT ? b.as.f : (double)b.as.i);
        if (bv == 0.0) prpl_fault("F004", "division by zero", line);
        int8_t am = a.tag == PV_QTY ? a.as.qty.m : 0, bm = b.tag == PV_QTY ? b.as.qty.m : 0;
        int8_t as = a.tag == PV_QTY ? a.as.qty.s : 0, bs = b.tag == PV_QTY ? b.as.qty.s : 0;
        int8_t ak = a.tag == PV_QTY ? a.as.qty.kg : 0, bk = b.tag == PV_QTY ? b.as.qty.kg : 0;
        int8_t aa = a.tag == PV_QTY ? a.as.qty.a : 0, ba = b.tag == PV_QTY ? b.as.qty.a : 0;
        return pv_qty(av / bv, (int8_t)(am - bm), (int8_t)(as - bs), (int8_t)(ak - bk), (int8_t)(aa - ba));
    }
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_div_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_LIST || b.tag == PV_LIST) return pv_broadcast_op(a, b, 3, line);
    return pv_float(0.0);
}

static int pv_list_depth(prpl_val_t v) {
    int d = 0;
    while (v.tag == PV_LIST && v.as.list) {
        d++;
        if (v.as.list->len == 0) break;
        v = v.as.list->items[0];
    }
    return d;
}

static prpl_val_t pv_apply_arith(prpl_val_t a, prpl_val_t b, int op, int line) {
    if (op == 0) return pv_add(a, b, line);
    if (op == 1) return pv_sub(a, b, line);
    if (op == 2) return pv_mul(a, b, line);
    return pv_div(a, b, line);
}

static prpl_val_t pv_broadcast_op(prpl_val_t a, prpl_val_t b, int op, int line) {
    int da = pv_list_depth(a), db = pv_list_depth(b);
    if (da > db && a.tag == PV_LIST && a.as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < a.as.list->len; ++i) {
            pv_list_push_mut(out.as.list, pv_apply_arith(a.as.list->items[i], b, op, line));
        }
        return out;
    }
    if (db > da && b.tag == PV_LIST && b.as.list) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < b.as.list->len; ++i) {
            pv_list_push_mut(out.as.list, pv_apply_arith(a, b.as.list->items[i], op, line));
        }
        return out;
    }
    if (a.tag == PV_LIST && b.tag == PV_LIST && a.as.list && b.as.list) {
        int64_t la = a.as.list->len, lb = b.as.list->len;
        if (la != lb && la != 1 && lb != 1) prpl_fault("F009", "shape mismatch", line);
        int64_t n = la > lb ? la : lb;
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t ia = a.as.list->items[la == 1 ? 0 : (i < la ? i : 0)];
            prpl_val_t ib = b.as.list->items[lb == 1 ? 0 : (i < lb ? i : 0)];
            pv_list_push_mut(out.as.list, pv_apply_arith(ia, ib, op, line));
        }
        return out;
    }
    return pv_int(0);
}

static prpl_val_t pv_rem(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_rem_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_FLOAT && b.tag == PV_FLOAT) return pv_float(fmod(a.as.f, b.as.f));
    return pv_int(0);
}

static prpl_val_t pv_pow(prpl_val_t a, prpl_val_t b, int line) {
    if (a.tag == PV_INT && b.tag == PV_INT) return pv_int(prpl_pow_i64(a.as.i, b.as.i, line));
    if (a.tag == PV_QTY) {
        int64_t e = b.tag == PV_INT ? b.as.i : (int64_t)b.as.f;
        return pv_qty(pow(a.as.qty.val, (double)e), (int8_t)(a.as.qty.m * e), (int8_t)(a.as.qty.s * e), (int8_t)(a.as.qty.kg * e), (int8_t)(a.as.qty.a * e));
    }
    double base = a.tag == PV_FLOAT ? a.as.f : (double)a.as.i;
    double exp = b.tag == PV_FLOAT ? b.as.f : (double)b.as.i;
    return pv_float(pow(base, exp));
}
"#;

/// Part 3 of the pure-MIT ISO C11 runtime: indexing, slicing, destructuring, built-ins, Day-1 methods, and CRC32.
pub const PRPL_VAL_RUNTIME_PART3: &str = r#"
static int64_t pv_resolve_idx(int64_t idx, int64_t len, int line) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0 || r >= len) prpl_fault("F003", "index out of bounds", line);
    return r;
}

static int64_t pv_resolve_bound(int64_t idx, int64_t len) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0) return 0;
    if (r > len) return len;
    return r;
}

static prpl_val_t pv_index(prpl_val_t base, prpl_val_t idx, int line) {
    if (idx.tag != PV_INT) prpl_fault("F003", "index must be int", line);
    if (base.tag == PV_LIST && base.as.list) {
        int64_t u = pv_resolve_idx(idx.as.i, base.as.list->len, line);
        return base.as.list->items[u];
    }
    if (base.tag == PV_TEXT) {
        int64_t len = (int64_t)prpl_utf8_len(base.as.s);
        int64_t u = pv_resolve_idx(idx.as.i, len, line);
        const unsigned char *p = (const unsigned char *)base.as.s;
        int64_t cur = 0;
        while (*p) {
            const unsigned char *start = p;
            p++;
            while ((*p & 0xC0u) == 0x80u) p++;
            if (cur == u) {
                size_t clen = (size_t)(p - start);
                char *out = (char *)prpl_rt_alloc(clen + 1);
                memcpy(out, start, clen);
                out[clen] = '\0';
                return pv_text(out);
            }
            cur++;
        }
    }
    return pv_null();
}

static int64_t pv_resolve_end_bound(int64_t idx, int64_t len, bool inclusive) {
    int64_t raw = idx >= 0 ? idx : len + idx;
    int64_t excl = inclusive ? (raw < INT64_MAX ? raw + 1 : INT64_MAX) : raw;
    if (excl < 0) return 0;
    if (excl > len) return len;
    return excl;
}

static prpl_val_t pv_slice_ex(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi, prpl_val_t hi_v, bool inclusive) {
    if (base.tag == PV_LIST && base.as.list) {
        int64_t len = base.as.list->len;
        int64_t lo = has_lo && lo_v.tag == PV_INT ? pv_resolve_bound(lo_v.as.i, len) : 0;
        int64_t hi = has_hi && hi_v.tag == PV_INT ? pv_resolve_end_bound(hi_v.as.i, len, inclusive) : len;
        if (hi < lo) hi = lo;
        prpl_val_t out = pv_list_new();
        for (int64_t i = lo; i < hi; ++i) pv_list_push_mut(out.as.list, base.as.list->items[i]);
        return out;
    }
    if (base.tag == PV_TEXT) {
        int64_t len = (int64_t)prpl_utf8_len(base.as.s);
        int64_t lo = has_lo && lo_v.tag == PV_INT ? pv_resolve_bound(lo_v.as.i, len) : 0;
        int64_t hi = has_hi && hi_v.tag == PV_INT ? pv_resolve_end_bound(hi_v.as.i, len, inclusive) : len;
        if (hi < lo) hi = lo;
        prpl_sbuf_t sb = { NULL, 0, 0 };
        const unsigned char *p = (const unsigned char *)base.as.s;
        int64_t cur = 0;
        while (*p && cur < hi) {
            const unsigned char *start = p;
            p++;
            while ((*p & 0xC0u) == 0x80u) p++;
            if (cur >= lo) sb_append_n(&sb, (const char *)start, (size_t)(p - start));
            cur++;
        }
        return pv_text(sb.data ? sb.data : "");
    }
    return pv_null();
}

static prpl_val_t pv_slice(prpl_val_t base, bool has_lo, prpl_val_t lo_v, bool has_hi, prpl_val_t hi_v) {
    return pv_slice_ex(base, has_lo, lo_v, has_hi, hi_v, false);
}

static int64_t pv_parse_mem_bytes(prpl_val_t v) {
    if (v.tag == PV_INT) return v.as.i > 0 ? v.as.i : 65536;
    if (v.tag == PV_TEXT && v.as.s) {
        const char *p = v.as.s;
        while (*p == ' ' || *p == '\t') p++;
        int64_t n = 0;
        bool has_digit = false;
        while ((*p >= '0' && *p <= '9') || *p == '_') {
            if (*p != '_') {
                has_digit = true;
                n = n * 10 + (*p - '0');
            }
            p++;
        }
        if (!has_digit || n <= 0) return 65536;
        while (*p == ' ' || *p == '\t') p++;
        int64_t mult = 1;
        if (strcmp(p, "KB") == 0 || strcmp(p, "KiB") == 0) mult = INT64_C(1024);
        else if (strcmp(p, "MB") == 0 || strcmp(p, "MiB") == 0) mult = INT64_C(1024) * 1024;
        else if (strcmp(p, "GB") == 0 || strcmp(p, "GiB") == 0) mult = INT64_C(1024) * 1024 * 1024;
        else if (strcmp(p, "TB") == 0 || strcmp(p, "TiB") == 0) mult = INT64_C(1024) * 1024 * 1024 * 1024;
        return n * mult;
    }
    return 65536;
}

static prpl_val_t pv_set_index(prpl_val_t base, prpl_val_t idx, prpl_val_t val, int line) {
    prpl_val_t cloned = pv_clone(base);
    if (cloned.tag == PV_LIST && cloned.as.list && idx.tag == PV_INT) {
        int64_t u = pv_resolve_idx(idx.as.i, cloned.as.list->len, line);
        cloned.as.list->items[u] = val;
    }
    return cloned;
}

static prpl_val_t pv_rec_get_field(prpl_val_t v, const char *key) {
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            if (strcmp(v.as.rec->entries[i].key, key) == 0) return v.as.rec->entries[i].val;
        }
    }
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(key, "message") == 0) return pv_text(v.as.err->msg);
    }
    return pv_null();
}

static prpl_val_t pv_rec_rest(prpl_val_t v, int nskip, const char *const *skip) {
    prpl_val_t out = pv_rec_new();
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            bool omit = false;
            for (int j = 0; j < nskip; ++j) {
                if (strcmp(v.as.rec->entries[i].key, skip[j]) == 0) { omit = true; break; }
            }
            if (!omit) pv_rec_set_mut(out.as.rec, v.as.rec->entries[i].key, v.as.rec->entries[i].val);
        }
    }
    return out;
}

static prpl_val_t pv_list_get_opt(prpl_val_t v, int64_t idx) {
    if (v.tag == PV_LIST && v.as.list && idx >= 0 && idx < v.as.list->len) {
        return v.as.list->items[idx];
    }
    return pv_null();
}

static prpl_val_t pv_list_rest_mid(prpl_val_t v, int64_t start, int64_t suffix_len) {
    prpl_val_t out = pv_list_new();
    if (v.tag == PV_LIST && v.as.list) {
        int64_t end = v.as.list->len - suffix_len;
        if (end < start) end = start;
        if (end > v.as.list->len) end = v.as.list->len;
        for (int64_t i = start; i < end; ++i) pv_list_push_mut(out.as.list, v.as.list->items[i]);
    }
    return out;
}

static prpl_val_t pv_attr(prpl_val_t v, const char *field) {
    if (v.tag == PV_REC && v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            if (strcmp(v.as.rec->entries[i].key, field) == 0) return v.as.rec->entries[i].val;
        }
        if (strcmp(field, "len") == 0) return pv_int(v.as.rec->len);
        if (strcmp(field, "keys") == 0) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < v.as.rec->len; ++i) pv_list_push_mut(out.as.list, pv_text(v.as.rec->entries[i].key));
            return out;
        }
        if (strcmp(field, "values") == 0) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < v.as.rec->len; ++i) pv_list_push_mut(out.as.list, v.as.rec->entries[i].val);
            return out;
        }
        return pv_null();
    }
    if (v.tag == PV_LIST && v.as.list) {
        if (strcmp(field, "len") == 0) return pv_int(v.as.list->len);
        if (strcmp(field, "is_empty") == 0) return pv_bool(v.as.list->len == 0);
        if (strcmp(field, "first") == 0) return v.as.list->len > 0 ? v.as.list->items[0] : pv_null();
        if (strcmp(field, "last") == 0) return v.as.list->len > 0 ? v.as.list->items[v.as.list->len - 1] : pv_null();
    }
    if (v.tag == PV_TEXT) {
        if (strcmp(field, "len") == 0) return pv_int((int64_t)prpl_utf8_len(v.as.s));
        if (strcmp(field, "byte_len") == 0) return pv_int((int64_t)strlen(v.as.s));
        if (strcmp(field, "is_empty") == 0) return pv_bool(v.as.s[0] == '\0');
        if (strcmp(field, "chars") == 0) {
            prpl_val_t out = pv_list_new();
            const unsigned char *p = (const unsigned char *)v.as.s;
            while (*p) {
                size_t clen = 1;
                if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
                else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
                else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
                char *ch = (char *)prpl_rt_alloc(clen + 1);
                memcpy(ch, p, clen); ch[clen] = '\0';
                pv_list_push_mut(out.as.list, pv_text(ch));
                p += clen;
            }
            return out;
        }
        if (strcmp(field, "lines") == 0) {
            prpl_val_t out = pv_list_new();
            const char *p = v.as.s;
            while (*p) {
                const char *nl = strchr(p, '\n');
                size_t n = nl ? (size_t)(nl - p) : strlen(p);
                size_t trim_n = (n > 0 && p[n - 1] == '\r') ? (n - 1) : n;
                char *seg = (char *)prpl_rt_alloc(trim_n + 1);
                memcpy(seg, p, trim_n); seg[trim_n] = '\0';
                pv_list_push_mut(out.as.list, pv_text(seg));
                if (!nl) break;
                p = nl + 1;
            }
            return out;
        }
    }
    if (v.tag == PV_INT) {
        if (strcmp(field, "abs") == 0) {
            if (v.as.i == INT64_MIN) { prpl_fault("F002", "whole-number overflow", 0); return pv_int(0); }
            return pv_int(v.as.i < 0 ? -v.as.i : v.as.i);
        }
        if (strcmp(field, "is_even") == 0) return pv_bool((v.as.i % 2) == 0);
        if (strcmp(field, "is_odd") == 0) return pv_bool((v.as.i % 2) != 0);
        if (strcmp(field, "sign") == 0) return pv_int(v.as.i > 0 ? 1 : (v.as.i < 0 ? -1 : 0));
    }
    if (v.tag == PV_FLOAT) {
        if (strcmp(field, "abs") == 0) return pv_float(fabs(v.as.f));
        if (strcmp(field, "floor") == 0) return pv_int((int64_t)floor(v.as.f));
        if (strcmp(field, "ceil") == 0) return pv_int((int64_t)ceil(v.as.f));
        if (strcmp(field, "round") == 0) return pv_int((int64_t)llround(v.as.f));
        if (strcmp(field, "is_finite") == 0) return pv_bool(!(v.as.f != v.as.f) && ((v.as.f - v.as.f) == 0.0));
        if (strcmp(field, "is_nan") == 0) return pv_bool(v.as.f != v.as.f);
    }
    if (v.tag == PV_ERR && v.as.err) {
        if (strcmp(field, "message") == 0) return pv_text(v.as.err->msg);
        if (strcmp(field, "path") == 0) return pv_text(v.as.err->path ? v.as.err->path : "");
    }
    if (v.tag == PV_ENUM && v.as.en && strcmp(field, "message") == 0 && strcmp(v.as.en->enum_name, "MemoryError") == 0 && v.as.en->fields && v.as.en->fields->len >= 2) {
        char buf[160];
        snprintf(buf, sizeof(buf), "memory is full: %" PRId64 " more bytes were needed, and the limit is %" PRId64,
            v.as.en->fields->items[0].as.i, v.as.en->fields->items[1].as.i);
        return pv_text(prpl_rt_strdup(buf));
    }
    return pv_null();
}

static prpl_val_t pv_call_val(prpl_val_t callee, int argc, const prpl_val_t *argv) {
    if (callee.tag == PV_FN && callee.as.cl.fn) {
        return callee.as.cl.fn(callee.as.cl.env, argc, argv);
    }
    return pv_null();
}

static prpl_val_t pv_sort_list(prpl_val_t v) {
    prpl_val_t out = pv_clone(v);
    if (out.tag != PV_LIST || !out.as.list) return out;
    int64_t n = out.as.list->len;
    for (int64_t i = 1; i < n; ++i) {
        prpl_val_t key = out.as.list->items[i];
        int64_t j = i - 1;
        while (j >= 0 && pv_cmp_raw(out.as.list->items[j], key) > 0) {
            out.as.list->items[j + 1] = out.as.list->items[j];
            j--;
        }
        out.as.list->items[j + 1] = key;
    }
    return out;
}

static prpl_val_t pv_as_cast(prpl_val_t v, const char *target) {
    if (v.tag == PV_ERR) return v;
    if (strcmp(target, "int") == 0) {
        if (v.tag == PV_INT) return v;
        if (v.tag == PV_TEXT) {
            char *end = NULL;
            long long parsed = strtoll(v.as.s, &end, 10);
            if (end && end != v.as.s && *end == '\0') return pv_int((int64_t)parsed);
            return pv_err("ValidationError", "not a valid int");
        }
        return pv_err("ValidationError", "expected int");
    }
    if (strcmp(target, "float") == 0) {
        if (v.tag == PV_FLOAT) return v;
        if (v.tag == PV_INT) return pv_float((double)v.as.i);
        if (v.tag == PV_TEXT) {
            char *end = NULL;
            double parsed = strtod(v.as.s, &end);
            if (end && end != v.as.s && *end == '\0') return pv_float(parsed);
            return pv_err("ValidationError", "not a valid float");
        }
        return pv_err("ValidationError", "expected float");
    }
    if (strcmp(target, "text") == 0) return pv_text(pv_to_str(v));
    if (strcmp(target, "bool") == 0) {
        if (v.tag == PV_BOOL) return v;
        if (v.tag == PV_TEXT) {
            if (strcmp(v.as.s, "true") == 0) return pv_bool(true);
            if (strcmp(v.as.s, "false") == 0) return pv_bool(false);
        }
        return pv_err("ValidationError", "expected bool");
    }
    return v;
}

static prpl_val_t pv_builtin_matmul(int argc, const prpl_val_t *argv) {
    if (argc < 2 || argv[0].tag != PV_LIST || argv[1].tag != PV_LIST) return pv_null();
    prpl_vlist_t *a = argv[0].as.list, *b = argv[1].as.list;
    if (!a || !b || a->len == 0 || b->len == 0) return pv_list_new();
    int64_t rows = a->len;
    if (a->items[0].tag != PV_LIST || !a->items[0].as.list ||
        b->items[0].tag != PV_LIST || !b->items[0].as.list) {
        prpl_fault("F003", "matmul expects 2D matrices", 0);
        return pv_list_new();
    }
    int64_t inner = a->items[0].as.list->len;
    int64_t cols = b->items[0].as.list->len;
    if (b->len < inner) {
        prpl_fault("F003", "matmul inner dimension mismatch", 0);
        return pv_list_new();
    }
    for (int64_t i = 0; i < rows; ++i) {
        if (a->items[i].tag != PV_LIST || !a->items[i].as.list || a->items[i].as.list->len < inner) {
            prpl_fault("F003", "matmul jagged left matrix", 0);
            return pv_list_new();
        }
    }
    for (int64_t k = 0; k < inner; ++k) {
        if (b->items[k].tag != PV_LIST || !b->items[k].as.list || b->items[k].as.list->len < cols) {
            prpl_fault("F003", "matmul jagged right matrix", 0);
            return pv_list_new();
        }
    }
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; i < rows; ++i) {
        prpl_val_t row = pv_list_new();
        for (int64_t j = 0; j < cols; ++j) {
            double acc = 0.0;
            for (int64_t k = 0; k < inner; ++k) {
                prpl_val_t av = a->items[i].as.list->items[k];
                prpl_val_t bv = b->items[k].as.list->items[j];
                double af = av.tag == PV_FLOAT ? av.as.f : (double)av.as.i;
                double bf = bv.tag == PV_FLOAT ? bv.as.f : (double)bv.as.i;
                acc += af * bf;
            }
            pv_list_push_mut(row.as.list, pv_float(acc));
        }
        pv_list_push_mut(out.as.list, row);
    }
    return out;
}

static prpl_val_t pv_builtin_read(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
#ifdef PRPL_WASM_NO_FS
    (void)argv;
    return pv_err("IoError", "filesystem capability disabled in WASI");
#else
    const char *path = pv_to_str(argv[0]);
    FILE *fp = fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    fseek(fp, 0, SEEK_END);
    long sz = ftell(fp);
    if (sz < 0) { fclose(fp); return pv_err("IoError", "cannot read file"); }
    fseek(fp, 0, SEEK_SET);
    char *buf = (char *)prpl_rt_alloc((size_t)sz + 1);
    size_t got = fread(buf, 1, (size_t)sz, fp);
    buf[got] = '\0';
    fclose(fp);
    return pv_text(buf);
#endif
}

typedef enum {
    SOP_FILTER = 1,
    SOP_MAP = 2,
    SOP_TAKE = 3
} prpl_sop_kind_t;

typedef struct prpl_stream_op {
    prpl_sop_kind_t kind;
    prpl_val_t fn;
    int64_t remaining;
    struct prpl_stream_op *next;
} prpl_stream_op_t;

struct prpl_vstream {
    void *frame;
    prpl_step_val_fn_t step;
    prpl_stream_op_t *ops_head;
    prpl_stream_op_t *ops_tail;
};

static prpl_val_t pv_stream_new(void *frame, prpl_step_val_fn_t step) {
    prpl_vstream_t *st = (prpl_vstream_t *)prpl_rt_alloc(sizeof(prpl_vstream_t));
    st->frame = frame;
    st->step = step;
    prpl_val_t v; memset(&v, 0, sizeof(v)); v.tag = PV_STREAM; v.as.stream = st; return v;
}

#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
typedef struct {
    prpl_fs_node_t *node;
    size_t lcap;
} prpl_file_lines_frame_t;

static bool pv_file_lines_step(void *raw_frame, prpl_val_t *out) {
    prpl_file_lines_frame_t *f = (prpl_file_lines_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp) return false;
    size_t len = 0;
    for (;;) {
        if (len + 2 >= f->lcap) {
            size_t ncap = f->lcap * 2u;
            char *nb = (char *)realloc(f->node->buf1, ncap);
            if (!nb) { prpl_fs_node_close(f->node); return false; }
            f->node->buf1 = nb;
            f->lcap = ncap;
        }
        char *res = fgets(f->node->buf1 + len, (int)(f->lcap - len), f->node->fp);
        if (!res) {
            if (len == 0) {
                prpl_fs_node_close(f->node);
                return false;
            }
            break;
        }
        size_t chunk = strlen(res);
        len += chunk;
        if (len > 0 && f->node->buf1[len - 1] == '\n') {
            break;
        }
    }
    while (len > 0 && (f->node->buf1[len - 1] == '\n' || f->node->buf1[len - 1] == '\r')) {
        f->node->buf1[--len] = '\0';
    }
    *out = pv_text(f->node->buf1);
    return true;
}

static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
    const char *path = pv_to_str(argv[0]);
    FILE *fp = fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) { fclose(fp); return pv_err("IoError", "out of memory"); }
    size_t lcap = 65536u;
    node->buf1 = (char *)malloc(lcap);
    node->buf2 = (char *)malloc(65536u);
    if (!node->buf1 || !node->buf2) {
        free(node->buf1); free(node->buf2); free(node); fclose(fp);
        return pv_err("IoError", "out of memory");
    }
    setvbuf(fp, node->buf2, _IOFBF, 65536u);
    node->fp = fp;
    node->next = g_prpl_fs_nodes;
    g_prpl_fs_nodes = node;
    prpl_file_lines_frame_t *fr = (prpl_file_lines_frame_t *)prpl_rt_alloc(sizeof(prpl_file_lines_frame_t));
    fr->node = node;
    fr->lcap = lcap;
    return pv_stream_new(fr, pv_file_lines_step);
}

typedef struct {
    prpl_fs_node_t *node;
    size_t chunk_bytes;
    size_t carry_len;
    bool eof_hit;
} prpl_file_chunks_frame_t;

static bool pv_file_chunks_step(void *raw_frame, prpl_val_t *out) {
    prpl_file_chunks_frame_t *f = (prpl_file_chunks_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp) return false;
    char *cbuf = f->node->buf1;
    char *carry = f->node->buf2;
    size_t total = 0;
    if (f->carry_len > 0) {
        memcpy(cbuf, carry, f->carry_len);
        total = f->carry_len;
        f->carry_len = 0;
    }
    if (!f->eof_hit && total < f->chunk_bytes) {
        size_t need = f->chunk_bytes - total;
        size_t got = fread(cbuf + total, 1, need, f->node->fp);
        total += got;
        if (got < need && feof(f->node->fp)) {
            f->eof_hit = true;
        }
    }
    if (total == 0) {
        prpl_fs_node_close(f->node);
        return false;
    }
    size_t emit_len = total;
    if (!f->eof_hit) {
        size_t cut = total;
        while (cut > 0 && cbuf[cut - 1] != '\n') cut--;
        if (cut > 0 && cut < total) {
            f->carry_len = total - cut;
            memcpy(carry, cbuf + cut, f->carry_len);
            emit_len = cut;
        }
    }
    cbuf[emit_len] = '\0';
    *out = pv_text(cbuf);
    return true;
}

static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    if (argc < 1) return pv_err("IoError", "missing file path");
    const char *path = pv_to_str(argv[0]);
    int64_t req = (argc >= 2 && argv[1].tag == PV_INT && argv[1].as.i > 0) ? argv[1].as.i : 262144;
    if (req < 1024) req = 1024;
    if (req > 4 * 1024 * 1024) req = 4 * 1024 * 1024;
    size_t chunk_bytes = (size_t)req;
    FILE *fp = fopen(path, "rb");
    if (!fp) return pv_err("IoError", "cannot read file");
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) { fclose(fp); return pv_err("IoError", "out of memory"); }
    node->buf1 = (char *)malloc(chunk_bytes + 1u);
    node->buf2 = (char *)malloc(chunk_bytes + 1u);
    if (!node->buf1 || !node->buf2) {
        free(node->buf1); free(node->buf2); free(node); fclose(fp);
        return pv_err("IoError", "out of memory");
    }
    node->fp = fp;
    node->next = g_prpl_fs_nodes;
    g_prpl_fs_nodes = node;
    prpl_file_chunks_frame_t *fr = (prpl_file_chunks_frame_t *)prpl_rt_alloc(sizeof(prpl_file_chunks_frame_t));
    fr->node = node;
    fr->chunk_bytes = chunk_bytes;
    fr->carry_len = 0;
    fr->eof_hit = false;
    return pv_stream_new(fr, pv_file_chunks_step);
}
#else
static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    (void)argc; (void)argv;
    return pv_err("IoError", "streaming file IO unavailable on this target");
}
static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    (void)argc; (void)argv;
    return pv_err("IoError", "streaming file IO unavailable on this target");
}
#endif

static int64_t pv_monotonic_now_ns(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0) {
        return (int64_t)ts.tv_sec * INT64_C(1000000000) + (int64_t)ts.tv_nsec;
    }
#endif
    return 0;
}

static prpl_val_t pv_stream_add_op(prpl_val_t s, prpl_sop_kind_t kind, prpl_val_t fn, int64_t n) {
    if (s.tag != PV_STREAM || !s.as.stream) return s;
    prpl_stream_op_t *op = (prpl_stream_op_t *)prpl_rt_alloc(sizeof(prpl_stream_op_t));
    op->kind = kind;
    op->fn = fn;
    op->remaining = n;
    if (!s.as.stream->ops_head) {
        s.as.stream->ops_head = op;
        s.as.stream->ops_tail = op;
    } else {
        s.as.stream->ops_tail->next = op;
        s.as.stream->ops_tail = op;
    }
    return s;
}

static bool pv_stream_next(prpl_vstream_t *st, prpl_val_t *out) {
    if (!st || !st->step) return false;
    for (;;) {
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_TAKE && op->remaining <= 0) return false;
        }
        prpl_val_t cur;
        if (!st->step(st->frame, &cur)) return false;
        bool keep = true;
        for (prpl_stream_op_t *op = st->ops_head; op; op = op->next) {
            if (op->kind == SOP_FILTER) {
                if (!pv_truthy(pv_call_val(op->fn, 1, &cur))) { keep = false; break; }
            } else if (op->kind == SOP_MAP) {
                cur = pv_call_val(op->fn, 1, &cur);
            } else if (op->kind == SOP_TAKE) {
                if (op->remaining <= 0) return false;
                op->remaining--;
            }
        }
        if (keep) { *out = cur; return true; }
    }
}

static int64_t pv_mem_size_val(prpl_val_t v) {
    if (v.tag == PV_LIST && v.as.list) return 16 + v.as.list->len * 8;
    if (v.tag == PV_REC && v.as.rec) return 16 + v.as.rec->len * 16;
    if (v.tag == PV_TEXT && v.as.s) return 16 + (int64_t)strlen(v.as.s);
    return 0;
}

static prpl_val_t pv_stream_collect(prpl_val_t s) {
    if (s.tag == PV_LIST) return s;
    prpl_val_t out = pv_list_new();
    if (s.tag == PV_STREAM && s.as.stream) {
        prpl_val_t item;
        while (pv_stream_next(s.as.stream, &item)) {
            pv_list_push_mut(out.as.list, item);
        }
    }
    pv_mem_account(pv_mem_size_val(out));
    return out;
}

static double pv_tree_sum_f64(const double *vals, int64_t n) {
    if (n <= 0) return 0.0;
    int64_t nb = (n + 4095) / 4096;
    double *blocks = (double *)prpl_rt_alloc((size_t)nb * sizeof(double));
    for (int64_t b = 0; b < nb; ++b) {
        int64_t start = b * 4096;
        int64_t end = start + 4096;
        if (end > n) end = n;
        double acc = 0.0;
        for (int64_t i = start; i < end; ++i) acc += vals[i];
        blocks[b] = acc;
    }
    while (nb > 1) {
        int64_t nnb = (nb + 1) / 2;
        for (int64_t i = 0; i < nnb; ++i) {
            if (i * 2 + 1 < nb) blocks[i] = blocks[i * 2] + blocks[i * 2 + 1];
            else blocks[i] = blocks[i * 2];
        }
        nb = nnb;
    }
    return blocks[0];
}

static prpl_val_t pv_make_mem_full(int64_t needed, int64_t limit) {
    prpl_val_t args[2] = { pv_int(needed), pv_int(limit) };
    return pv_enum_new("MemoryError", "Full", 2, args);
}

static prpl_val_t pv_builtin_crc32(int argc, const prpl_val_t *argv) {
    uint32_t crc = (argc > 0 && argv[0].tag == PV_INT ? (uint32_t)argv[0].as.i : 0u) ^ 0xFFFFFFFFu;
    if (argc > 1 && argv[1].tag == PV_LIST && argv[1].as.list) {
        int64_t limit = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : argv[1].as.list->len;
        if (limit > argv[1].as.list->len) limit = argv[1].as.list->len;
        for (int64_t i = 0; i < limit; ++i) {
            uint8_t b = (uint8_t)(argv[1].as.list->items[i].as.i & 0xFF);
            crc ^= (uint32_t)b;
            for (int k = 0; k < 8; ++k) {
                crc = (crc & 1u) ? ((crc >> 1) ^ 0xEDB88320u) : (crc >> 1);
            }
        }
    }
    return pv_int((int64_t)(crc ^ 0xFFFFFFFFu));
}

static prpl_val_t pv_builtin(const char *name, int argc, const prpl_val_t *argv, int line) {
    if (strcmp(name, "len") == 0 && argc >= 1) {
        if (argv[0].tag == PV_LIST && argv[0].as.list) return pv_int(argv[0].as.list->len);
        if (argv[0].tag == PV_TEXT) return pv_int((int64_t)prpl_utf8_len(argv[0].as.s));
        if (argv[0].tag == PV_REC && argv[0].as.rec) return pv_int(argv[0].as.rec->len);
        return pv_int(0);
    }
    if (strcmp(name, "byte_len") == 0 && argc >= 1 && argv[0].tag == PV_TEXT) {
        return pv_int((int64_t)strlen(argv[0].as.s));
    }
    if (strcmp(name, "div") == 0 && argc >= 2) {
        return pv_int(prpl_div_i64(argv[0].as.i, argv[1].as.i, line));
    }
    if (strcmp(name, "float") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) return pv_float((double)argv[0].as.i);
        if (argv[0].tag == PV_FLOAT) return argv[0];
        if (argv[0].tag == PV_TEXT) return pv_float(strtod(argv[0].as.s, NULL));
        return pv_float(0.0);
    }
    if (strcmp(name, "int") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) return argv[0];
        if (argv[0].tag == PV_FLOAT) return pv_int((int64_t)argv[0].as.f);
        if (argv[0].tag == PV_TEXT) return pv_int(strtoll(argv[0].as.s, NULL, 10));
        return pv_int(0);
    }
    if (strcmp(name, "text") == 0 && argc >= 1) return pv_text(pv_to_str(argv[0]));
    if (strcmp(name, "abs") == 0 && argc >= 1) {
        if (argv[0].tag == PV_INT) {
            if (argv[0].as.i == INT64_MIN) { prpl_fault("F002", "whole-number overflow", line); return pv_int(0); }
            return pv_int(argv[0].as.i < 0 ? -argv[0].as.i : argv[0].as.i);
        }
        if (argv[0].tag == PV_FLOAT) return pv_float(fabs(argv[0].as.f));
    }
    if (strcmp(name, "sqrt") == 0 && argc >= 1) {
        double x = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
        return pv_float(sqrt(x));
    }
    if (strcmp(name, "floor") == 0 && argc >= 1) return pv_int((int64_t)floor(argv[0].as.f));
    if (strcmp(name, "round") == 0 && argc >= 1) return pv_int((int64_t)llround(argv[0].as.f));
    if (strcmp(name, "sum") == 0 && argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
        bool is_f = false;
        int64_t n = argv[0].as.list->len;
        for (int64_t i = 0; i < n; ++i) {
            if (argv[0].as.list->items[i].tag == PV_FLOAT) is_f = true;
        }
        if (is_f) {
            double *fs = (double *)prpl_rt_alloc((size_t)(n > 0 ? n : 1) * sizeof(double));
            for (int64_t i = 0; i < n; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
            }
            return pv_float(pv_tree_sum_f64(fs, n));
        }
        int64_t acc = 0;
        for (int64_t i = 0; i < n; ++i) acc = prpl_add_i64(acc, argv[0].as.list->items[i].as.i, line);
        return pv_int(acc);
    }
    if (strcmp(name, "mean") == 0 && argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
        int64_t n = argv[0].as.list->len;
        if (n == 0) { prpl_fault("F004", "mean of empty list", line); return pv_float(0.0); }
        double *fs = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
        for (int64_t i = 0; i < n; ++i) {
            prpl_val_t it = argv[0].as.list->items[i];
            fs[i] = it.tag == PV_FLOAT ? it.as.f : (double)it.as.i;
        }
        return pv_float(pv_tree_sum_f64(fs, n) / (double)n);
    }
    if (strcmp(name, "sort") == 0 && argc >= 1) return pv_sort_list(argv[0]);
    if (strcmp(name, "filter") == 0 && argc >= 2) {
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_FILTER, argv[1], 0);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                for (int64_t i = 0; i < chs.as.list->len; ++i) {
                    prpl_val_t it = chs.as.list->items[i];
                    if (pv_truthy(pv_call_val(argv[1], 1, &it))) pv_list_push_mut(out.as.list, it);
                }
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                if (pv_truthy(pv_call_val(argv[1], 1, &it))) pv_list_push_mut(out.as.list, it);
            }
            return out;
        }
    }
    if (strcmp(name, "map") == 0 && argc >= 2) {
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_MAP, argv[1], 0);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                for (int64_t i = 0; i < chs.as.list->len; ++i) {
                    prpl_val_t it = chs.as.list->items[i];
                    pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
                }
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) {
                prpl_val_t it = argv[0].as.list->items[i];
                pv_list_push_mut(out.as.list, pv_call_val(argv[1], 1, &it));
            }
            return out;
        }
    }
    if (strcmp(name, "take") == 0 && argc >= 2) {
        int64_t n = argv[1].tag == PV_INT && argv[1].as.i > 0 ? argv[1].as.i : 0;
        if (argv[0].tag == PV_STREAM) return pv_stream_add_op(argv[0], SOP_TAKE, pv_null(), n);
        if (argv[0].tag == PV_TEXT) {
            prpl_val_t chs = pv_attr(argv[0], "chars");
            prpl_val_t out = pv_list_new();
            if (chs.tag == PV_LIST && chs.as.list) {
                if (n > chs.as.list->len) n = chs.as.list->len;
                for (int64_t i = 0; i < n; ++i) pv_list_push_mut(out.as.list, chs.as.list->items[i]);
            }
            return out;
        }
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            if (n > argv[0].as.list->len) n = argv[0].as.list->len;
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < n; ++i) pv_list_push_mut(out.as.list, argv[0].as.list->items[i]);
            return out;
        }
    }
    if (strcmp(name, "collect") == 0 && argc >= 1) {
        if (argv[0].tag == PV_TEXT) return pv_attr(argv[0], "chars");
        return pv_stream_collect(argv[0]);
    }
    if (strcmp(name, "sleep") == 0) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && (defined(__unix__) || defined(__APPLE__))
        int64_t ms = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
        if (ms > 0) {
            struct timespec ts;
            ts.tv_sec = (time_t)(ms / 1000);
            ts.tv_nsec = (long)((ms % 1000) * 1000000L);
            (void)nanosleep(&ts, NULL);
        }
#endif
        return pv_null();
    }
    if (strcmp(name, "first") == 0 && argc >= 1) {
        if (argv[0].tag == PV_LIST && argv[0].as.list) {
            return argv[0].as.list->len > 0 ? argv[0].as.list->items[0] : pv_null();
        }
        if (argv[0].tag == PV_TEXT && argv[0].as.s && argv[0].as.s[0]) {
            const unsigned char *p = (const unsigned char *)argv[0].as.s;
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            char *buf = (char *)prpl_rt_alloc(clen + 1);
            memcpy(buf, argv[0].as.s, clen); buf[clen] = '\0';
            return pv_text(buf);
        }
        return pv_null();
    }
    if (strcmp(name, "range") == 0 && argc >= 2) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = argv[0].as.i; i < argv[1].as.i; ++i) pv_list_push_mut(out.as.list, pv_int(i));
        return out;
    }
    if (strcmp(name, "range_inc") == 0 && argc >= 2) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = argv[0].as.i; i <= argv[1].as.i; ++i) pv_list_push_mut(out.as.list, pv_int(i));
        return out;
    }
    if (strcmp(name, "crc32") == 0) return pv_builtin_crc32(argc, argv);
    if (strcmp(name, "matmul") == 0) return pv_builtin_matmul(argc, argv);
    if (strcmp(name, "read") == 0) return pv_builtin_read(argc, argv);
    if (strcmp(name, "read_lines") == 0) return pv_builtin_read_lines(argc, argv);
    if (strcmp(name, "read_chunks") == 0) return pv_builtin_read_chunks(argc, argv);
    if (strcmp(name, "now_ns") == 0) return pv_int(pv_monotonic_now_ns());
    if (strcmp(name, "now_ms") == 0) return pv_int(pv_monotonic_now_ns() / INT64_C(1000000));
    if (strcmp(name, "write") == 0 && argc >= 2) {
#ifdef PRPL_WASM_NO_FS
        return pv_err("IoError", "filesystem capability disabled in WASI");
#else
        FILE *fp = fopen(pv_to_str(argv[0]), "wb");
        if (!fp) return pv_err("IoError", "cannot write file");
        const char *s = pv_to_str(argv[1]);
        fwrite(s, 1, strlen(s), fp);
        fclose(fp);
        return pv_bool(true);
#endif
    }
    if (strcmp(name, "env") == 0 && argc >= 1) {
        const char *ev = getenv(pv_to_str(argv[0]));
        return ev ? pv_text(prpl_rt_strdup(ev)) : pv_null();
    }
    if (strcmp(name, "any") == 0) return pv_int(0);
    return pv_null();
}

static int64_t pv_resolve_slice_bound(int64_t idx, int64_t len) {
    if (idx >= 0) return idx > len ? len : idx;
    int64_t pos = len + idx;
    return pos < 0 ? 0 : pos;
}

static prpl_val_t pv_text_replace(const char *s, const char *from, const char *to) {
    size_t flen = strlen(from);
    size_t tlen = strlen(to);
    prpl_sbuf_t sb = { NULL, 0, 0 };
    if (flen == 0) {
        sb_append_n(&sb, to, tlen);
        const unsigned char *p = (const unsigned char *)s;
        while (*p) {
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            sb_append_n(&sb, (const char *)p, clen);
            sb_append_n(&sb, to, tlen);
            p += clen;
        }
        return pv_text(sb.data ? sb.data : "");
    }
    const char *p = s;
    for (;;) {
        const char *hit = strstr(p, from);
        if (!hit) { sb_append(&sb, p); break; }
        sb_append_n(&sb, p, (size_t)(hit - p));
        sb_append_n(&sb, to, tlen);
        p = hit + flen;
    }
    return pv_text(sb.data ? sb.data : "");
}

static prpl_val_t pv_text_split_raw(const char *s, const char *sep) {
    size_t slen = strlen(sep);
    prpl_val_t out = pv_list_new();
    if (slen == 0) {
        pv_list_push_mut(out.as.list, pv_text(""));
        const unsigned char *p = (const unsigned char *)s;
        while (*p) {
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            char *ch = (char *)prpl_rt_alloc(clen + 1);
            memcpy(ch, p, clen); ch[clen] = '\0';
            pv_list_push_mut(out.as.list, pv_text(ch));
            p += clen;
        }
        pv_list_push_mut(out.as.list, pv_text(""));
        return out;
    }
    const char *p = s;
    for (;;) {
        const char *hit = strstr(p, sep);
        if (!hit) { pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(p))); break; }
        size_t n = (size_t)(hit - p);
        char *seg = (char *)prpl_rt_alloc(n + 1);
        memcpy(seg, p, n); seg[n] = '\0';
        pv_list_push_mut(out.as.list, pv_text(seg));
        p = hit + slen;
    }
    return out;
}

static prpl_val_t pv_method_list(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv, int line) {
    prpl_vlist_t *xs = recv.as.list;
    if (strcmp(method, "len") == 0) return pv_int(xs->len);
    if (strcmp(method, "is_empty") == 0) return pv_bool(xs->len == 0);
    if (strcmp(method, "first") == 0) return xs->len > 0 ? xs->items[0] : pv_null();
    if (strcmp(method, "last") == 0) return xs->len > 0 ? xs->items[xs->len - 1] : pv_null();
    if (strcmp(method, "get") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
        int64_t idx = argv[0].as.i < 0 ? xs->len + argv[0].as.i : argv[0].as.i;
        return (idx >= 0 && idx < xs->len) ? xs->items[idx] : pv_null();
    }
    if (strcmp(method, "slice") == 0) {
        int64_t lo = (argc >= 1 && argv[0].tag == PV_INT) ? pv_resolve_slice_bound(argv[0].as.i, xs->len) : 0;
        int64_t hi = (argc >= 2 && argv[1].tag == PV_INT) ? pv_resolve_slice_bound(argv[1].as.i, xs->len) : xs->len;
        if (hi < lo) hi = lo;
        prpl_val_t out = pv_list_new();
        for (int64_t i = lo; i < hi; ++i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "map") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("map", 2, a, line); }
    if (strcmp(method, "filter") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("filter", 2, a, line); }
    if ((strcmp(method, "reduce") == 0 || strcmp(method, "fold") == 0) && argc >= 2) {
        prpl_val_t acc = argv[0];
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t pair[2] = { acc, xs->items[i] };
            acc = pv_call_val(argv[1], 2, pair);
        }
        return acc;
    }
    if (strcmp(method, "find") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (pv_truthy(pv_call_val(argv[0], 1, &it))) return it;
        }
        return pv_null();
    }
    if ((strcmp(method, "some") == 0 || strcmp(method, "any") == 0) && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (pv_truthy(pv_call_val(argv[0], 1, &it))) return pv_bool(true);
        }
        return pv_bool(false);
    }
    if ((strcmp(method, "every") == 0 || strcmp(method, "all") == 0) && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t it = xs->items[i];
            if (!pv_truthy(pv_call_val(argv[0], 1, &it))) return pv_bool(false);
        }
        return pv_bool(true);
    }
    if (strcmp(method, "sort") == 0) return pv_sort_list(recv);
    if (strcmp(method, "chunks") == 0) {
        int64_t n = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 1;
        prpl_val_t out = pv_list_new();
        const unsigned char *p = (const unsigned char *)recv.as.s;
        while (*p) {
            const unsigned char *start = p;
            int64_t cnt = 0;
            while (*p && cnt < n) {
                size_t clen = 1;
                if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
                else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
                else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
                p += clen;
                cnt++;
            }
            size_t bytes = (size_t)(p - start);
            char *buf = (char *)prpl_rt_alloc(bytes + 1);
            memcpy(buf, start, bytes);
            buf[bytes] = '\0';
            pv_list_push_mut(out.as.list, pv_text(buf));
        }
        return out;
    }
    if (strcmp(method, "reverse") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = xs->len - 1; i >= 0; --i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "unique") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            bool dup = false;
            for (int64_t j = 0; j < out.as.list->len; ++j) {
                if (pv_eq_raw(out.as.list->items[j], xs->items[i])) { dup = true; break; }
            }
            if (!dup) pv_list_push_mut(out.as.list, xs->items[i]);
        }
        return out;
    }
    if (strcmp(method, "take") == 0 && argc >= 1) { prpl_val_t a[2] = { recv, argv[0] }; return pv_builtin("take", 2, a, line); }
    if (strcmp(method, "drop") == 0 && argc >= 1) {
        int64_t n = (argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        prpl_val_t out = pv_list_new();
        for (int64_t i = n; i < xs->len; ++i) pv_list_push_mut(out.as.list, xs->items[i]);
        return out;
    }
    if (strcmp(method, "chunk") == 0) {
        int64_t sz = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 1;
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; i += sz) {
            prpl_val_t grp = pv_list_new();
            for (int64_t j = i; j < i + sz && j < xs->len; ++j) pv_list_push_mut(grp.as.list, xs->items[j]);
            pv_list_push_mut(out.as.list, grp);
        }
        return out;
    }
    if (strcmp(method, "flatten") == 0 || strcmp(method, "flat") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            if (xs->items[i].tag == PV_LIST && xs->items[i].as.list) {
                for (int64_t j = 0; j < xs->items[i].as.list->len; ++j) pv_list_push_mut(out.as.list, xs->items[i].as.list->items[j]);
            } else {
                pv_list_push_mut(out.as.list, xs->items[i]);
            }
        }
        return out;
    }
    if (strcmp(method, "push") == 0) {
        prpl_val_t out = pv_clone(recv);
        if (argc >= 1) pv_list_push_mut(out.as.list, argv[0]);
        return out;
    }
    if (strcmp(method, "concat") == 0) {
        prpl_val_t out = pv_clone(recv);
        if (argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
            for (int64_t i = 0; i < argv[0].as.list->len; ++i) pv_list_push_mut(out.as.list, argv[0].as.list->items[i]);
        }
        return out;
    }
    if (strcmp(method, "enumerate") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < xs->len; ++i) {
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, "index", pv_int(i));
            pv_rec_set_mut(rec.as.rec, "value", xs->items[i]);
            pv_list_push_mut(out.as.list, rec);
        }
        return out;
    }
    if (strcmp(method, "zip") == 0) {
        prpl_val_t out = pv_list_new();
        if (argc >= 1 && argv[0].tag == PV_LIST && argv[0].as.list) {
            int64_t n = xs->len < argv[0].as.list->len ? xs->len : argv[0].as.list->len;
            for (int64_t i = 0; i < n; ++i) {
                prpl_val_t pair = pv_list_new();
                pv_list_push_mut(pair.as.list, xs->items[i]);
                pv_list_push_mut(pair.as.list, argv[0].as.list->items[i]);
                pv_list_push_mut(out.as.list, pair);
            }
        }
        return out;
    }
    if (strcmp(method, "min") == 0 || strcmp(method, "max") == 0) {
        if (xs->len == 0) return pv_null();
        bool find_min = (strcmp(method, "min") == 0);
        prpl_val_t best = xs->items[0];
        for (int64_t i = 1; i < xs->len; ++i) {
            int cmp = pv_cmp_raw(xs->items[i], best);
            if ((find_min && cmp < 0) || (!find_min && cmp > 0)) best = xs->items[i];
        }
        return best;
    }
    if (strcmp(method, "join") == 0) {
        const char *sep = argc >= 1 ? pv_to_str(argv[0]) : "";
        prpl_sbuf_t sb = { NULL, 0, 0 };
        for (int64_t i = 0; i < xs->len; ++i) {
            if (i > 0) sb_append(&sb, sep);
            pv_fmt_into(&sb, xs->items[i], false);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    if ((strcmp(method, "contains") == 0 || strcmp(method, "includes") == 0) && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) if (pv_eq_raw(xs->items[i], argv[0])) return pv_bool(true);
        return pv_bool(false);
    }
    if (strcmp(method, "index_of") == 0 && argc >= 1) {
        for (int64_t i = 0; i < xs->len; ++i) if (pv_eq_raw(xs->items[i], argv[0])) return pv_int(i);
        return pv_int(-1);
    }
    if (strcmp(method, "sum") == 0) return pv_builtin("sum", 1, &recv, line);
    return pv_null();
}

static prpl_val_t pv_method_text(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "len") == 0 || strcmp(method, "byte_len") == 0 || strcmp(method, "is_empty") == 0
        || strcmp(method, "chars") == 0 || strcmp(method, "lines") == 0) {
        return pv_attr(recv, method);
    }
    if (strcmp(method, "upper") == 0) {
        char *c = prpl_rt_strdup(recv.as.s);
        for (char *p = c; *p; ++p) if (*p >= 'a' && *p <= 'z') *p = (char)(*p - 32);
        return pv_text(c);
    }
    if (strcmp(method, "lower") == 0) {
        char *c = prpl_rt_strdup(recv.as.s);
        for (char *p = c; *p; ++p) if (*p >= 'A' && *p <= 'Z') *p = (char)(*p + 32);
        return pv_text(c);
    }
    if (strcmp(method, "trim") == 0) {
        const char *s = recv.as.s;
        while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
        size_t l = strlen(s);
        while (l > 0 && (s[l - 1] == ' ' || s[l - 1] == '\t' || s[l - 1] == '\n' || s[l - 1] == '\r')) l--;
        char *out = (char *)prpl_rt_alloc(l + 1);
        memcpy(out, s, l); out[l] = '\0';
        return pv_text(out);
    }
    if ((strcmp(method, "contains") == 0 || strcmp(method, "includes") == 0) && argc >= 1) {
        return pv_bool(strstr(recv.as.s, pv_to_str(argv[0])) != NULL);
    }
    if (strcmp(method, "starts_with") == 0 && argc >= 1) {
        const char *pre = pv_to_str(argv[0]);
        return pv_bool(strncmp(recv.as.s, pre, strlen(pre)) == 0);
    }
    if (strcmp(method, "ends_with") == 0 && argc >= 1) {
        const char *suf = pv_to_str(argv[0]);
        size_t sl = strlen(recv.as.s), sufl = strlen(suf);
        return pv_bool(sufl <= sl && strcmp(recv.as.s + sl - sufl, suf) == 0);
    }
    if (strcmp(method, "split") == 0 && argc >= 1) {
        return pv_text_split_raw(recv.as.s, pv_to_str(argv[0]));
    }
    if (strcmp(method, "replace") == 0 && argc >= 2) {
        return pv_text_replace(recv.as.s, pv_to_str(argv[0]), pv_to_str(argv[1]));
    }
    if (strcmp(method, "slice") == 0) {
        int64_t len = (int64_t)prpl_utf8_len(recv.as.s);
        int64_t lo = (argc >= 1 && argv[0].tag == PV_INT) ? pv_resolve_slice_bound(argv[0].as.i, len) : 0;
        int64_t hi = (argc >= 2 && argv[1].tag == PV_INT) ? pv_resolve_slice_bound(argv[1].as.i, len) : len;
        if (hi < lo) hi = lo;
        const unsigned char *p = (const unsigned char *)recv.as.s;
        int64_t ci = 0;
        const char *s_ptr = recv.as.s;
        const char *e_ptr = recv.as.s;
        while (*p) {
            if (ci == lo) s_ptr = (const char *)p;
            if (ci == hi) { e_ptr = (const char *)p; break; }
            size_t clen = 1;
            if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
            else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
            else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
            p += clen; ci++;
            e_ptr = (const char *)p;
        }
        if (ci == lo) s_ptr = (const char *)p;
        if (lo >= len) return pv_text("");
        size_t n = (size_t)(e_ptr - s_ptr);
        char *out = (char *)prpl_rt_alloc(n + 1);
        memcpy(out, s_ptr, n); out[n] = '\0';
        return pv_text(out);
    }
    if (strcmp(method, "repeat") == 0) {
        int64_t n = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        if (n > 100000) n = 100000;
        size_t sl = strlen(recv.as.s);
        prpl_sbuf_t sb = { NULL, 0, 0 };
        for (int64_t i = 0; i < n; ++i) sb_append_n(&sb, recv.as.s, sl);
        return pv_text(sb.data ? sb.data : "");
    }
    if (strcmp(method, "chunks") == 0) {
        int64_t n = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 1;
        prpl_val_t out = pv_list_new();
        const unsigned char *p = (const unsigned char *)recv.as.s;
        while (*p) {
            const unsigned char *start = p;
            int64_t cnt = 0;
            while (*p && cnt < n) {
                size_t clen = 1;
                if ((*p & 0xE0u) == 0xC0u && p[1]) clen = 2;
                else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) clen = 3;
                else if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3]) clen = 4;
                p += clen;
                cnt++;
            }
            size_t bytes = (size_t)(p - start);
            char *buf = (char *)prpl_rt_alloc(bytes + 1);
            memcpy(buf, start, bytes);
            buf[bytes] = '\0';
            pv_list_push_mut(out.as.list, pv_text(buf));
        }
        return out;
    }
    if (strcmp(method, "reverse") == 0) {
        prpl_val_t chars = pv_attr(recv, "chars");
        prpl_sbuf_t sb = { NULL, 0, 0 };
        if (chars.tag == PV_LIST && chars.as.list) {
            for (int64_t i = chars.as.list->len - 1; i >= 0; --i) sb_append(&sb, chars.as.list->items[i].as.s);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    return pv_null();
}

static prpl_val_t pv_method(prpl_val_t recv, const char *method, int argc, const prpl_val_t *argv, int line) {
    if (recv.tag == PV_LIST && recv.as.list) return pv_method_list(recv, method, argc, argv, line);
    if (recv.tag == PV_TEXT) return pv_method_text(recv, method, argc, argv);
    if (recv.tag == PV_INT) {
        if (strcmp(method, "abs") == 0) return pv_attr(recv, "abs");
        if (strcmp(method, "min") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
            return pv_int(recv.as.i < argv[0].as.i ? recv.as.i : argv[0].as.i);
        }
        if (strcmp(method, "max") == 0 && argc >= 1 && argv[0].tag == PV_INT) {
            return pv_int(recv.as.i > argv[0].as.i ? recv.as.i : argv[0].as.i);
        }
        if (strcmp(method, "clamp") == 0 && argc >= 2) {
            int64_t x = recv.as.i;
            if (x < argv[0].as.i) x = argv[0].as.i;
            if (x > argv[1].as.i) x = argv[1].as.i;
            return pv_int(x);
        }
        if (strcmp(method, "to_text") == 0) return pv_text(pv_to_str(recv));
        if (strcmp(method, "to_float") == 0) return pv_float((double)recv.as.i);
    }
    if (recv.tag == PV_FLOAT) {
        if (strcmp(method, "abs") == 0) return pv_float(fabs(recv.as.f));
        if (strcmp(method, "floor") == 0) return pv_int((int64_t)floor(recv.as.f));
        if (strcmp(method, "ceil") == 0) return pv_int((int64_t)ceil(recv.as.f));
        if (strcmp(method, "round") == 0) return pv_int((int64_t)llround(recv.as.f));
        if (strcmp(method, "sqrt") == 0) return pv_float(sqrt(recv.as.f));
        if (strcmp(method, "min") == 0 && argc >= 1) {
            double o = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            return pv_float(recv.as.f < o ? recv.as.f : o);
        }
        if (strcmp(method, "max") == 0 && argc >= 1) {
            double o = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            return pv_float(recv.as.f > o ? recv.as.f : o);
        }
        if (strcmp(method, "clamp") == 0 && argc >= 2) {
            double x = recv.as.f;
            double lo = argv[0].tag == PV_FLOAT ? argv[0].as.f : (double)argv[0].as.i;
            double hi = argv[1].tag == PV_FLOAT ? argv[1].as.f : (double)argv[1].as.i;
            if (x < lo) x = lo;
            if (x > hi) x = hi;
            return pv_float(x);
        }
        if (strcmp(method, "to_int") == 0) return pv_int((int64_t)recv.as.f);
        if (strcmp(method, "to_text") == 0) return pv_text(pv_to_str(recv));
    }
    if (recv.tag == PV_BOOL) {
        if (strcmp(method, "to_int") == 0) return pv_int(recv.as.b ? 1 : 0);
        if (strcmp(method, "to_text") == 0) return pv_text(recv.as.b ? "true" : "false");
    }
    if (recv.tag == PV_REC && recv.as.rec) {
        if (strcmp(method, "keys") == 0) return pv_attr(recv, "keys");
        if (strcmp(method, "values") == 0) return pv_attr(recv, "values");
        if (strcmp(method, "entries") == 0) {
            prpl_val_t out = pv_list_new();
            for (int64_t i = 0; i < recv.as.rec->len; ++i) {
                prpl_val_t ent = pv_rec_new();
                pv_rec_set_mut(ent.as.rec, "key", pv_text(recv.as.rec->entries[i].key));
                pv_rec_set_mut(ent.as.rec, "value", recv.as.rec->entries[i].val);
                pv_list_push_mut(out.as.list, ent);
            }
            return out;
        }
        if (strcmp(method, "has") == 0 && argc >= 1) {
            const char *k = pv_to_str(argv[0]);
            for (int64_t i = 0; i < recv.as.rec->len; ++i) if (strcmp(recv.as.rec->entries[i].key, k) == 0) return pv_bool(true);
            return pv_bool(false);
        }
        if (strcmp(method, "get") == 0 && argc >= 1) {
            prpl_val_t f = pv_rec_get_field(recv, pv_to_str(argv[0]));
            return (f.tag == PV_NULL && argc >= 2) ? argv[1] : f;
        }
        if (strcmp(method, "merge") == 0 && argc >= 1) {
            prpl_val_t out = pv_clone(recv);
            pv_rec_spread_mut(out.as.rec, argv[0]);
            return out;
        }
    }
    return pv_null();
}
"#;
