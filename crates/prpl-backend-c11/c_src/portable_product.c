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
#elif defined(__aarch64__) && defined(__ARM_FEATURE_DOTPROD)
#include <arm_neon.h>
#define PRPL_PRODUCT_KERNEL pv_signed_neon_dotprod
static int64_t pv_signed_neon_dotprod(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t sum = 0;
    while (n >= 16) {
        int64_t count = n > 65536 ? 65536 : n - n % 16;
        int32x4_t acc = vdupq_n_s32(0);
        for (int64_t i = 0; i < count; i += 16) {
            int8x16_t x = vld1q_s8(a + i);
            int8x16_t y = vld1q_s8(b + i);
            acc = vdotq_s32(acc, x, y);
        }
        sum += vaddlvq_s32(acc);
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += (int64_t)a[i] * (int64_t)b[i];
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

/* Lossless i16 -> i32 centered SQ8 dot product and fused Tier-0 popcnt SimHash pre-filter.
 * Centering a[i] - mu[i] yields [-255, 255] which fits losslessly in int16_t.
 * Pairwise i16 * i16 -> i32 sums at most 2 * 255^2 = 130050 per lane; blocks of <= 8192
 * elements keep each int32_t lane strictly below 2^29 (zero signed overflow). */
#if defined(__GNUC__) || defined(__clang__)
#define PRPL_PROD_UNUSED __attribute__((unused))
#else
#define PRPL_PROD_UNUSED
#endif

static PRPL_PROD_UNUSED int64_t pv_centered_sq8_dot_scalar(const int8_t *a, const int8_t *b,
                                                           const int8_t *mu, size_t n) {
    if (a == NULL || b == NULL || mu == NULL)
        return 0;
    int64_t sum = 0;
    for (size_t i = 0; i < n; ++i) {
        int32_t da = (int32_t)a[i] - (int32_t)mu[i];
        int32_t db = (int32_t)b[i] - (int32_t)mu[i];
        sum += (int64_t)da * (int64_t)db;
    }
    return sum;
}

#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <immintrin.h>
__attribute__((target("avx2"))) static PRPL_PROD_UNUSED int64_t
pv_centered_sq8_dot_avx2(const int8_t *a, const int8_t *b, const int8_t *mu, size_t n) {
    if (a == NULL || b == NULL || mu == NULL)
        return 0;
    int64_t sum = 0;
    size_t pos = 0;
    while (n - pos >= 16u) {
        size_t rem = n - pos;
        size_t chunk = rem > 8192u ? 8192u : (rem & ~(size_t)15u);
        __m256i acc = _mm256_setzero_si256();
        for (size_t i = 0; i < chunk; i += 16u) {
            __m128i av = _mm_loadu_si128((const __m128i *)(const void *)(a + pos + i));
            __m128i bv = _mm_loadu_si128((const __m128i *)(const void *)(b + pos + i));
            __m128i mv = _mm_loadu_si128((const __m128i *)(const void *)(mu + pos + i));
            __m256i a16 = _mm256_sub_epi16(_mm256_cvtepi8_epi16(av), _mm256_cvtepi8_epi16(mv));
            __m256i b16 = _mm256_sub_epi16(_mm256_cvtepi8_epi16(bv), _mm256_cvtepi8_epi16(mv));
            acc = _mm256_add_epi32(acc, _mm256_madd_epi16(a16, b16));
        }
        int32_t lanes[8];
        _mm256_storeu_si256((__m256i *)(void *)lanes, acc);
        for (size_t k = 0; k < 8u; ++k)
            sum += (int64_t)lanes[k];
        pos += chunk;
    }
    if (pos < n)
        sum += pv_centered_sq8_dot_scalar(a + pos, b + pos, mu + pos, n - pos);
    return sum;
}
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
#include <arm_neon.h>
static PRPL_PROD_UNUSED int64_t pv_centered_sq8_dot_neon(const int8_t *a, const int8_t *b,
                                                         const int8_t *mu, size_t n) {
    if (a == NULL || b == NULL || mu == NULL)
        return 0;
    int64_t sum = 0;
    size_t pos = 0;
    while (n - pos >= 16u) {
        size_t rem = n - pos;
        size_t chunk = rem > 8192u ? 8192u : (rem & ~(size_t)15u);
        int32x4_t acc = vdupq_n_s32(0);
        for (size_t i = 0; i < chunk; i += 16u) {
            int8x16_t av = vld1q_s8(a + pos + i);
            int8x16_t bv = vld1q_s8(b + pos + i);
            int8x16_t mv = vld1q_s8(mu + pos + i);
            int16x8_t alo = vsubl_s8(vget_low_s8(av), vget_low_s8(mv));
            int16x8_t blo = vsubl_s8(vget_low_s8(bv), vget_low_s8(mv));
            int16x8_t ahi = vsubl_high_s8(av, mv);
            int16x8_t bhi = vsubl_high_s8(bv, mv);
            acc = vmlal_s16(acc, vget_low_s16(alo), vget_low_s16(blo));
            acc = vmlal_high_s16(acc, alo, blo);
            acc = vmlal_s16(acc, vget_low_s16(ahi), vget_low_s16(bhi));
            acc = vmlal_high_s16(acc, ahi, bhi);
        }
        sum += vaddlvq_s32(acc);
        pos += chunk;
    }
    if (pos < n)
        sum += pv_centered_sq8_dot_scalar(a + pos, b + pos, mu + pos, n - pos);
    return sum;
}
#endif

#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <cpuid.h>
static int pv_prod_has_avx2(void) {
    static int cached = -1;
    if (cached < 0) {
        unsigned int eax = 0u, ebx = 0u, ecx = 0u, edx = 0u;
        cached = (__get_cpuid_count(7u, 0u, &eax, &ebx, &ecx, &edx) && ((ebx & (1u << 5)) != 0u))
                     ? 1
                     : 0;
    }
    return cached;
}
#endif

static PRPL_PROD_UNUSED int64_t pv_centered_sq8_dot(const int8_t *a, const int8_t *b,
                                                    const int8_t *mu, size_t n) {
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
    if (pv_prod_has_avx2())
        return pv_centered_sq8_dot_avx2(a, b, mu, n);
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
    return pv_centered_sq8_dot_neon(a, b, mu, n);
#endif
    return pv_centered_sq8_dot_scalar(a, b, mu, n);
}

static PRPL_PROD_UNUSED uint32_t pv_simhash64_hamming(uint64_t a, uint64_t b) {
    uint64_t x = a ^ b;
#if !defined(PRPL_FORCE_SCALAR) && (defined(__GNUC__) || defined(__clang__))
    return (uint32_t)__builtin_popcountll(x);
#else
    x = x - ((x >> 1u) & UINT64_C(0x5555555555555555));
    x = (x & UINT64_C(0x3333333333333333)) + ((x >> 2u) & UINT64_C(0x3333333333333333));
    x = (x + (x >> 4u)) & UINT64_C(0x0F0F0F0F0F0F0F0F);
    return (uint32_t)((x * UINT64_C(0x0101010101010101)) >> 56u);
#endif
}

static PRPL_PROD_UNUSED uint64_t pv_simhash64_sign(const int8_t *v, const int8_t *mu, size_t n) {
    if (v == NULL || mu == NULL)
        return 0u;
    size_t limit = n < 64u ? n : 64u;
    uint64_t sig = 0u;
    for (size_t i = 0; i < limit; ++i) {
        if ((int16_t)v[i] >= (int16_t)mu[i])
            sig |= (UINT64_C(1) << i);
    }
    return sig;
}

static PRPL_PROD_UNUSED size_t pv_simhash_prefilter_centered_sq8(
    const int8_t *query, uint64_t query_sig, const int8_t *mu, const int8_t *candidates,
    const uint64_t *cand_sigs, size_t count, size_t dim, uint32_t max_hamming, size_t *out_indices,
    int64_t *out_dots, size_t max_out) {
    if (query == NULL || mu == NULL || candidates == NULL || cand_sigs == NULL ||
        out_indices == NULL || out_dots == NULL || dim == 0u || max_out == 0u) {
        return 0u;
    }
    size_t kept = 0u;
    for (size_t i = 0; i < count; ++i) {
        if (pv_simhash64_hamming(query_sig, cand_sigs[i]) > max_hamming)
            continue;
        if (kept >= max_out)
            break;
        size_t offset = 0u;
        if (i > SIZE_MAX / dim)
            break;
        offset = i * dim;
        out_indices[kept] = i;
        out_dots[kept] = pv_centered_sq8_dot(query, candidates + offset, mu, dim);
        kept += 1u;
    }
    return kept;
}
