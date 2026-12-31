#include "view.h"
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

static uint64_t width(uint32_t k) {
    switch (k) {
    case P_I8:
        return 1;
    case P_I32:
    case P_F32:
    case P_U32:
        return 4;
    case P_I64:
        return 8;
    default:
        return 0;
    }
}

static uint64_t abs_stride(int64_t stride) {
    if (stride < 0)
        return (uint64_t)(-(stride + 1)) + 1;
    return (uint64_t)stride;
}

static uint32_t validate_header(const p_view *v, uint64_t *width_out) {
    if (!v || v->version != 2 || v->reserved || (v->flags & ~P_READONLY))
        return P_INVALID;
    uint64_t w = width(v->kind);
    if (!w)
        return P_INVALID;
    if (v->bytes > PTRDIFF_MAX || v->offset > v->bytes)
        return P_BOUNDS;
    *width_out = w;
    return P_OK;
}

static uint32_t validate_span(const p_view *v, uint64_t w, uint64_t stride, p_range *out) {
    if (w > v->bytes - v->offset)
        return P_BOUNDS;
    if (v->stride >= 0) {
        if (v->count - 1 > (v->bytes - v->offset - w) / stride)
            return P_BOUNDS;
        *out = (p_range){v->offset, v->offset + (v->count - 1) * stride + w};
        return P_OK;
    }
    if (v->count - 1 > v->offset / stride)
        return P_BOUNDS;
    *out = (p_range){v->offset - (v->count - 1) * stride, v->offset + w};
    return P_OK;
}

uint32_t p_validate(const p_view *v, p_range *out) {
    if (!out)
        return P_INVALID;
    uint64_t w = 0;
    uint32_t hdr = validate_header(v, &w);
    if (hdr)
        return hdr;
    if (v->count == 0) {
        *out = (p_range){v->offset, v->offset};
        return P_OK;
    }
    if (!v->base)
        return P_INVALID;
    uint64_t stride = abs_stride(v->stride);
    if (stride < w || stride > PTRDIFF_MAX)
        return P_BOUNDS;
    uintptr_t start = (uintptr_t)v->base;
    if (v->bytes > UINTPTR_MAX - start || v->offset > UINTPTR_MAX - start)
        return P_BOUNDS;
    if (start % w || v->offset % w || stride % w)
        return P_ALIGN;
    return validate_span(v, w, stride, out);
}

static const unsigned char *at(const p_view *v, uint64_t i) {
    uint64_t off = v->stride >= 0 ? v->offset + i * (uint64_t)v->stride
                                  : v->offset - i * abs_stride(v->stride);
    return (const unsigned char *)v->base + off;
}

static bool is_safe_alias(const p_view *a, const p_view *dest, p_range ra, p_range rd,
                          bool allow_inplace) {
    if (!a->count || !dest->count)
        return true;
    uintptr_t al = (uintptr_t)a->base + ra.low;
    uintptr_t ah = (uintptr_t)a->base + ra.high;
    uintptr_t dl = (uintptr_t)dest->base + rd.low;
    uintptr_t dh = (uintptr_t)dest->base + rd.high;
    if (!(al < dh && dl < ah))
        return true;
    return allow_inplace && a->base == dest->base && a->offset == dest->offset &&
           a->stride == dest->stride && a->stride > 0;
}

static uint32_t validate_rw_pair(const p_view *a, const p_view *dest, uint32_t kind,
                                 bool allow_inplace) {
    if (!a || !dest || a->kind != kind || dest->kind != kind)
        return P_INVALID;
    if (dest->flags & P_READONLY)
        return P_INVALID;
    p_range ra, rd;
    uint32_t r = p_validate(a, &ra);
    if (r)
        return r;
    r = p_validate(dest, &rd);
    if (r)
        return r;
    if (dest->count < a->count)
        return P_CAPACITY;
    return is_safe_alias(a, dest, ra, rd, allow_inplace) ? P_OK : P_ALIAS;
}

uint32_t p_dot_i8(const p_view *a, const p_view *b, int32_t *out) {
    if (!a || !b || !out || a->kind != P_I8 || b->kind != P_I8 || a->count != b->count ||
        a->count > 4096)
        return P_INVALID;
    p_range ra, rb;
    uint32_t r = p_validate(a, &ra);
    if (r)
        return r;
    r = p_validate(b, &rb);
    if (r)
        return r;
    int32_t sum = 0;
    for (uint64_t i = 0; i < a->count; i++) {
        int8_t x, y;
        memcpy(&x, at(a, i), 1);
        memcpy(&y, at(b, i), 1);
        sum += (int32_t)x * y;
    }
    *out = sum;
    return P_OK;
}

uint32_t p_filter_positive(const p_view *a, const p_view *dest, uint64_t *written) {
    if (!written)
        return P_INVALID;
    uint32_t r = validate_rw_pair(a, dest, P_I32, true);
    if (r)
        return r;
    uint64_t n = 0;
    for (uint64_t i = 0; i < a->count; i++) {
        int32_t v;
        memcpy(&v, at(a, i), 4);
        if (v > 0)
            memcpy((void *)at(dest, n++), &v, 4);
    }
    *written = n;
    return P_OK;
}

uint32_t p_admit_body(uint64_t received, uint64_t chunk, uint64_t declared, uint64_t budget,
                      uint64_t *next) {
    if (!next || declared > budget || received > declared || chunk > declared - received)
        return P_BOUNDS;
    *next = received + chunk;
    return P_OK;
}

uint32_t p_transform_weights(const p_view *a, const p_view *dest, uint64_t *written) {
    if (!written)
        return P_INVALID;
    uint32_t r = validate_rw_pair(a, dest, P_I64, false);
    if (r)
        return r;
    uint64_t n = 0;
    for (uint64_t i = 0; i < a->count; i++) {
        int64_t x;
        memcpy(&x, at(a, i), 8);
        if (x % 4) {
            int64_t y = x % 1024 + 1;
            memcpy((void *)at(dest, n++), &y, 8);
        }
    }
    *written = n;
    return P_OK;
}
