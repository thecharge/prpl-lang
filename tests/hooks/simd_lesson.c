// Time the emitted signed-byte dispatcher and trace actual function entries separately.
#define main prpl_array_fixture
#include "main.c"
#undef main
#include <assert.h>

#ifdef TRACE_CALLS
static int selected;
__attribute__((no_instrument_function)) void __cyg_profile_func_enter(void *fn, void *caller) {
    (void)caller;
    if (fn == pv_signed_vnni)
        selected = PV_VNNI;
    else if (fn == pv_signed_wide)
        selected = PV_AVX512;
    else if (fn == pv_signed_avx2)
        selected = PV_AVX2;
}
__attribute__((no_instrument_function)) void __cyg_profile_func_exit(void *fn, void *caller) {
    (void)fn;
    (void)caller;
}
#else
static volatile int64_t sink;
static int64_t now_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts))
        abort();
    return ts.tv_sec * INT64_C(1000000000) + ts.tv_nsec;
}
#endif

static int64_t scalar(const int8_t *a, const int8_t *b, int64_t n) {
    int64_t value = 0;
    for (int64_t j = 0; j < n; ++j)
        value += a[j] * b[j];
    return value;
}

int main(void) {
    int8_t data[132], weights[132];
    for (int i = 0; i < 132; ++i) {
        data[i] = i % 251 - 125;
        weights[i] = i % 19 - 9;
    }
    const int8_t *a = data + 1, *b = weights + 3;
    const int lengths[] = {15, 16, 17, 31, 32, 33, 63, 64, 65, 129};
    for (size_t i = 0; i < sizeof(lengths) / sizeof(*lengths); ++i) {
        int n = lengths[i];
        int64_t expected = scalar(a, b, n);
#ifdef TRACE_CALLS
        selected = PV_SCALAR;
        int64_t value = pv_signed_product(a, b, n);
        assert(value == expected);
        int width = selected == PV_VNNI     ? 64
                    : selected == PV_AVX512 ? 32
                    : selected == PV_AVX2   ? 16
                                            : 0;
        printf("trace %d %d %d %d %lld\n", n, pv_simd_tier(), width, width ? n % width : n,
               (long long)value);
#else
        for (int mode = 0; mode < 2; ++mode) {
            int64_t (*call)(const int8_t *, const int8_t *, int64_t) =
                mode ? pv_signed_product : scalar;
            assert(call(a, b, n) == expected);
            int64_t start = now_ns();
            const int repeats = 100000;
            for (int j = 0; j < repeats; ++j) {
                __asm__ volatile("" : : : "memory");
                sink = call(a, b, n);
            }
            int64_t elapsed = now_ns() - start;
            assert(sink == expected);
            printf("time %d %s %.2f\n", n, mode ? "dispatch" : "scalar", (double)elapsed / repeats);
        }
#endif
    }
    return 0;
}
