#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
typedef struct {
    double re, im;
} pv_bin;
static pv_bin pv_twiddle(double angle) { return (pv_bin){cos(angle), sin(angle)}; }
static pv_bin pv_cmul(pv_bin x, pv_bin y) {
    return (pv_bin){x.re * y.re - x.im * y.im, x.re * y.im + x.im * y.re};
}
static void pv_fft_normalize(pv_bin *data, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        data[i].re /= (double)n;
        data[i].im /= (double)n;
    }
}
#if defined(PRPL_WIDE_PRODUCTS) && defined(PRPL_FFT_COMPARE_AVX2)
// The comparison build is opt-in until end-to-end timings justify dispatch.
_Static_assert(sizeof(pv_bin) == 2 * sizeof(double), "complex storage must be contiguous");
__attribute__((target("avx2"))) static void pv_fft_stage_avx2(pv_bin *data, size_t n, size_t width,
                                                              double sign) {
    for (size_t j = 0; j < width / 2; j += 2) {
        pv_bin w0 = pv_twiddle(sign * (double)j / (double)width);
        pv_bin w1 = pv_twiddle(sign * (double)(j + 1) / (double)width);
        __m256d w = _mm256_setr_pd(w0.re, w0.im, w1.re, w1.im);
        __m256d swapped = _mm256_permute_pd(w, 5);
        for (size_t i = j; i < n; i += width) {
            size_t k = i + width / 2;
            __m256d a, b;
            memcpy(&a, data + i, sizeof(a));
            memcpy(&b, data + k, sizeof(b));
            __m256d product = _mm256_addsub_pd(_mm256_mul_pd(_mm256_movedup_pd(b), w),
                                               _mm256_mul_pd(_mm256_permute_pd(b, 15), swapped));
            __m256d plus = _mm256_add_pd(a, product);
            __m256d minus = _mm256_sub_pd(a, product);
            memcpy(data + i, &plus, sizeof(plus));
            memcpy(data + k, &minus, sizeof(minus));
        }
    }
}
#endif
static void pv_fft_radix2(pv_bin *data, size_t n, bool inverse) {
    size_t r = 0;
    for (size_t i = 1; i < n; ++i) {
        size_t bit = n / 2;
        for (; r & bit; bit >>= 1)
            r ^= bit;
        r ^= bit;
        if (i < r) {
            pv_bin z = data[i];
            data[i] = data[r];
            data[r] = z;
        }
    }
    const double sign = inverse ? 0x1.921fb54442d18p+2 : -0x1.921fb54442d18p+2;
    for (size_t width = 2; width <= n; width *= 2) {
#if defined(PRPL_WIDE_PRODUCTS) && defined(PRPL_FFT_COMPARE_AVX2)
        if (width >= 4 && pv_simd_tier() >= PV_AVX2) {
            pv_fft_stage_avx2(data, n, width, sign);
            continue;
        }
#endif
        for (size_t j = 0; j < width / 2; ++j) {
            pv_bin w = pv_twiddle(sign * (double)j / (double)width);
            for (size_t i = j; i < n; i += width) {
                size_t k = i + width / 2;
                pv_bin a = data[i], b = pv_cmul(data[k], w);
                data[i] = (pv_bin){a.re + b.re, a.im + b.im};
                data[k] = (pv_bin){a.re - b.re, a.im - b.im};
            }
        }
    }
    if (inverse)
        pv_fft_normalize(data, n);
}
static pv_bin pv_chirp(size_t i, size_t n, bool inverse) {
    uint64_t phase = ((uint64_t)i * i) % (2 * n);
    double angle = 0x1.921fb54442d18p+1 * (double)phase / (double)n;
    return pv_twiddle(inverse ? angle : -angle);
}
// For non-power-of-two lengths the transformed chirp is immutable.
// A batch can share this plan while each lane keeps a private work array.
typedef struct {
    size_t n, padded;
    bool inverse;
    const pv_bin *kernel;
} pv_fft_plan;

static pv_fft_plan pv_fft_prepare(size_t n, bool inverse) {
    if ((n & (n - 1)) == 0)
        return (pv_fft_plan){n, 0, inverse, NULL};
    size_t size = 1;
    while (size < 2 * n - 1)
        size *= 2;
    pv_bin *kernel = prpl_rt_alloc_raw(size * sizeof(*kernel));
    memset(kernel, 0, size * sizeof(*kernel));
    for (size_t i = 0; i < n; ++i) {
        pv_bin w = pv_chirp(i, n, inverse);
        kernel[i] = (pv_bin){w.re, -w.im};
        if (i)
            kernel[size - i] = kernel[i];
    }
    pv_fft_radix2(kernel, size, false);
    return (pv_fft_plan){n, size, inverse, kernel};
}

static void pv_fft_apply(const pv_fft_plan *plan, pv_bin *data, pv_bin *work) {
    size_t n = plan->n, size = plan->padded;
    bool inverse = plan->inverse;
    if (!size) {
        pv_fft_radix2(data, n, inverse);
        return;
    }
    for (size_t i = 0; i < n; ++i)
        work[i] = pv_cmul(data[i], pv_chirp(i, n, inverse));
    memset(work + n, 0, (size - n) * sizeof(*work));
    pv_fft_radix2(work, size, false);
    for (size_t i = 0; i < size; ++i)
        work[i] = pv_cmul(work[i], plan->kernel[i]);
    pv_fft_radix2(work, size, true);
    for (size_t i = 0; i < n; ++i)
        data[i] = pv_cmul(work[i], pv_chirp(i, n, inverse));
    if (inverse)
        pv_fft_normalize(data, n);
}

static void pv_fft_transform(pv_bin *data, size_t n, bool inverse) {
    pv_fft_plan plan = pv_fft_prepare(n, inverse);
    pv_bin *work = plan.padded ? prpl_rt_alloc_raw(plan.padded * sizeof(*work)) : NULL;
    pv_fft_apply(&plan, data, work);
}
static bool pv_fft_endpoint(size_t i, size_t n) { return i == 0 || 2 * i == n; }
static bool pv_fft_read(pv_bin *data, size_t n, const prpl_val_t *args, bool real, bool half) {
    size_t bins = half ? n / 2 + 1 : n;
    for (size_t i = 0; i < bins; ++i) {
        prpl_val_t re = pv_at(args[0].as.list, (int64_t)i);
        prpl_val_t im = real ? pv_float(0.0) : pv_at(args[1].as.list, (int64_t)i);
        if (re.tag != PV_FLOAT || im.tag != PV_FLOAT || !isfinite(re.as.f) || !isfinite(im.as.f))
            return false;
        if (half && pv_fft_endpoint(i, n) && im.as.f != 0.0)
            return false;
        data[i] = (pv_bin){re.as.f, im.as.f};
    }
    for (size_t i = bins; i < n; ++i)
        data[i] = (pv_bin){data[n - i].re, -data[n - i].im};
    return true;
}
static int64_t pv_fft_length(int argc, const prpl_val_t *args, bool real, bool half) {
    if (argc != (real   ? 1
                 : half ? 3
                        : 2) ||
        !pv_num_list(args[0]) || (half && args[2].tag != PV_INT))
        return 0;
    int64_t length = half ? args[2].as.i : args[0].as.list->len;
    if (length <= 0 || length > 1048576)
        return 0;
    int64_t bins = half ? length / 2 + 1 : length;
    if (args[0].as.list->len != bins ||
        (!real && (!pv_num_list(args[1]) || args[1].as.list->len != bins)))
        return 0;
    return length;
}
static prpl_val_t pv_std_fft(const char *op, int argc, const prpl_val_t *args, int line) {
    bool real = !strcmp(op, "rfft"), half = !strcmp(op, "irfft");
    int64_t length = pv_fft_length(argc, args, real, half);
    if (!length) {
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_FFT_INPUT, line);
        return pv_null();
    }
    size_t n = (size_t)length, bins = real ? n / 2 + 1 : n;
    prpl_val_t re = pv_num_alloc(PV_FLOAT, (int64_t)bins, line);
    prpl_val_t im = half ? pv_null() : pv_num_alloc(PV_FLOAT, (int64_t)bins, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_bin *data = prpl_rt_alloc_raw(n * sizeof(*data));
    if (!pv_fft_read(data, n, args, real, half)) {
        prpl_arena_rewind(mark);
        prpl_fault(PRPL_CODE_F009, PRPL_MSG_FFT_INPUT, line);
        return pv_null();
    }
    pv_fft_transform(data, n, half || !strcmp(op, "ifft"));
    for (size_t i = 0; i < n; ++i) {
        if (!isfinite(data[i].re) || !isfinite(data[i].im)) {
            prpl_arena_rewind(mark);
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_FFT_RANGE, line);
            return pv_null();
        }
        if (i >= bins)
            continue;
        re.as.list->numbers[i] = data[i].re;
        if (!half)
            im.as.list->numbers[i] = real && pv_fft_endpoint(i, n) ? 0.0 : data[i].im;
    }
    prpl_arena_rewind(mark);
    if (half)
        return re;
    prpl_val_t result = pv_rec_new();
    pv_rec_set_mut(result.as.rec, "real", re);
    pv_rec_set_mut(result.as.rec, "imag", im);
    return result;
}
#endif
