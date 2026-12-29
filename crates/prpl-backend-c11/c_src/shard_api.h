/* Compact C11 runtime ABI header for parallel boxed-function shards. */
#ifndef PRPL_SHARD_API_H
#define PRPL_SHARD_API_H

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <setjmp.h>
#define PRPL_TLS _Thread_local
#else
typedef int jmp_buf[1];
#define setjmp(jb) ((void)(jb), 0)
#define longjmp(jb, v) ((void)(jb), (void)(v))
#define PRPL_TLS
#endif
#include <stdarg.h>
#include <stddef.h>

#if defined(__OPTIMIZE__) && (defined(__GNUC__) || defined(__clang__)) &&                          \
    !defined(PRPL_ADDRESS_SANITIZED) && !defined(__SANITIZE_ADDRESS__)
#define PRPL_INLINE static inline __attribute__((always_inline))
#ifdef __clang__
#define PRPL_MINSIZE __attribute__((minsize))
#else
#define PRPL_MINSIZE
#endif
#else
#define PRPL_INLINE static inline
#define PRPL_MINSIZE
#endif

extern PRPL_TLS int g_prpl_allocation_line;
static inline int prpl_allocation_site(int line) {
    volatile int previous = g_prpl_allocation_line;
    g_prpl_allocation_line = line;
    return previous;
}

typedef struct prpl_owner prpl_owner;
typedef struct prpl_tree_pg prpl_tree_pg_t;
typedef struct prpl_marks prpl_marks;
typedef struct prpl_str_pool prpl_str_pool_t;
typedef struct prpl_col_list prpl_col_list_t;
typedef struct prpl_word prpl_word;
typedef struct prpl_change prpl_change;

typedef struct {
    prpl_tree_pg_t *page;
    size_t used;
    int64_t live;
    prpl_owner *owners;
    int64_t owned;
} prpl_arena_mark_t;

typedef struct {
    prpl_arena_mark_t mark;
} prpl_storage;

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

extern PRPL_TLS prpl_unwind_frame_t *g_prpl_unwind;
extern PRPL_TLS bool g_prpl_in_fault;

#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_CALL_VALUE(...) (g_prpl_in_fault ? pv_null() : (__VA_ARGS__))
#else
#define PRPL_CALL_VALUE(...) (__VA_ARGS__)
#endif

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
        } cl;
    } as;
};

typedef struct {
    int64_t len;
    int64_t capacity;
    int64_t values[];
} prpl_int_buffer;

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
    bool matrix;
    bool wire_items;
    uint8_t packing;
    bool indexed;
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
    int64_t len;
    int64_t cap;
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
    int64_t len;
    int64_t cap;
    prpl_map_index *map;
    prpl_shared_flag shared;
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

typedef struct prpl_scope {
    prpl_storage parent;
    bool borrowed;
    struct prpl_scope *outer;
    prpl_change *changes;
    void (*committed)(void *);
    void *context;
} prpl_scope;

typedef struct {
    const char *name;
    uint64_t span_id;
    uint64_t parent_span_id;
    uint64_t start_mono_ns;
    uint64_t start_unix_ns;
    int64_t bytes_in;
    int64_t matches;
    uint64_t socket_read_ns;
    bool active;
    bool error;
} prpl_otel_span_t;

typedef struct {
    const char *initial;
    char *buf;
    size_t cap;
    size_t len;
    bool active;
} prpl_text_carry;

typedef struct {
    prpl_val_t val;
    prpl_storage storage;
    bool active;
} prpl_val_carry;

typedef struct {
    int argc;
    const prpl_val_t *argv;
    int line;
} pv_builtin_args;

typedef struct {
    prpl_val_t receiver;
    int argc;
    const prpl_val_t *argv;
    int line;
} pv_method_args;

typedef prpl_val_t (*pv_member_fn)(const pv_method_args *);

PRPL_INLINE prpl_val_t pv_null(void) { return (prpl_val_t){.tag = PV_NULL}; }
PRPL_INLINE prpl_val_t pv_int(int64_t x) { return (prpl_val_t){.tag = PV_INT, .as.i = x}; }
PRPL_INLINE prpl_val_t pv_float(double x) { return (prpl_val_t){.tag = PV_FLOAT, .as.f = x}; }
PRPL_INLINE prpl_val_t pv_bool(bool x) { return (prpl_val_t){.tag = PV_BOOL, .as.b = x}; }
PRPL_INLINE prpl_val_t pv_text(const char *s) {
    return (prpl_val_t){.tag = PV_TEXT, .as.s = s ? s : ""};
}
static inline prpl_val_t pv_text_n(const char *s, size_t n) {
    if (n == 0)
        return pv_text("");
    if (n > UINT32_MAX)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_STRING_BUFFER_OVERFLOW, g_prpl_allocation_line);
    return (prpl_val_t){.tag = PV_TEXT, .text_bytes = (uint32_t)n, .as.s = s ? s : ""};
}
static inline size_t pv_text_bytes(prpl_val_t value) {
    return value.text_bytes ? (size_t)value.text_bytes : strlen(value.as.s);
}
#endif
