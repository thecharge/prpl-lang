// Portable no_std-safe unboxed fixed-width 128/256/512-bit integer primitives.
// Zero heap allocations; uses __uint128_t on 64-bit hosts with portable carry fallback.
#ifndef PRPL_FIXED_INT_H
#define PRPL_FIXED_INT_H

#include <stdbool.h>
#include <stdint.h>

typedef struct {
    uint64_t lo;
    uint64_t hi;
} prpl_u128_t;

typedef struct {
    uint64_t w[4];
} prpl_u256_t;

typedef struct {
    uint64_t w[8];
} prpl_u512_t;

static inline prpl_u128_t prpl_u128_add_wrap(prpl_u128_t a, prpl_u128_t b) {
#if defined(__SIZEOF_INT128__)
    __uint128_t x = ((__uint128_t)a.hi << 64) | a.lo;
    __uint128_t y = ((__uint128_t)b.hi << 64) | b.lo;
    __uint128_t r = x + y;
    return (prpl_u128_t){(uint64_t)r, (uint64_t)(r >> 64)};
#else
    uint64_t lo = a.lo + b.lo;
    uint64_t carry = lo < a.lo ? 1u : 0u;
    return (prpl_u128_t){lo, a.hi + b.hi + carry};
#endif
}

static inline bool prpl_u256_add_checked(prpl_u256_t a, prpl_u256_t b, prpl_u256_t *out) {
    uint64_t carry = 0;
    for (int i = 0; i < 4; ++i) {
        uint64_t s = a.w[i] + b.w[i];
        uint64_t c1 = s < a.w[i] ? 1u : 0u;
        uint64_t s2 = s + carry;
        uint64_t c2 = s2 < s ? 1u : 0u;
        out->w[i] = s2;
        carry = c1 | c2;
    }
    return carry == 0;
}

static inline bool prpl_u512_add_checked(prpl_u512_t a, prpl_u512_t b, prpl_u512_t *out) {
    uint64_t carry = 0;
    for (int i = 0; i < 8; ++i) {
        uint64_t s = a.w[i] + b.w[i];
        uint64_t c1 = s < a.w[i] ? 1u : 0u;
        uint64_t s2 = s + carry;
        uint64_t c2 = s2 < s ? 1u : 0u;
        out->w[i] = s2;
        carry = c1 | c2;
    }
    return carry == 0;
}

#endif
