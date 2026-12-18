// Each block fits in a signed 32-bit accumulator even for (-128) * (-128).
// Views may begin at any byte. Unaligned loads also handle aligned owners.
#if defined(__x86_64__) && defined(__GNUC__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <cpuid.h>
#include <immintrin.h>
#define PRPL_WIDE_PRODUCTS 1
// Static drivers may omit libgcc's CPU dispatcher. Check OS register support too.
__attribute__((target("xsave"))) static bool pv_vector_state(void) {
    return (_xgetbv(0) & 0xe6u) == 0xe6u;
}

static int pv_simd_tier(void) {
    static PRPL_TLS int state;
    if (!state) {
        unsigned a, b, c, d;
        const unsigned base = bit_AVX512F | bit_AVX512BW;
        bool has_512 = __get_cpuid(1, &a, &b, &c, &d) && (c & bit_OSXSAVE) && pv_vector_state() &&
                       __get_cpuid_count(7, 0, &a, &b, &c, &d) && (b & base) == base;
        bool has_vnni = has_512 && (c & (1u << 11)) != 0;
        state = has_vnni ? 2 : (has_512 ? 1 : -1);
    }
    return state;
}

static bool pv_wide_available(void) { return pv_simd_tier() > 0; }

__attribute__((target("avx512f,avx512bw,avx512vnni"))) static int64_t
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

__attribute__((target("avx512f,avx512bw,avx512vnni"))) static void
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

__attribute__((target("avx512f,avx512bw"))) static int64_t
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
__attribute__((target("avx512f,avx512bw"))) static void pv_signed_pair(const int8_t *query,
                                                                       const int8_t *a,
                                                                       const int8_t *b, int64_t n,
                                                                       int64_t *x, int64_t *y) {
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

// Widen binary32 inputs and accumulate with AVX-512F FMA.
__attribute__((target("avx512f"))) static double
pv_float_wide(const prpl_vlist_t *a, const prpl_vlist_t *b, int64_t n, double sum) {
    __m512d acc0 = _mm512_setzero_pd(), acc1 = _mm512_setzero_pd();
    int64_t i = 0;
    for (; i + 16 <= n; i += 16) {
        __m512d x0 = a->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(a->singles + i))
                                : _mm512_loadu_pd(a->numbers + i);
        __m512d y0 = b->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(b->singles + i))
                                : _mm512_loadu_pd(b->numbers + i);
        __m512d x1 = a->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(a->singles + i + 8))
                                : _mm512_loadu_pd(a->numbers + i + 8);
        __m512d y1 = b->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(b->singles + i + 8))
                                : _mm512_loadu_pd(b->numbers + i + 8);
        acc0 = _mm512_fmadd_pd(x0, y0, acc0);
        acc1 = _mm512_fmadd_pd(x1, y1, acc1);
    }
    for (; i + 8 <= n; i += 8) {
        __m512d x0 = a->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(a->singles + i))
                                : _mm512_loadu_pd(a->numbers + i);
        __m512d y0 = b->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(b->singles + i))
                                : _mm512_loadu_pd(b->numbers + i);
        acc0 = _mm512_fmadd_pd(x0, y0, acc0);
    }
    return sum + _mm512_reduce_add_pd(_mm512_add_pd(acc0, acc1));
}
// Asymmetric float x int8 dot product using AVX-512F FMA (zero query quantization).
__attribute__((target("avx512f"))) static double
pv_float_signed_wide(const prpl_vlist_t *q, const int8_t *code, int64_t n, double sum) {
    __m512d acc0 = _mm512_setzero_pd(), acc1 = _mm512_setzero_pd();
    int64_t i = 0;
    for (; i + 16 <= n; i += 16) {
        __m512d q0 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i))
                                : _mm512_loadu_pd(q->numbers + i);
        __m512d q1 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i + 8))
                                : _mm512_loadu_pd(q->numbers + i + 8);
        __m512d c0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(code + i))));
        __m512d c1 = _mm512_cvtepi32_pd(
            _mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(code + i + 8))));
        acc0 = _mm512_fmadd_pd(q0, c0, acc0);
        acc1 = _mm512_fmadd_pd(q1, c1, acc1);
    }
    for (; i + 8 <= n; i += 8) {
        __m512d q0 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i))
                                : _mm512_loadu_pd(q->numbers + i);
        __m512d c0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(code + i))));
        acc0 = _mm512_fmadd_pd(q0, c0, acc0);
    }
    sum += _mm512_reduce_add_pd(_mm512_add_pd(acc0, acc1));
    for (; i < n; ++i) {
        double qv = q->singles ? (double)q->singles[i] : q->numbers[i];
        sum += qv * (double)code[i];
    }
    return sum;
}

__attribute__((target("avx512f"))) static void pv_float_signed_pair(const prpl_vlist_t *q,
                                                                    const int8_t *a,
                                                                    const int8_t *b, int64_t n,
                                                                    double *x, double *y) {
    __m512d ax0 = _mm512_setzero_pd(), ax1 = _mm512_setzero_pd();
    __m512d ay0 = _mm512_setzero_pd(), ay1 = _mm512_setzero_pd();
    int64_t i = 0;
    for (; i + 16 <= n; i += 16) {
        __m512d q0 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i))
                                : _mm512_loadu_pd(q->numbers + i);
        __m512d q1 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i + 8))
                                : _mm512_loadu_pd(q->numbers + i + 8);
        __m512d a0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(a + i))));
        __m512d b0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(b + i))));
        __m512d a1 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(a + i + 8))));
        __m512d b1 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(b + i + 8))));
        ax0 = _mm512_fmadd_pd(q0, a0, ax0);
        ay0 = _mm512_fmadd_pd(q0, b0, ay0);
        ax1 = _mm512_fmadd_pd(q1, a1, ax1);
        ay1 = _mm512_fmadd_pd(q1, b1, ay1);
    }
    for (; i + 8 <= n; i += 8) {
        __m512d q0 = q->singles ? _mm512_cvtps_pd(_mm256_loadu_ps(q->singles + i))
                                : _mm512_loadu_pd(q->numbers + i);
        __m512d a0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(a + i))));
        __m512d b0 =
            _mm512_cvtepi32_pd(_mm256_cvtepi8_epi32(_mm_loadl_epi64((const __m128i *)(b + i))));
        ax0 = _mm512_fmadd_pd(q0, a0, ax0);
        ay0 = _mm512_fmadd_pd(q0, b0, ay0);
    }
    *x += _mm512_reduce_add_pd(_mm512_add_pd(ax0, ax1));
    *y += _mm512_reduce_add_pd(_mm512_add_pd(ay0, ay1));
    for (; i < n; ++i) {
        double qv = q->singles ? (double)q->singles[i] : q->numbers[i];
        *x += qv * (double)a[i];
        *y += qv * (double)b[i];
    }
}
#endif

static int64_t pv_signed_product(const int8_t *a, const int8_t *b, int64_t n) {
#ifdef PRPL_WIDE_PRODUCTS
    int tier = pv_simd_tier();
    if (n >= 64 && tier >= 2)
        return pv_signed_vnni(a, b, n);
    if (n >= 32 && tier >= 1)
        return pv_signed_wide(a, b, n);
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
        sum += x * y;
    }
    total->as.f = sum;
    return true;
}
