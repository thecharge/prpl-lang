#ifndef PRPL_PRIMITIVE_VIEW_H
#define PRPL_PRIMITIVE_VIEW_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* PROPOSED reference ABI, not a released PRPL ABI. Native pointers never serialized.
 * The caller must supply a live, stable backing allocation of exactly declared extent.
 * A production runtime must validate owner/generation/pin before granting this view. */
enum { P_OK = 0, P_INVALID = 1, P_BOUNDS = 2, P_ALIGN = 3, P_ALIAS = 4, P_CAPACITY = 5 };
enum { P_I8 = 1, P_I32 = 2, P_F32 = 3, P_U32 = 4, P_I64 = 5 };
enum { P_READONLY = 1 };
typedef struct {
    uint32_t version, kind, flags, reserved;
    uint64_t bytes, offset, count;
    int64_t stride;
    const void *base;
} p_view;
typedef struct {
    uint64_t low, high;
} p_range; /* half-open byte offsets */
uint32_t p_validate(const p_view *v, p_range *out);
uint32_t p_dot_i8(const p_view *a, const p_view *b, int32_t *out);
uint32_t p_filter_positive(const p_view *a, const p_view *dest, uint64_t *written);
uint32_t p_transform_weights(const p_view *a, const p_view *dest, uint64_t *written);
uint32_t p_admit_body(uint64_t received, uint64_t chunk, uint64_t declared, uint64_t budget,
                      uint64_t *next);
#ifdef __cplusplus
}
#endif
#endif
