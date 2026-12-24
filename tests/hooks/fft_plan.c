// Exercise the emitted plan and private work areas without process startup in the timed loop.
#define main prpl_fixture_main
#include "main.c"
#undef main
#include <assert.h>

static volatile double observed;
static double now_ns(void) {
    struct timespec stamp;
    assert(clock_gettime(CLOCK_MONOTONIC, &stamp) == 0);
    return 1e9 * (double)stamp.tv_sec + (double)stamp.tv_nsec;
}
static void direct_dft(const pv_bin *input, pv_bin *out, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        double real = 0, imag = 0;
        for (size_t j = 0; j < n; ++j) {
            double phase = -0x1.921fb54442d18p+2 * (double)(i * j % n) / (double)n;
            double c = cos(phase), s = sin(phase);
            real += input[j].re * c - input[j].im * s;
            imag += input[j].im * c + input[j].re * s;
        }
        out[i] = (pv_bin){real, imag};
    }
}
static void input_sequence(pv_bin *input, size_t n, size_t seed) {
    for (size_t i = 0; i < n; ++i) {
        input[i].re = (double)((i * 13 + seed) % 67) / 17.0 - 2.0;
        input[i].im = (double)((i * 11 + seed) % 23) / 7.0 - 1.0;
    }
}
static void validate_plan(const pv_fft_plan *plan, pv_bin *input, pv_bin *actual, pv_bin *expected,
                          pv_bin *work) {
    size_t n = plan->n;
    for (size_t seed = 1; seed <= 3; ++seed) {
        input_sequence(input, n, seed);
        direct_dft(input, expected, n);
        memcpy(actual, input, n * sizeof(*actual));
        memset(work, 0xa7, plan->padded * sizeof(*work));
        pv_fft_apply(plan, actual, work);
        for (size_t i = 0; i < n; ++i) {
            assert(fabs(actual[i].re - expected[i].re) <= 2e-10);
            assert(fabs(actual[i].im - expected[i].im) <= 2e-10);
        }
    }
}
static void measure(size_t n) {
    const size_t repeats = 51, references = 7;
    prpl_arena_mark_t start = prpl_arena_save();
    pv_bin *input = prpl_rt_alloc_raw(n * sizeof(*input));
    pv_bin *actual = prpl_rt_alloc_raw(n * sizeof(*actual));
    pv_bin *expected = prpl_rt_alloc_raw(n * sizeof(*expected));
    pv_fft_plan plan = pv_fft_prepare(n, false);
    pv_bin *work = prpl_rt_alloc_raw(plan.padded * sizeof(*work));
    validate_plan(&plan, input, actual, expected, work);
    prpl_arena_mark_t mark = prpl_arena_save();
    double begin = now_ns();
    for (size_t t = 0; t < repeats; ++t) {
        pv_fft_plan next = pv_fft_prepare(n, false);
        observed = next.kernel[t % n].re;
        prpl_arena_rewind(mark);
    }
    double prepared = now_ns();
    for (size_t t = 0; t < repeats; ++t) {
        memcpy(actual, input, n * sizeof(*actual));
        pv_fft_apply(&plan, actual, work);
        observed = actual[t % n].re;
    }
    double reused = now_ns();
    for (size_t t = 0; t < repeats; ++t) {
        memcpy(actual, input, n * sizeof(*actual));
        pv_fft_transform(actual, n, false);
        observed = actual[t % n].re;
        prpl_arena_rewind(mark);
    }
    double fresh = now_ns();
    for (size_t t = 0; t < references; ++t) {
        direct_dft(input, actual, n);
        observed = actual[t % n].re;
    }
    double end = now_ns();
    printf("%zu %zu %.1f %.1f %.1f %.1f\n", n, plan.padded * sizeof(*work),
           (prepared - begin) / repeats, (reused - prepared) / repeats, (fresh - reused) / repeats,
           (end - fresh) / references);
    prpl_arena_rewind(start);
}
int main(void) {
#ifdef PRPL_FFT_COMPARE_AVX2
#ifdef PRPL_WIDE_PRODUCTS
    if (pv_simd_tier() < PV_AVX2)
        return 77;
#else
    return 77;
#endif
#endif
    measure(17);
    measure(97);
    measure(257);
    measure(1009);
    measure(1440);
    prpl_rt_thread_cleanup();
    return 0;
}
