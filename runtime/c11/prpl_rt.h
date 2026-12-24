/* PRPL Production C11 Runtime Library (libprpl_rt, MIT License)
 * Covers Tasks 8.1 through 8.10: owner table, unified 32/64-bit granule
 * pointers, portable IEEE 754 math, tree & segregated slab allocators,
 * NO_SPILL wipe, isolated arenas, CLOCK spill & incremental compaction,
 * mem.limit, Ring<T>, MVCC Board<T>, work-stealing/pinned schedulers,
 * Linux Landlock+seccomp sandbox, and hardware-speed OTel.
 */
#ifndef PRPL_RT_H
#define PRPL_RT_H

#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- 8.1 Owner Table, Granule Pointers, Portable Math & Stack Guard ---- */

typedef enum prpl_backend_kind_t {
    PRPL_BACKEND_AUTO = 0,
    PRPL_BACKEND_TREE = 1,
    PRPL_BACKEND_SLAB = 2
} prpl_backend_kind_t;

typedef enum prpl_spill_policy_t {
    PRPL_SPILL_ALLOW = 0,
    PRPL_SPILL_FORBID = 1
} prpl_spill_policy_t;

typedef enum prpl_isolation_mode_t {
    PRPL_ISOLATION_SHARED = 0,
    PRPL_ISOLATION_ARENA = 1
} prpl_isolation_mode_t;

typedef struct prpl_owner_entry_t {
    uint16_t pkg_id;
    prpl_backend_kind_t backend_kind;
    prpl_spill_policy_t spill_policy;
    prpl_isolation_mode_t isolation_mode;
    uint64_t allocated_bytes;
} prpl_owner_entry_t;

#define PRPL_MAX_OWNERS 256u
#define PRPL_GRANULE_SHIFT 4u

/* Unified 64-bit granule slot-offset pointer (S-MEM-13). */
typedef uint64_t prpl_gptr_t;
/* Compact 32-bit granule slot-offset pointer (S-MEM-12: 16-bit slot + 16-bit granule offset). */
typedef uint32_t prpl_gptr32_t;

prpl_gptr_t prpl_gptr_pack(uint32_t slot_id, uint32_t byte_offset);
uint32_t prpl_gptr_slot(prpl_gptr_t p);
uint32_t prpl_gptr_offset(prpl_gptr_t p);

prpl_gptr32_t prpl_gptr32_pack(uint16_t slot_id, uint32_t byte_offset);
uint16_t prpl_gptr32_slot(prpl_gptr32_t p);
uint32_t prpl_gptr32_offset(prpl_gptr32_t p);

uint8_t prpl_owner_hash7(uint16_t pkg_id);

void prpl_owner_table_reset(void);
uint16_t prpl_owner_register(prpl_backend_kind_t backend, prpl_spill_policy_t spill_policy,
                             prpl_isolation_mode_t isolation_mode);
const prpl_owner_entry_t *prpl_owner_get(uint16_t pkg_id);
void prpl_owner_add_bytes(uint16_t pkg_id, uint64_t bytes);
void prpl_owner_sub_bytes(uint16_t pkg_id, uint64_t bytes);

/* Portable IEEE 754 math + canonical NaN + total-order sort (Task 8.1). */
double prpl_canon_nan(double x);
double prpl_sqrt_f64(double x);
double prpl_pow_f64(double base, double exp);
int prpl_total_cmp_f64(double a, double b);
void prpl_sort_f64(double *vals, size_t n);

/* Volatile zero-wipe (cannot be optimized out by compiler, Task 8.4). */
void prpl_volatile_zero(void *ptr, size_t n);

/* Sync recursion stack-depth guard (Task 8.1). */
bool prpl_stack_enter(uint32_t *depth, uint32_t max_depth);
void prpl_stack_leave(uint32_t *depth);

/* ---- 8.2 & 8.4 Tree Arena Allocator, Isolated Arenas & Pool/@pin ---- */

#ifdef CBMC
#define PRPL_TREE_PAGE_SIZE 32u
#else
#define PRPL_TREE_PAGE_SIZE 65536u
#endif

typedef struct prpl_tree_page_t {
    struct prpl_tree_page_t *next;
    size_t used;
    size_t cap;
    bool hardened;
    _Alignas(16) uint8_t data[PRPL_TREE_PAGE_SIZE];
} prpl_tree_page_t;

typedef struct prpl_tree_region_t {
    uint16_t owner_pkg_id;
    prpl_tree_page_t *head;
    prpl_tree_page_t *tail;
    size_t page_count;
    size_t total_bytes;
} prpl_tree_region_t;

void prpl_tree_init(prpl_tree_region_t *reg, uint16_t owner_pkg_id);
void *prpl_tree_alloc(prpl_tree_region_t *reg, size_t size);
void prpl_tree_adopt(prpl_tree_region_t *parent, prpl_tree_region_t *child);
void prpl_tree_reset(prpl_tree_region_t *reg);
void prpl_tree_free(prpl_tree_region_t *reg);

/* Fixed-slot std/pool & @pin manual memory (S-MEM-8). */
typedef struct prpl_pool_t {
    uint8_t *buf;
    uint8_t *used;
    uint8_t *pinned;
    size_t slot_size;
    size_t capacity;
} prpl_pool_t;

bool prpl_pool_init(prpl_pool_t *pool, size_t slot_size, size_t capacity);
void *prpl_pool_acquire(prpl_pool_t *pool);
bool prpl_pool_pin(prpl_pool_t *pool, void *ptr, bool pin);
bool prpl_pool_is_pinned(const prpl_pool_t *pool, const void *ptr);
bool prpl_pool_release(prpl_pool_t *pool, void *ptr);
void prpl_pool_destroy(prpl_pool_t *pool);

/* ---- 8.3 & 8.5 Slab Allocator, SIMD Control Bytes & CLOCK Spill ---- */

typedef enum prpl_slot_state_t {
    PRPL_SLOT_EMPTY = 0x00u,
    PRPL_SLOT_LIVE = 0x40u,
    PRPL_SLOT_PINNED = 0x80u,
    PRPL_SLOT_SPILLED = 0xC0u
} prpl_slot_state_t;

#ifdef CBMC
#define PRPL_SLAB_MAX_SLOTS 16u
#define PRPL_SLAB_SLOT_BYTES 256u
#define PRPL_SLAB_PAUSE_SAMPLES 4u
#else
#define PRPL_SLAB_MAX_SLOTS 128u
#define PRPL_SLAB_SLOT_BYTES 256u
#define PRPL_SLAB_PAUSE_SAMPLES 128u
#endif
#define PRPL_SLAB_SIZE_CLASSES 5u

typedef struct prpl_slab_t {
    uint8_t ctrl[PRPL_SLAB_MAX_SLOTS];
    uint8_t owner_hash7[PRPL_SLAB_MAX_SLOTS];
    uint8_t ref_bit[PRPL_SLAB_MAX_SLOTS];
    uint8_t size_class[PRPL_SLAB_MAX_SLOTS];
    uint16_t owner_pkg[PRPL_SLAB_MAX_SLOTS];
    uint32_t region_id[PRPL_SLAB_MAX_SLOTS];
    bool region_paused[PRPL_SLAB_MAX_SLOTS];
    uint16_t handle_to_slot[PRPL_SLAB_MAX_SLOTS];
    uint16_t slot_to_handle[PRPL_SLAB_MAX_SLOTS];
    uint8_t handle_active[PRPL_SLAB_MAX_SLOTS];
    uint32_t generation[PRPL_SLAB_MAX_SLOTS];
    uint8_t data[PRPL_SLAB_MAX_SLOTS][PRPL_SLAB_SLOT_BYTES];
    size_t ram_budget_bytes;
    size_t live_ram_bytes;
    size_t clock_hand;
    int spill_fd;
    char spill_path[256];
    uint64_t spill_events;
    uint64_t reload_events;
    uint64_t compact_moves;
    uint64_t max_pause_ns;
    uint64_t pause_samples_ns[PRPL_SLAB_PAUSE_SAMPLES];
    size_t pause_sample_count;
} prpl_slab_t;

uint8_t prpl_slab_size_class(size_t bytes);
size_t prpl_slab_class_bytes(uint8_t cls);
uint16_t prpl_slab_probe_scalar(const uint8_t ctrl16[16], uint8_t want_state);
uint16_t prpl_slab_probe_simd(const uint8_t ctrl16[16], uint8_t want_state);
prpl_backend_kind_t prpl_select_backend(size_t avg_alloc_bytes, bool long_lived);

bool prpl_slab_init(prpl_slab_t *slab, size_t ram_budget_bytes, const char *spill_path);
/* Nonnegative handles are opaque and valid until their region is released.
   The low bits address the indirection table, not a physical slot. */
int prpl_slab_alloc(prpl_slab_t *slab, uint16_t owner_pkg, uint32_t region_id, const void *payload,
                    size_t len, bool pinned);
void prpl_slab_pause_region(prpl_slab_t *slab, uint32_t region_id);
bool prpl_slab_read(prpl_slab_t *slab, int slot_idx, void *out_buf, size_t len);
size_t prpl_slab_compact_step(prpl_slab_t *slab, size_t max_moves);
/* Lower quantile of the latest PRPL_SLAB_PAUSE_SAMPLES successful operations. */
uint64_t prpl_slab_pause_percentile_ns(const prpl_slab_t *slab, unsigned pct_x10);
void prpl_slab_free_region(prpl_slab_t *slab, uint32_t region_id);
void prpl_slab_destroy(prpl_slab_t *slab);

/* ---- 8.6 Zero-Storage mem.limit, Flat Ring<T>, and MVCC Board<T> ---- */

typedef enum prpl_mem_status_t {
    PRPL_MEM_OK = 0,
    PRPL_MEM_ERR_FULL = 1,
    PRPL_MEM_FAULT_F008 = 2
} prpl_mem_status_t;

typedef struct prpl_mem_limit_t {
    uint64_t limit_bytes;
    _Atomic uint64_t used_bytes;
    bool zero_storage;
} prpl_mem_limit_t;

bool prpl_mem_limit_charge(prpl_mem_limit_t *lim, uint64_t bytes);
prpl_mem_status_t prpl_mem_limit_charge_checked(prpl_mem_limit_t *lim, uint64_t bytes,
                                                bool has_error_handler);
void prpl_mem_limit_release(prpl_mem_limit_t *lim, uint64_t bytes);

typedef struct prpl_ring_i64_t {
    int64_t *buf;
    size_t cap;
    size_t head;
    size_t len;
} prpl_ring_i64_t;

bool prpl_ring_init(prpl_ring_i64_t *r, size_t cap);
void prpl_ring_push(prpl_ring_i64_t *r, int64_t val);
bool prpl_ring_pop(prpl_ring_i64_t *r, int64_t *out);
bool prpl_ring_get(const prpl_ring_i64_t *r, size_t index, int64_t *out);
void prpl_ring_destroy(prpl_ring_i64_t *r);

#ifdef CBMC
#define PRPL_BOARD_MAX_VERSIONS 4u
#define PRPL_BOARD_MAX_KEYS 4u
#else
#define PRPL_BOARD_MAX_VERSIONS 32u
#define PRPL_BOARD_MAX_KEYS 16u
#endif

#include "prpl_board_core.h"

typedef prpl_board_slot prpl_board_kv_t;
typedef struct prpl_board_t {
    uint64_t version;
    prpl_board_kv_t snaps[PRPL_BOARD_MAX_VERSIONS][PRPL_BOARD_MAX_KEYS];
} prpl_board_t;

typedef struct prpl_board_write_t {
    size_t round_idx;
    const char *key;
    int64_t val;
} prpl_board_write_t;

void prpl_board_init(prpl_board_t *b);
uint64_t prpl_board_put(prpl_board_t *b, const char *key, int64_t val);
bool prpl_board_get_at(const prpl_board_t *b, uint64_t ver, const char *key, int64_t *out);
int64_t prpl_board_get_or_make(prpl_board_t *b, const char *key, int64_t (*maker)(void *ctx),
                               void *ctx);
uint64_t prpl_board_commit_cap(prpl_board_t *b, const prpl_board_write_t *writes, size_t count);

/* ---- 8.7 Schedulers, Structured cap Cancellation & 4,096-Chunk Tree Sum ---- */

typedef enum prpl_sched_mode_t {
    PRPL_SCHED_WORK_STEALING = 0,
    PRPL_SCHED_PINNED = 1
} prpl_sched_mode_t;

typedef double (*prpl_cap_round_fn_t)(size_t round_idx, void *ctx);

bool prpl_cap_parallel_map(size_t rounds, size_t workers, prpl_sched_mode_t mode,
                           prpl_cap_round_fn_t fn, void *ctx, double *ordered_out);
double prpl_tree_sum_f64(const double *vals, size_t n);
void prpl_unwind_defer_mask(uint64_t *defer_mask, void (*cleanup)(int bit, void *ctx), void *ctx);

/* ---- 8.8 Linux OS Capability Sandboxing (Landlock + seccomp-bpf) ---- */

typedef struct prpl_sandbox_caps_t {
    bool allow_net;
    bool allow_exec;
    bool allow_fs_write;
} prpl_sandbox_caps_t;

int prpl_sandbox_apply_linux(prpl_sandbox_caps_t caps);

/* ---- 8.9 Hardware-Speed OpenTelemetry (0 ns Off, Lock-Free SPSC Ring) ---- */

typedef enum prpl_otel_mode_t {
    PRPL_OTEL_OFF = 0,
    PRPL_OTEL_FILE = 1,
    PRPL_OTEL_STREAM = 2
} prpl_otel_mode_t;

#define PRPL_OTEL_RING_CAP 256u
#define PRPL_OTEL_MAX_INTERNED 64u

typedef struct prpl_otel_span_rec_t {
    uint32_t span_id;
    uint64_t start_ticks;
    uint64_t end_ticks;
} prpl_otel_span_rec_t;

typedef struct prpl_otel_ring_t {
    prpl_otel_mode_t mode;
    _Atomic uint32_t head;
    _Atomic uint32_t tail;
    _Atomic uint64_t dropped_spans;
    const char *span_names[PRPL_OTEL_MAX_INTERNED];
    uint32_t span_name_count;
    prpl_otel_span_rec_t slots[PRPL_OTEL_RING_CAP];
} prpl_otel_ring_t;

void prpl_otel_init(prpl_otel_ring_t *ring, prpl_otel_mode_t mode);
uint32_t prpl_otel_intern_span(prpl_otel_ring_t *ring, const char *name);
const char *prpl_otel_span_name(const prpl_otel_ring_t *ring, uint32_t span_id);
uint64_t prpl_otel_now_ticks(void);
static inline void prpl_otel_emit_fast(prpl_otel_ring_t *ring, uint32_t span_id,
                                       uint64_t start_ticks, uint64_t end_ticks) {
    if (__builtin_expect(ring->mode == PRPL_OTEL_OFF, 1)) {
        return;
    }
    uint32_t h = atomic_load_explicit(&ring->head, memory_order_relaxed);
    uint32_t t = atomic_load_explicit(&ring->tail, memory_order_acquire);
    if ((h - t) >= PRPL_OTEL_RING_CAP) {
        atomic_fetch_add_explicit(&ring->dropped_spans, 1u, memory_order_relaxed);
        return;
    }
    ring->slots[h & (PRPL_OTEL_RING_CAP - 1u)].span_id = span_id;
    ring->slots[h & (PRPL_OTEL_RING_CAP - 1u)].start_ticks = start_ticks;
    ring->slots[h & (PRPL_OTEL_RING_CAP - 1u)].end_ticks = end_ticks;
    atomic_store_explicit(&ring->head, h + 1u, memory_order_release);
}
size_t prpl_otel_flush_batch(prpl_otel_ring_t *ring, prpl_otel_span_rec_t *out, size_t max_out);
/* Zero-allocation binary OTLP-framed batch encoder (Task 8.9). */
size_t prpl_otel_encode_otlp_batch(const prpl_otel_span_rec_t *recs, size_t count, uint8_t *out_buf,
                                   size_t out_cap);
size_t prpl_otel_flush_file(prpl_otel_ring_t *ring, const char *path);

/* Rich W3C trace-context + OTLP JSON span record (Task 16.3). */
typedef struct prpl_otel_rich_span_t {
    uint64_t trace_hi;
    uint64_t trace_lo;
    uint64_t span_id;
    uint64_t parent_span_id;
    uint64_t start_mono_ns;
    uint64_t end_mono_ns;
    uint64_t start_unix_ns;
    uint64_t end_unix_ns;
    int64_t bytes_in;
    int64_t matches;
    int64_t rss_bytes;
    int64_t rss_peak_bytes;
    uint64_t arena_resets;
    const char *name;
    const char *node_id;
    const char *transport;
} prpl_otel_rich_span_t;

/* Encode one rich span as a single OTLP-compatible JSON line (512 KiB streaming flush safe). */
size_t prpl_otel_encode_otlp_json_line(const prpl_otel_rich_span_t *sp, char *out, size_t out_cap);
bool prpl_otel_flush_otlp_json_file(const prpl_otel_rich_span_t *spans, size_t count,
                                    const char *path, bool append);

#ifdef __cplusplus
}
#endif

#endif /* PRPL_RT_H */
