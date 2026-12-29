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
#elif defined(__ARM_NEON) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    uint8x16_t vn = vdupq_n_u8(needle);
    while (i + 16u <= len) {
        uint8x16_t eq = vceqq_u8(vld1q_u8(hay + i), vn);
        if (vmaxvq_u8(eq) != 0u) {
            for (size_t lane = 0u; lane < 16u; ++lane) {
                if (hay[i + lane] == needle)
                    return hay + i + lane;
            }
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

static inline uint8_t prpl_byte_freq_rank(uint8_t b) {
    /* Lower rank = rarer byte in logs/English text (R12). */
    static const uint8_t k_common[26] = {/* a..z */ 22,
                                         10,
                                         15,
                                         16,
                                         25,
                                         12,
                                         11,
                                         18,
                                         21,
                                         3,
                                         7,
                                         15,
                                         13,
                                         20,
                                         21,
                                         11,
                                         1,
                                         18,
                                         19,
                                         24,
                                         14,
                                         8,
                                         9,
                                         4,
                                         10,
                                         2};
    if (b >= 'a' && b <= 'z')
        return k_common[b - 'a'];
    if (b >= 'A' && b <= 'Z')
        return (uint8_t)(k_common[b - 'A'] / 2u);
    if (b == ' ' || b == '0' || b == '1' || b == '2' || b == '=' || b == '-' || b == ':')
        return 26u;
    return 6u;
}

static inline const uint8_t *prpl_memmem_simd(const uint8_t *hay, size_t hlen, const uint8_t *ned,
                                              size_t nlen) {
    if (nlen == 0u)
        return hay;
    if (nlen > hlen)
        return NULL;
    if (nlen == 1u)
        return prpl_memchr_simd(hay, hlen, ned[0]);
    size_t anchor = 0u;
    uint8_t best_rank = prpl_byte_freq_rank(ned[0]);
    for (size_t i = 1u; i < nlen; ++i) {
        uint8_t r = prpl_byte_freq_rank(ned[i]);
        if (r < best_rank) {
            best_rank = r;
            anchor = i;
        }
    }
    uint8_t needle_byte = ned[anchor];
    uint8_t check_byte = ned[anchor == 0u ? nlen - 1u : 0u];
    size_t check_off = anchor == 0u ? nlen - 1u : 0u;
    size_t limit = hlen - nlen + 1u;
    size_t pos = 0u;
    while (pos < limit) {
        const uint8_t *hit = prpl_memchr_simd(hay + pos + anchor, limit - pos, needle_byte);
        if (!hit)
            return NULL;
        size_t idx = (size_t)(hit - hay) - anchor;
        if (hay[idx + check_off] == check_byte && memcmp(hay + idx, ned, nlen) == 0)
            return hay + idx;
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

#ifdef PRPL_NATIVE_ROOT
#define PRPL_ROOT_TLS PRPL_TLS
#else
#define PRPL_ROOT_TLS static PRPL_TLS
#endif
#if defined(PRPL_NATIVE_ROOT) && defined(__OPTIMIZE__) &&                                          \
    (defined(__GNUC__) || defined(__clang__)) && !defined(PRPL_ADDRESS_SANITIZED) &&               \
    !defined(__SANITIZE_ADDRESS__)
#define PRPL_STD_INLINE __attribute__((always_inline)) inline
#else
#define PRPL_STD_INLINE
#endif
PRPL_ROOT_TLS int g_prpl_allocation_line = 0;
static inline int prpl_allocation_site(int line) {
    volatile int previous = g_prpl_allocation_line;
    g_prpl_allocation_line = line;
    return previous;
}

static PRPL_TLS int64_t g_prpl_live_bytes = 0;
static void pv_mem_account(int64_t bytes);
static void pv_mem_release(int64_t bytes);

static void prpl_charge_raw(size_t n) {
    if (n > (size_t)INT64_MAX - 16u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    pv_mem_account((int64_t)(((n ? n : 1u) + 15u) & ~(size_t)15u));
}

static bool pv_checked_list_bytes(int64_t cap, size_t header, size_t elem, size_t *out) {
    if (cap < 0 || elem == 0u || header > SIZE_MAX - 15u ||
        (uint64_t)cap > (SIZE_MAX - header - 15u) / elem) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    *out = ((header + (size_t)cap * elem) + 15u) & ~(size_t)15u;
    return true;
}
