#ifndef PRPL_BUFFER_V1_H
#define PRPL_BUFFER_V1_H
#include <stdint.h>
#if defined(PRPL_EXPORT)
#define PRPL_BUFFER_API PRPL_EXPORT
#else
#define PRPL_BUFFER_API
#endif

/* One native-endian CPU axis. All distances are bytes, count is in elements. */
enum {
    PRPL_V1_I64 = 1,
    PRPL_V1_F64,
    PRPL_V1_U8,
    PRPL_V1_UTF8,
    PRPL_V1_I32,
    PRPL_V1_I8,
    PRPL_V1_U32,
    PRPL_V1_F32
};
enum {
    PRPL_VIEW_ABI_VERSION = 1,
    PRPL_VIEW_I8 = PRPL_V1_I8,
    PRPL_VIEW_U8 = PRPL_V1_U8,
    PRPL_VIEW_I32 = PRPL_V1_I32,
    PRPL_VIEW_U32 = PRPL_V1_U32,
    PRPL_VIEW_F32 = PRPL_V1_F32,
    PRPL_VIEW_I64 = PRPL_V1_I64,
    PRPL_VIEW_F64 = PRPL_V1_F64
};
enum { PRPL_V1_READ_ONLY = 1 };
enum { PRPL_OWN_BORROW_RO = 1, PRPL_OWN_BORROW_RW = 2 };
enum { PRPL_V1_NO_COPY = 0, PRPL_V1_ALLOW_COPY, PRPL_V1_FORCE_COPY };
enum {
    PRPL_V1_OK = 0,
    PRPL_V1_COPIED,
    PRPL_V1_INVALID,
    PRPL_V1_BOUNDS,
    PRPL_V1_ALIGNMENT,
    PRPL_V1_ENCODING,
    PRPL_V1_STATE,
    PRPL_V1_ALLOCATION,
    PRPL_V1_FAULT,
    PRPL_V1_FAULT_OVERFLOW,
    PRPL_V1_FAULT_DIV_ZERO,
    PRPL_V1_FAULT_INDEX,
    PRPL_V1_FAULT_OOM,
    PRPL_V1_OWNERSHIP,
    PRPL_V1_EPOCH,
    PRPL_V1_ALIAS,
    PRPL_V1_CAPACITY,
    PRPL_V1_VERSION
};

typedef uint32_t prpl_status_t;
typedef prpl_status_t prpl_status;

typedef struct {
    uint64_t epoch;
    uint32_t depth;
    uint32_t active;
} prpl_scope_t;

typedef struct {
    uint32_t version;
    uint32_t kind;
    uint32_t ownership;
    uint32_t align;
    uint64_t epoch;
    uint64_t bytes;
    uint64_t offset;
    uint64_t count;
    int64_t stride;
    void *base;
} prpl_view;

typedef struct {
    uint32_t version;
    uint32_t kind;
    uint32_t flags;
    uint32_t reserved;
    uint64_t bytes;
    uint64_t offset;
    uint64_t count;
    int64_t stride;
    void *base;
} prpl_layout_v1;

typedef struct {
    prpl_layout_v1 layout;
    struct prpl_backing_v1 *owner;
} prpl_buffer_v1;

typedef void (*prpl_drop_v1)(void *context);

/* Zero-initialize outputs. Do not copy a live handle by value or modify its fields.
 * OK takes responsibility for the supplied drop callback. COPIED leaves the
 * source with its caller. Errors leave both owners unchanged. A borrowed
 * external allocation must stay valid and stable until its callback runs. */
PRPL_BUFFER_API uint32_t prpl_buffer_import_v1(const prpl_layout_v1 *layout, void *context,
                                               prpl_drop_v1 drop, uint32_t policy,
                                               prpl_buffer_v1 *out);
PRPL_BUFFER_API uint32_t prpl_buffer_clone_v1(const prpl_buffer_v1 *source, prpl_buffer_v1 *out);
PRPL_BUFFER_API uint32_t prpl_buffer_move_v1(prpl_buffer_v1 *source, prpl_buffer_v1 *out);
PRPL_BUFFER_API uint32_t prpl_buffer_release_v1(prpl_buffer_v1 *buffer);
/* Move a live Arrow record batch of signed 64-bit columns. The schema stays
 * with the producer. Release only the returned batch on success. */
struct ArrowArray;
struct ArrowSchema;
PRPL_BUFFER_API uint32_t prpl_arrow_transfer_v1(struct ArrowArray *batch,
                                                const struct ArrowSchema *schema,
                                                struct ArrowArray *out);
PRPL_BUFFER_API prpl_status prpl_scope_begin_v1(prpl_scope_t *scope);
PRPL_BUFFER_API prpl_status prpl_scope_end_v1(prpl_scope_t *scope);
#if !defined(PRPL_EXPORT)
static inline prpl_status prpl_scope_begin(prpl_scope_t *scope) {
    return prpl_scope_begin_v1(scope);
}
static inline prpl_status prpl_scope_end(prpl_scope_t *scope) { return prpl_scope_end_v1(scope); }
#endif
PRPL_BUFFER_API prpl_status prpl_view_validate(const prpl_view *view, bool writable);
PRPL_BUFFER_API bool prpl_views_alias(const prpl_view *a, const prpl_view *b);
PRPL_BUFFER_API uint64_t prpl_arrow_releases_v1(void);
#undef PRPL_BUFFER_API
#endif
