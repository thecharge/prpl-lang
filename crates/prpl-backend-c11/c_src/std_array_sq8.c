/* Eight-bit scalar quantization for signed dot products. */
#if !defined(PRPL_EMBEDDED_NO_STD)
typedef struct {
    double low, high, scale;
} pv_sq8_range;

static int8_t pv_sq8_one(double value, pv_sq8_range range) {
    if (value >= range.high)
        return 127;
    if (!(value > range.low))
        return -127;
    volatile double scaled = (value - range.low) * range.scale;
    int code = (int)(scaled + 0.5) - 127;
    return (int8_t)(code > 127 ? 127 : code);
}

#ifdef PRPL_WIDE_PRODUCTS
__attribute__((target("avx2"))) static int64_t pv_sq8_avx2(const double *input,
                                                           const float *singles, int8_t *output,
                                                           int64_t n, pv_sq8_range range) {
    __m256d low = _mm256_set1_pd(range.low), high = _mm256_set1_pd(range.high);
    __m256d scale = _mm256_set1_pd(range.scale), half = _mm256_set1_pd(0.5);
    int64_t i = 0;
    for (; i + 4 <= n; i += 4) {
        __m256d x = input ? _mm256_loadu_pd(input + i) : _mm256_cvtps_pd(_mm_loadu_ps(singles + i));
        // MAX returns its second argument on unordered input, matching the scalar NaN code.
        x = _mm256_min_pd(_mm256_max_pd(x, low), high);
        volatile __m256d scaled = _mm256_mul_pd(_mm256_sub_pd(x, low), scale);
        __m128i bins = _mm256_cvttpd_epi32(_mm256_add_pd(scaled, half));
        __m128i codes = _mm_sub_epi32(bins, _mm_set1_epi32(127));
        __m128i pairs = _mm_packs_epi32(codes, codes);
        int32_t bytes = _mm_cvtsi128_si32(_mm_packs_epi16(pairs, pairs));
        memcpy(output + i, &bytes, 4);
    }
    return i;
}
#endif

static bool pv_sq8_bounds(pv_sq8_range *range, const prpl_val_t *args) {
    if (args[1].tag != PV_FLOAT || args[2].tag != PV_FLOAT)
        return false;
    range->low = args[1].as.f;
    range->high = args[2].as.f;
    double width = range->high - range->low;
    if (width <= 0 || !isfinite(width))
        return false;
    range->scale = 254.0 / width;
    return isfinite(range->scale);
}

static prpl_val_t pv_num_quantize(const prpl_val_t *args, int line) {
    pv_sq8_range range;
    if (!pv_sq8_bounds(&range, args)) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_QUANTIZATION, line);
        return pv_null();
    }
    if (!pv_num_list(args[0])) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_ELEMENTS, line);
        return pv_null();
    }
    prpl_vlist_t *src = args[0].as.list;
    int64_t n = src->len;
    if (n == 0)
        return pv_list_new();
    if ((uint64_t)n > SIZE_MAX) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
        return pv_null();
    }
    int8_t *dest = prpl_rt_alloc_raw((size_t)n);
    int64_t i = 0;
#ifdef PRPL_WIDE_PRODUCTS
    if (n >= 4 && (src->numbers || src->singles) && pv_simd_tier() >= PV_AVX2)
        i = pv_sq8_avx2(src->numbers, src->singles, dest, n, range);
#endif
    for (; i < n; i++) {
        prpl_val_t value = pv_at(src, i);
        if (value.tag != PV_FLOAT) {
            prpl_fault(PRPL_CODE_F009, PRPL_MSG_ARRAY_ELEMENTS, line);
            return pv_null();
        }
        dest[i] = pv_sq8_one(value.as.f, range);
    }
    prpl_vlist_t *out = pv_list_alloc(0);
    out->len = n;
    out->shared = true;
    out->signed_bytes = dest;
    return (prpl_val_t){.tag = PV_LIST, .as.list = out};
}
#endif
