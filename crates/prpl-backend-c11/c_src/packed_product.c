// Each block fits in a signed 32-bit accumulator even for (-128) * (-128).
// Views may begin at any byte. Unaligned loads also handle aligned owners.
#if defined(__x86_64__) && defined(__GNUC__) && !defined(PRPL_EMBEDDED_NO_STD) &&                  \
    !defined(__wasm__) && !defined(PRPL_FORCE_SCALAR)
#include <cpuid.h>
#include <immintrin.h>
#define PRPL_WIDE_PRODUCTS 1
// Match the width required by Clang 19's 512-bit intrinsic headers, only inside gated kernels.
#if defined(__clang__) && __clang_major__ >= 19
#define PRPL_EVEX512 ",evex512"
#else
#define PRPL_EVEX512 ""
#endif
// Static drivers may omit libgcc's dispatcher. Never execute XGETBV without OS support.
enum { PV_SCALAR = -1, PV_AVX2 = 1, PV_AVX512 = 2, PV_VNNI = 3 };
static bool pv_avx_enabled(unsigned features) {
    unsigned required = bit_XSAVE | bit_OSXSAVE | bit_AVX;
    return (features & required) == required;
}
static int pv_vector_level(unsigned features, unsigned extended, unsigned extra,
                           uint64_t registers) {
    unsigned wide = bit_AVX512F | bit_AVX512BW;
    if (!pv_avx_enabled(features) || (registers & 6) != 6 || !(extended & bit_AVX2))
        return PV_SCALAR;
    if ((registers & 0xe6u) != 0xe6u || (extended & wide) != wide)
        return PV_AVX2;
    return (extra & (1u << 11)) ? PV_VNNI : PV_AVX512;
}
__attribute__((target("xsave"))) static uint64_t pv_vector_state(void) {
    return (uint64_t)_xgetbv(0);
}
static int pv_simd_tier(void) {
    static PRPL_TLS int state;
    if (!state) {
        unsigned a, b, c, d, features;
        state = PV_SCALAR;
        if (__get_cpuid(1, &a, &b, &features, &d) && pv_avx_enabled(features) &&
            __get_cpuid_count(7, 0, &a, &b, &c, &d))
            state = pv_vector_level(features, b, c, pv_vector_state());
    }
    return state;
}
static bool pv_wide_available(void) { return pv_simd_tier() >= PV_AVX512; }

// Sign-extend before multiplying. A block has at most 2^16 * 2^14 total magnitude.
__attribute__((target("avx2"))) static int64_t pv_signed_avx2(const int8_t *a, const int8_t *b,
                                                              int64_t n) {
    int64_t sum = 0;
    while (n >= 16) {
        int64_t count = n > 65536 ? 65536 : n - n % 16;
        __m256i acc = _mm256_setzero_si256();
        for (int64_t i = 0; i < count; i += 16) {
            __m256i left = _mm256_cvtepi8_epi16(_mm_loadu_si128((const __m128i *)(a + i)));
            __m256i right = _mm256_cvtepi8_epi16(_mm_loadu_si128((const __m128i *)(b + i)));
            acc = _mm256_add_epi32(acc, _mm256_madd_epi16(left, right));
        }
        _Alignas(32) int32_t lanes[8];
        _mm256_storeu_si256((__m256i *)lanes, acc);
        for (int j = 0; j < 8; j++)
            sum += lanes[j];
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}

__attribute__((target("avx512f,avx512bw,avx512vnni" PRPL_EVEX512))) static int64_t
pv_signed_vnni(const int8_t *a, const int8_t *b, int64_t n) {
    const __m512i flip = _mm512_set1_epi8((char)0x80);
    const __m512i zero = _mm512_setzero_si512();
    int64_t sum = 0;
    while (n >= 64) {
        int64_t count = n > 65536 ? 65536 : n - n % 64;
        __m512i acc0 = zero, acc1 = zero, sb0 = zero, sb1 = zero;
        int64_t i = 0;
        for (; i + 128 <= count; i += 128) {
            __m512i a0 = _mm512_xor_si512(_mm512_loadu_si512(a + i), flip);
            __m512i b0 = _mm512_loadu_si512(b + i);
            __m512i a1 = _mm512_xor_si512(_mm512_loadu_si512(a + i + 64), flip);
            __m512i b1 = _mm512_loadu_si512(b + i + 64);
            acc0 = _mm512_dpbusd_epi32(acc0, a0, b0);
            acc1 = _mm512_dpbusd_epi32(acc1, a1, b1);
            sb0 = _mm512_add_epi64(sb0, _mm512_sad_epu8(_mm512_xor_si512(b0, flip), zero));
            sb1 = _mm512_add_epi64(sb1, _mm512_sad_epu8(_mm512_xor_si512(b1, flip), zero));
        }
        for (; i < count; i += 64) {
            __m512i a0 = _mm512_xor_si512(_mm512_loadu_si512(a + i), flip);
            __m512i b0 = _mm512_loadu_si512(b + i);
            acc0 = _mm512_dpbusd_epi32(acc0, a0, b0);
            sb0 = _mm512_add_epi64(sb0, _mm512_sad_epu8(_mm512_xor_si512(b0, flip), zero));
        }
        int64_t raw = (int64_t)_mm512_reduce_add_epi32(_mm512_add_epi32(acc0, acc1));
        int64_t sum_b = _mm512_reduce_add_epi64(_mm512_add_epi64(sb0, sb1)) - 128 * count;
        sum += raw - 128 * sum_b;
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}

__attribute__((target("avx512f,avx512bw,avx512vnni" PRPL_EVEX512))) static void
pv_signed_pair_vnni(const int8_t *query, const int8_t *a, const int8_t *b, int64_t n, int64_t *x,
                    int64_t *y) {
    const __m512i flip = _mm512_set1_epi8((char)0x80);
    const __m512i zero = _mm512_setzero_si512();
    __m512i fx0 = zero, fx1 = zero, fy0 = zero, fy1 = zero;
    __m512i sq0 = zero, sq1 = zero;
    int64_t count = n - n % 64;
    int64_t i = 0;
    for (; i + 128 <= count; i += 128) {
        __m512i q0 = _mm512_loadu_si512(query + i);
        __m512i a0 = _mm512_xor_si512(_mm512_loadu_si512(a + i), flip);
        __m512i b0 = _mm512_xor_si512(_mm512_loadu_si512(b + i), flip);
        __m512i q1 = _mm512_loadu_si512(query + i + 64);
        __m512i a1 = _mm512_xor_si512(_mm512_loadu_si512(a + i + 64), flip);
        __m512i b1 = _mm512_xor_si512(_mm512_loadu_si512(b + i + 64), flip);
        fx0 = _mm512_dpbusd_epi32(fx0, a0, q0);
        fy0 = _mm512_dpbusd_epi32(fy0, b0, q0);
        fx1 = _mm512_dpbusd_epi32(fx1, a1, q1);
        fy1 = _mm512_dpbusd_epi32(fy1, b1, q1);
        sq0 = _mm512_add_epi64(sq0, _mm512_sad_epu8(_mm512_xor_si512(q0, flip), zero));
        sq1 = _mm512_add_epi64(sq1, _mm512_sad_epu8(_mm512_xor_si512(q1, flip), zero));
    }
    for (; i < count; i += 64) {
        __m512i q0 = _mm512_loadu_si512(query + i);
        __m512i a0 = _mm512_xor_si512(_mm512_loadu_si512(a + i), flip);
        __m512i b0 = _mm512_xor_si512(_mm512_loadu_si512(b + i), flip);
        fx0 = _mm512_dpbusd_epi32(fx0, a0, q0);
        fy0 = _mm512_dpbusd_epi32(fy0, b0, q0);
        sq0 = _mm512_add_epi64(sq0, _mm512_sad_epu8(_mm512_xor_si512(q0, flip), zero));
    }
    int64_t sum_q = _mm512_reduce_add_epi64(_mm512_add_epi64(sq0, sq1)) - 128 * count;
    int64_t bias = 128 * sum_q;
    *x += (int64_t)_mm512_reduce_add_epi32(_mm512_add_epi32(fx0, fx1)) - bias;
    *y += (int64_t)_mm512_reduce_add_epi32(_mm512_add_epi32(fy0, fy1)) - bias;
    for (; i < n; ++i) {
        *x += query[i] * a[i];
        *y += query[i] * b[i];
    }
}

__attribute__((target("avx512f,avx512bw" PRPL_EVEX512))) static int64_t
pv_signed_wide(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t sum = 0;
    while (n >= 32) {
        int64_t count = n > 65536 ? 65536 : n - n % 32;
        __m512i acc0 = _mm512_setzero_si512(), acc1 = _mm512_setzero_si512();
        int64_t i = 0;
        for (; i + 64 <= count; i += 64) {
            __m512i l0 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i)));
            __m512i r0 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i)));
            __m512i l1 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i + 32)));
            __m512i r1 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i + 32)));
            acc0 = _mm512_add_epi32(acc0, _mm512_madd_epi16(l0, r0));
            acc1 = _mm512_add_epi32(acc1, _mm512_madd_epi16(l1, r1));
        }
        for (; i < count; i += 32) {
            __m512i left = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i)));
            __m512i right = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i)));
            acc0 = _mm512_add_epi32(acc0, _mm512_madd_epi16(left, right));
        }
        sum += _mm512_reduce_add_epi32(_mm512_add_epi32(acc0, acc1));
        a += count;
        b += count;
        n -= count;
    }
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}

// A shared input feeds two independent dot products. The caller bounds each partial sum.
__attribute__((target("avx512f,avx512bw" PRPL_EVEX512))) static void
pv_signed_pair(const int8_t *query, const int8_t *a, const int8_t *b, int64_t n, int64_t *x,
               int64_t *y) {
    __m512i f0 = _mm512_setzero_si512(), f1 = _mm512_setzero_si512();
    __m512i s0 = _mm512_setzero_si512(), s1 = _mm512_setzero_si512();
    int64_t i = 0;
    for (; i + 64 <= n; i += 64) {
        __m512i q0 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(query + i)));
        __m512i u0 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i)));
        __m512i v0 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i)));
        __m512i q1 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(query + i + 32)));
        __m512i u1 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i + 32)));
        __m512i v1 = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i + 32)));
        f0 = _mm512_add_epi32(f0, _mm512_madd_epi16(q0, u0));
        s0 = _mm512_add_epi32(s0, _mm512_madd_epi16(q0, v0));
        f1 = _mm512_add_epi32(f1, _mm512_madd_epi16(q1, u1));
        s1 = _mm512_add_epi32(s1, _mm512_madd_epi16(q1, v1));
    }
    for (; i + 32 <= n; i += 32) {
        __m512i q = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(query + i)));
        __m512i u = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(a + i)));
        __m512i v = _mm512_cvtepi8_epi16(_mm256_loadu_si256((const __m256i *)(b + i)));
        f0 = _mm512_add_epi32(f0, _mm512_madd_epi16(q, u));
        s0 = _mm512_add_epi32(s0, _mm512_madd_epi16(q, v));
    }
    *x += _mm512_reduce_add_epi32(_mm512_add_epi32(f0, f1));
    *y += _mm512_reduce_add_epi32(_mm512_add_epi32(s0, s1));
    for (; i < n; ++i) {
        *x += query[i] * a[i];
        *y += query[i] * b[i];
    }
}

// Products are independent. Add them in source order with a separate rounding step.
__attribute__((target("avx512f" PRPL_EVEX512))) static __m512d pv_load_eight(const prpl_vlist_t *v,
                                                                             int64_t i) {
    return v->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(v->singles + i))
                      : _mm512_loadu_pd(v->numbers + i);
}
__attribute__((target("avx512f" PRPL_EVEX512))) static __m512d pv_load_codes(const int8_t *v,
                                                                             int64_t i) {
    return _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(v + i))));
}
__attribute__((target("avx512f" PRPL_EVEX512))) static double pv_add_eight(double sum, __m512d x,
                                                                           __m512d y) {
    _Alignas(64) double values[8];
    _mm512_storeu_pd(values, _mm512_mul_pd(x, y));
    for (int j = 0; j < 8; j++)
        sum += values[j];
    return sum;
}
__attribute__((target("avx512f" PRPL_EVEX512))) static double
pv_float_wide(const prpl_vlist_t *a, const prpl_vlist_t *b, int64_t n, double sum) {
    for (int64_t i = 0; i + 8 <= n; i += 8)
        sum = pv_add_eight(sum, pv_load_eight(a, i), pv_load_eight(b, i));
    return sum;
}
__attribute__((target("avx512f" PRPL_EVEX512))) static double
pv_float_signed_wide(const prpl_vlist_t *q, const int8_t *code, int64_t n, double sum) {
    int64_t i = 0;
    for (; i + 8 <= n; i += 8)
        sum = pv_add_eight(sum, pv_load_eight(q, i), pv_load_codes(code, i));
    for (; i < n; i++) {
        double qv = q->singles ? (double)q->singles[i] : q->numbers[i];
        volatile double product = qv * (double)code[i];
        sum += product;
    }
    return sum;
}
__attribute__((target("avx512f" PRPL_EVEX512))) static void
pv_float_signed_pair(const prpl_vlist_t *q, const int8_t *a, const int8_t *b, int64_t n, double *x,
                     double *y) {
    int64_t i = 0;
    for (; i + 8 <= n; i += 8) {
        __m512d query = pv_load_eight(q, i);
        *x = pv_add_eight(*x, query, pv_load_codes(a, i));
        *y = pv_add_eight(*y, query, pv_load_codes(b, i));
    }
    for (; i < n; i++) {
        double qv = q->singles ? (double)q->singles[i] : q->numbers[i];
        volatile double first = qv * (double)a[i], second = qv * (double)b[i];
        *x += first;
        *y += second;
    }
}
#undef PRPL_EVEX512
#endif

/* Internal dot ABI v1. Borrow n readable contiguous bytes per operand, alignment
 * one, including when both views alias. The caller proves 0 <= n <= INT64_MAX/16384.
 * The signed 64-bit result is returned by value. No workspace or retained pointers. */
typedef int64_t pv_dot_i8_v1(const int8_t *, const int8_t *, int64_t);
static pv_dot_i8_v1 pv_signed_product;
#ifdef PRPL_WIDE_PRODUCTS
static pv_dot_i8_v1 pv_signed_avx2, pv_signed_wide, pv_signed_vnni;
#endif
#ifdef PRPL_PRODUCT_KERNEL
static pv_dot_i8_v1 PRPL_PRODUCT_KERNEL;
#endif

static int64_t pv_signed_product(const int8_t *a, const int8_t *b, int64_t n) {
#ifdef PRPL_PRODUCT_KERNEL
    if (n >= 16)
        return PRPL_PRODUCT_KERNEL(a, b, n);
#endif
#ifdef PRPL_WIDE_PRODUCTS
    int tier = pv_simd_tier();
    if (n >= 64 && tier >= PV_VNNI)
        return pv_signed_vnni(a, b, n);
    if (n >= 32 && tier >= PV_AVX512)
        return pv_signed_wide(a, b, n);
    if (n >= 16 && tier >= PV_AVX2)
        return pv_signed_avx2(a, b, n);
#endif
    int64_t sum = 0;
    for (int64_t i = 0; i < n; ++i)
        sum += a[i] * b[i];
    return sum;
}

static bool pv_float_signed_product(prpl_val_t *total, const prpl_vlist_t *q,
                                    const prpl_vlist_t *code, int64_t n) {
    if ((!q->singles && !q->numbers) || !code->signed_bytes)
        return false;
    double sum = total->as.f;
#ifdef PRPL_WIDE_PRODUCTS
    if (n >= 8 && pv_wide_available()) {
        total->as.f = pv_float_signed_wide(q, code->signed_bytes, n, sum);
        return true;
    }
#endif
    for (int64_t i = 0; i < n; ++i) {
        double qv = q->singles ? (double)q->singles[i] : q->numbers[i];
        sum += qv * (double)code->signed_bytes[i];
    }
    total->as.f = sum;
    return true;
}

static bool pv_try_float_signed(prpl_val_t *total, const prpl_vlist_t *a, const prpl_vlist_t *b,
                                int64_t n) {
    if ((a->singles || a->numbers) && b->signed_bytes)
        return pv_float_signed_product(total, a, b, n);
    if ((b->singles || b->numbers) && a->signed_bytes)
        return pv_float_signed_product(total, b, a, n);
    return false;
}

static bool pv_float_product(prpl_val_t *total, const prpl_vlist_t *a, const prpl_vlist_t *b,
                             int64_t n) {
    if (pv_try_float_signed(total, a, b, n))
        return true;
    if ((!a->singles && !a->numbers) || (!b->singles && !b->numbers))
        return false;
    int64_t i = 0;
    double sum = total->as.f;
#ifdef PRPL_WIDE_PRODUCTS
    if (n >= 8 && pv_wide_available()) {
        i = n - n % 8;
        sum = pv_float_wide(a, b, i, sum);
    }
#endif
    for (; i < n; ++i) {
        double x = a->singles ? (double)a->singles[i] : a->numbers[i];
        double y = b->singles ? (double)b->singles[i] : b->numbers[i];
        volatile double product = x * y;
        sum += product;
    }
    total->as.f = sum;
    return true;
}
