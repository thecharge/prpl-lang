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
#include <stdarg.h>
#include <stddef.h>

#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/prctl.h>
#endif

#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <immintrin.h>
#elif (defined(__SSE2__) || defined(_M_X64) || defined(_M_AMD64)) &&                               \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <emmintrin.h>
#elif defined(__ARM_NEON) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <arm_neon.h>
#endif

static inline const uint8_t *prpl_memchr_simd(const uint8_t *hay, size_t len, uint8_t needle) {
    size_t i = 0u;
#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m256i vn = _mm256_set1_epi8((char)needle);
    while (i + 32u <= len) {
        __m256i chunk = _mm256_loadu_si256((const __m256i *)(hay + i));
        uint32_t mask = (uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 32u;
    }
#elif defined(__SSE2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m128i vn = _mm_set1_epi8((char)needle);
    while (i + 16u <= len) {
        __m128i chunk = _mm_loadu_si128((const __m128i *)(hay + i));
        uint32_t mask = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 16u;
    }
#endif
    for (; i < len; ++i) {
        if (hay[i] == needle)
            return hay + i;
    }
    return NULL;
}

static inline const uint8_t *prpl_memmem_simd(const uint8_t *hay, size_t hlen, const uint8_t *ned,
                                              size_t nlen) {
    if (nlen == 0u)
        return hay;
    if (nlen > hlen)
        return NULL;
    if (nlen == 1u)
        return prpl_memchr_simd(hay, hlen, ned[0]);
    uint8_t first = ned[0];
    uint8_t last = ned[nlen - 1u];
    size_t limit = hlen - nlen + 1u;
    size_t pos = 0u;
    while (pos < limit) {
        const uint8_t *hit = prpl_memchr_simd(hay + pos, limit - pos, first);
        if (!hit)
            return NULL;
        size_t idx = (size_t)(hit - hay);
        if (hay[idx + nlen - 1u] == last &&
            (nlen <= 2u || memcmp(hay + idx + 1u, ned + 1u, nlen - 2u) == 0)) {
            return hay + idx;
        }
        pos = idx + 1u;
    }
    return NULL;
}

static void prpl_volatile_zero_rt(void *p, size_t n) {
    size_t i = 0;
    if (((uintptr_t)p & 7u) == 0u) {
        volatile uint64_t *vp64 = (volatile uint64_t *)p;
        size_t words = n >> 3;
        for (size_t w = 0; w < words; ++w)
            vp64[w] = 0u;
        i = words << 3;
    }
    volatile uint8_t *vp = (volatile uint8_t *)p;
    for (; i < n; ++i) {
        vp[i] = 0u;
    }
}

#if defined(__has_feature)
#if __has_feature(address_sanitizer)
#define PRPL_ADDRESS_SANITIZED 1
#endif
#endif
#if defined(__SANITIZE_ADDRESS__) || defined(PRPL_ADDRESS_SANITIZED)
#include <sanitizer/asan_interface.h>
#else
#define ASAN_POISON_MEMORY_REGION(p, n) ((void)0)
#define ASAN_UNPOISON_MEMORY_REGION(p, n) ((void)0)
#endif

static PRPL_TLS int64_t g_prpl_live_bytes = 0;
static void pv_mem_account(int64_t bytes);
static void pv_mem_release(int64_t bytes);

static void prpl_charge_raw(size_t n) {
    if (n > (size_t)INT64_MAX - 16u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return;
    }
    pv_mem_account((int64_t)(((n ? n : 1u) + 15u) & ~(size_t)15u));
}
