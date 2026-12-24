/* Signed-byte dot products for targets with a declared vector baseline.
 * A block contains at most 65536 products. Its absolute sum cannot exceed 2^30.
 * Require explicit opt-in until each target has passed end-to-end comparisons. */
#if defined(PRPL_ENABLE_PACKED_SIMD) && !defined(PRPL_FORCE_SCALAR)
#if defined(__aarch64__) && defined(__ARM_FEATURE_SVE)
#include <arm_sve.h>
#define PRPL_PRODUCT_KERNEL pv_signed_sve
static int64_t pv_signed_sve(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t sum = 0;
    while (n > 0) {
        uint64_t count = n > 65536 ? 65536 : (uint64_t)n;
        svint32_t acc = svdup_s32(0);
        for (uint64_t i = 0; i < count; i += svcntw()) {
            svbool_t active = svwhilelt_b32_u64(i, count);
            svint32_t x = svld1sb_s32(active, a + i);
            svint32_t y = svld1sb_s32(active, b + i);
            acc = svmla_s32_m(active, acc, x, y);
        }
        sum += svaddv_s32(svptrue_b32(), acc);
        a += count;
        b += count;
        n -= (int64_t)count;
    }
    return sum;
}
#elif defined(__aarch64__) && defined(__ARM_NEON)
#include <arm_neon.h>
#define PRPL_PRODUCT_KERNEL pv_signed_neon
static int64_t pv_signed_neon(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t sum = 0;
    while (n >= 16) {
        int64_t count = n > 65536 ? 65536 : n - n % 16;
        int32x4_t acc = vdupq_n_s32(0);
        for (int64_t i = 0; i < count; i += 16) {
            int8x16_t x = vld1q_s8(a + i), y = vld1q_s8(b + i);
            acc = vpadalq_s16(acc, vmull_s8(vget_low_s8(x), vget_low_s8(y)));
            acc = vpadalq_s16(acc, vmull_high_s8(x, y));
        }
        sum += vaddlvq_s32(acc);
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}
#elif defined(__wasm_simd128__)
#include <wasm_simd128.h>
#define PRPL_PRODUCT_KERNEL pv_signed_simd128
static int64_t pv_signed_simd128(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t sum = 0;
    while (n >= 16) {
        int64_t count = n > 65536 ? 65536 : n - n % 16;
        v128_t acc = wasm_i32x4_splat(0);
        for (int64_t i = 0; i < count; i += 16) {
            v128_t x = wasm_v128_load(a + i), y = wasm_v128_load(b + i);
            v128_t lo = wasm_i16x8_extmul_low_i8x16(x, y);
            v128_t hi = wasm_i16x8_extmul_high_i8x16(x, y);
            acc = wasm_i32x4_add(acc, wasm_i32x4_extadd_pairwise_i16x8(lo));
            acc = wasm_i32x4_add(acc, wasm_i32x4_extadd_pairwise_i16x8(hi));
        }
        sum += wasm_i32x4_extract_lane(acc, 0) + wasm_i32x4_extract_lane(acc, 1) +
               wasm_i32x4_extract_lane(acc, 2) + wasm_i32x4_extract_lane(acc, 3);
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}
#endif
#endif
