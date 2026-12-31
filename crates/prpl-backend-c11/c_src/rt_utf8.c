static int pv_utf8_cont(uint8_t b) { return (b & 0xC0) == 0x80; }

static size_t pv_utf8_step_wide(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if ((c & 0xF0) == 0xE0 && i + 2 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2])) {
        uint32_t cp = ((uint32_t)(c & 0x0F) << 12) | ((uint32_t)(buf[i + 1] & 0x3F) << 6) |
                      (uint32_t)(buf[i + 2] & 0x3F);
        return (cp >= 0x800 && (cp < 0xD800 || cp > 0xDFFF)) ? 3 : 0;
    }
    if ((c & 0xF8) == 0xF0 && i + 3 < n && pv_utf8_cont(buf[i + 1]) && pv_utf8_cont(buf[i + 2]) &&
        pv_utf8_cont(buf[i + 3])) {
        uint32_t cp = ((uint32_t)(c & 0x07) << 18) | ((uint32_t)(buf[i + 1] & 0x3F) << 12) |
                      ((uint32_t)(buf[i + 2] & 0x3F) << 6) | (uint32_t)(buf[i + 3] & 0x3F);
        return (cp >= 0x10000 && cp <= 0x10FFFF) ? 4 : 0;
    }
    return 0;
}

static size_t pv_utf8_step(const uint8_t *buf, size_t n, size_t i) {
    uint8_t c = buf[i];
    if (c < 0x80)
        return 1;
    if ((c & 0xE0) == 0xC0 && i + 1 < n && pv_utf8_cont(buf[i + 1]) && c >= 0xC2)
        return 2;
    return pv_utf8_step_wide(buf, n, i);
}

static int pv_utf8_valid_bytes_scalar(const uint8_t *buf, size_t n) {
    if (n == 0u)
        return 1;
    if (buf == NULL)
        return 0;
    for (size_t i = 0; i < n;) {
        size_t step = pv_utf8_step(buf, n, i);
        if (step == 0)
            return 0;
        i += step;
    }
    return 1;
}

#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <immintrin.h>

/* Keiser-Lemire 3-table UTF-8 validation on a 16-byte chunk (SSE4.1/SSSE3 inside AVX2 target). */
__attribute__((target("avx2"))) static inline __m128i pv_utf8_check_block16(__m128i prev,
                                                                            __m128i cur) {
    const __m128i t1 = _mm_setr_epi8(0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
                                     0x01, 0x01, (char)0x82, 0x02, 0x32, 0x4E);
    const __m128i t2 = _mm_setr_epi8((char)0xD3, (char)0x83, 0x03, 0x03, 0x0B, 0x07, 0x07, 0x07,
                                     0x07, 0x07, 0x07, 0x07, 0x07, 0x27, 0x07, 0x07);
    const __m128i t3 =
        _mm_setr_epi8((char)0x86, (char)0x86, (char)0x86, (char)0x86, (char)0x86, (char)0x86,
                      (char)0x86, (char)0x86, (char)0xD5, (char)0x9D, (char)0xAD, (char)0xAD,
                      (char)0x86, (char)0x86, (char)0x86, (char)0x86);
    const __m128i mask0f = _mm_set1_epi8(0x0F);
    const __m128i prev1 = _mm_alignr_epi8(cur, prev, 15);
    const __m128i prev2 = _mm_alignr_epi8(cur, prev, 14);
    const __m128i prev3 = _mm_alignr_epi8(cur, prev, 13);
    const __m128i p1_hi = _mm_and_si128(_mm_srli_epi16(prev1, 4), mask0f);
    const __m128i p1_lo = _mm_and_si128(prev1, mask0f);
    const __m128i cur_hi = _mm_and_si128(_mm_srli_epi16(cur, 4), mask0f);
    const __m128i sc =
        _mm_and_si128(_mm_and_si128(_mm_shuffle_epi8(t1, p1_hi), _mm_shuffle_epi8(t2, p1_lo)),
                      _mm_shuffle_epi8(t3, cur_hi));
    const __m128i is3 = _mm_subs_epu8(prev2, _mm_set1_epi8((char)0xDF));
    const __m128i is4 = _mm_subs_epu8(prev3, _mm_set1_epi8((char)0xEF));
    const __m128i is34 = _mm_or_si128(is3, is4);
    const __m128i must23 =
        _mm_and_si128(_mm_cmpgt_epi8(is34, _mm_setzero_si128()), _mm_set1_epi8(0x01));
    return _mm_xor_si128(sc, must23);
}

__attribute__((target("avx2"))) static inline int pv_utf8_prev_incomplete16(__m128i prev) {
    const __m128i max_valid =
        _mm_setr_epi8((char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF,
                      (char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF, (char)0xFF,
                      (char)0xFF, (char)0xEF, (char)0xDF, (char)0xBF);
    __m128i rem = _mm_subs_epu8(prev, max_valid);
    return !_mm_testz_si128(rem, rem);
}

__attribute__((target("avx2"))) static int pv_utf8_valid_bytes_avx2(const uint8_t *buf, size_t n) {
    __m128i prev = _mm_setzero_si128();
    __m128i err = _mm_setzero_si128();
    size_t pos = 0u;
    while (n - pos >= 64u) {
        __m256i v0 = _mm256_loadu_si256((const __m256i *)(const void *)(buf + pos));
        __m256i v1 = _mm256_loadu_si256((const __m256i *)(const void *)(buf + pos + 32u));
        if (_mm256_movemask_epi8(_mm256_or_si256(v0, v1)) == 0) {
            if (pv_utf8_prev_incomplete16(prev))
                return 0;
            prev = _mm_setzero_si128();
            pos += 64u;
            continue;
        }
        __m128i c0 = _mm256_castsi256_si128(v0);
        __m128i c1 = _mm256_extracti128_si256(v0, 1);
        __m128i c2 = _mm256_castsi256_si128(v1);
        __m128i c3 = _mm256_extracti128_si256(v1, 1);
        err = _mm_or_si128(err, pv_utf8_check_block16(prev, c0));
        err = _mm_or_si128(err, pv_utf8_check_block16(c0, c1));
        err = _mm_or_si128(err, pv_utf8_check_block16(c1, c2));
        err = _mm_or_si128(err, pv_utf8_check_block16(c2, c3));
        prev = c3;
        pos += 64u;
    }
    if (!_mm_testz_si128(err, err))
        return 0;
    if (pos == n)
        return !pv_utf8_prev_incomplete16(prev);
    if (pv_utf8_prev_incomplete16(prev)) {
        size_t back = 1u;
        while (back < 4u && back <= pos && pv_utf8_cont(buf[pos - back]))
            back += 1u;
        if (back > pos)
            return 0;
        pos -= back;
    }
    return pv_utf8_valid_bytes_scalar(buf + pos, n - pos);
}
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
#include <arm_neon.h>

static inline uint8x16_t pv_utf8_check_block16_neon(uint8x16_t prev, uint8x16_t cur) {
    static const uint8_t t1_arr[16] = {0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
                                       0x01, 0x01, 0x01, 0x01, 0x82, 0x02, 0x32, 0x4E};
    static const uint8_t t2_arr[16] = {0xD3, 0x83, 0x03, 0x03, 0x0B, 0x07, 0x07, 0x07,
                                       0x07, 0x07, 0x07, 0x07, 0x07, 0x27, 0x07, 0x07};
    static const uint8_t t3_arr[16] = {0x86, 0x86, 0x86, 0x86, 0x86, 0x86, 0x86, 0x86,
                                       0xD5, 0x9D, 0xAD, 0xAD, 0x86, 0x86, 0x86, 0x86};
    uint8x16_t t1 = vld1q_u8(t1_arr);
    uint8x16_t t2 = vld1q_u8(t2_arr);
    uint8x16_t t3 = vld1q_u8(t3_arr);
    uint8x16_t mask0f = vdupq_n_u8(0x0F);
    uint8x16_t prev1 = vextq_u8(prev, cur, 15);
    uint8x16_t prev2 = vextq_u8(prev, cur, 14);
    uint8x16_t prev3 = vextq_u8(prev, cur, 13);
    uint8x16_t p1_hi = vshrq_n_u8(prev1, 4);
    uint8x16_t p1_lo = vandq_u8(prev1, mask0f);
    uint8x16_t cur_hi = vshrq_n_u8(cur, 4);
    uint8x16_t sc =
        vandq_u8(vandq_u8(vqtbl1q_u8(t1, p1_hi), vqtbl1q_u8(t2, p1_lo)), vqtbl1q_u8(t3, cur_hi));
    uint8x16_t is3 = vqsubq_u8(prev2, vdupq_n_u8(0xDF));
    uint8x16_t is4 = vqsubq_u8(prev3, vdupq_n_u8(0xEF));
    uint8x16_t is34 = vorrq_u8(is3, is4);
    uint8x16_t must23 = vandq_u8(vcgtq_u8(is34, vdupq_n_u8(0)), vdupq_n_u8(0x01));
    return veorq_u8(sc, must23);
}

static inline int pv_utf8_prev_incomplete16_neon(uint8x16_t prev) {
    static const uint8_t lim[16] = {0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                                    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xEF, 0xDF, 0xBF};
    return vmaxvq_u8(vqsubq_u8(prev, vld1q_u8(lim))) != 0;
}

static int pv_utf8_valid_bytes_neon(const uint8_t *buf, size_t n) {
    uint8x16_t prev = vdupq_n_u8(0);
    uint8x16_t err = vdupq_n_u8(0);
    size_t pos = 0u;
    while (n - pos >= 64u) {
        uint8x16_t c0 = vld1q_u8(buf + pos);
        uint8x16_t c1 = vld1q_u8(buf + pos + 16u);
        uint8x16_t c2 = vld1q_u8(buf + pos + 32u);
        uint8x16_t c3 = vld1q_u8(buf + pos + 48u);
        uint8x16_t any = vorrq_u8(vorrq_u8(c0, c1), vorrq_u8(c2, c3));
        if (vmaxvq_u8(any) < 0x80u) {
            if (pv_utf8_prev_incomplete16_neon(prev))
                return 0;
            prev = vdupq_n_u8(0);
            pos += 64u;
            continue;
        }
        err = vorrq_u8(err, pv_utf8_check_block16_neon(prev, c0));
        err = vorrq_u8(err, pv_utf8_check_block16_neon(c0, c1));
        err = vorrq_u8(err, pv_utf8_check_block16_neon(c1, c2));
        err = vorrq_u8(err, pv_utf8_check_block16_neon(c2, c3));
        prev = c3;
        pos += 64u;
    }
    if (vmaxvq_u8(err) != 0)
        return 0;
    if (pos == n)
        return !pv_utf8_prev_incomplete16_neon(prev);
    if (pv_utf8_prev_incomplete16_neon(prev)) {
        size_t back = 1u;
        while (back < 4u && back <= pos && pv_utf8_cont(buf[pos - back]))
            back += 1u;
        if (back > pos)
            return 0;
        pos -= back;
    }
    return pv_utf8_valid_bytes_scalar(buf + pos, n - pos);
}
#endif

#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <cpuid.h>
static int pv_utf8_has_avx2(void) {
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

static int pv_utf8_valid_bytes(const uint8_t *buf, size_t n) {
    if (n == 0u)
        return 1;
    if (buf == NULL)
        return 0;
#if !defined(PRPL_FORCE_SCALAR)
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && defined(__x86_64__) &&                 \
    (defined(__GNUC__) || defined(__clang__))
    if (n >= 64u && pv_utf8_has_avx2())
        return pv_utf8_valid_bytes_avx2(buf, n);
#elif !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) && defined(__ARM_NEON)
    if (n >= 64u)
        return pv_utf8_valid_bytes_neon(buf, n);
#endif
    /* Portable 64-byte SWAR ASCII fast-path before scalar fallback. */
    size_t i = 0u;
    while (n - i >= 64u) {
        uint64_t acc = 0u;
        for (size_t k = 0u; k < 8u; ++k) {
            uint64_t word = 0u;
            memcpy(&word, buf + i + k * 8u, sizeof(word));
            acc |= word;
        }
        if ((acc & UINT64_C(0x8080808080808080)) == 0u) {
            i += 64u;
            continue;
        }
        break;
    }
    return pv_utf8_valid_bytes_scalar(buf + i, n - i);
#else
    return pv_utf8_valid_bytes_scalar(buf, n);
#endif
}
