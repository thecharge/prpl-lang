/* Linux conformance and paired timings for the emitted signed-byte dot kernels. */
#define main fixture_main
#include "main.c"
#undef main
#include <assert.h>
#include <fenv.h>
#include <immintrin.h>
#include <sys/mman.h>
#ifdef NDEBUG
#error "Run product checks with assertions"
#endif

typedef int64_t (*kernel)(const int8_t *, const int8_t *, int64_t);
typedef struct {
    const char *name;
    kernel fn;
} variant;
extern int64_t auto_product(const int8_t *, const int8_t *, int64_t);
static int64_t reference(const int8_t *x, const int8_t *y, int64_t n) {
    int64_t result = 0;
    for (int64_t i = 0; i < n; ++i)
        result += x[i] * y[i];
    return result;
}

static size_t variants(variant *table) {
    size_t i = 0;
    table[i++] = (variant){"scalar", reference};
    table[i++] = (variant){"compiler", auto_product};
    table[i++] = (variant){"dispatch", pv_signed_product};
#ifdef PRPL_WIDE_PRODUCTS
    if (pv_simd_tier() >= PV_AVX2)
        table[i++] = (variant){"avx2", pv_signed_avx2};
    if (pv_simd_tier() >= PV_AVX512)
        table[i++] = (variant){"avx512", pv_signed_wide};
    if (pv_simd_tier() >= PV_VNNI)
        table[i++] = (variant){"vnni", pv_signed_vnni};
#endif
    return i;
}

static uint32_t random_state = 94821;
static uint32_t draw(void) {
    random_state ^= random_state << 13;
    random_state ^= random_state >> 17;
    random_state ^= random_state << 5;
    return random_state;
}

static int8_t *guard(size_t page, size_t span) {
    int8_t *p = mmap(NULL, span + 2 * page, PROT_NONE, MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
    assert(p != MAP_FAILED);
    return p + page;
}

static void fill(int8_t *a, int8_t *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        a[i] = (int8_t)((int)(draw() % 256) - 128);
        b[i] = (int8_t)((int)(draw() % 256) - 128);
    }
}

static void check_call(kernel fn, int8_t *a, int8_t *b, size_t n, int64_t expected) {
    int mode = fegetround();
    int flags = fetestexcept(FE_ALL_EXCEPT);
    unsigned state = _mm_getcsr();
    assert(fn(a, b, (int64_t)n) == expected);
    assert(_mm_getcsr() == state);
    assert(fegetround() == mode && fetestexcept(FE_ALL_EXCEPT) == flags);
}

static void boundary(variant *all, size_t count) {
    const size_t page = (size_t)sysconf(_SC_PAGESIZE);
    const size_t span = (131073 / page + 1) * page;
    int8_t *x = guard(page, span), *y = guard(page, span);
    const size_t starts[] = {0, 65536 - 64, 131072 - 128};
    fenv_t initial;
    assert(!fegetenv(&initial));
    assert(!fesetround(FE_DOWNWARD) && !feraiseexcept(FE_INEXACT));
    for (size_t s = 0; s < 3; ++s) {
        for (size_t i = 0; i <= 129; ++i) {
            size_t n = starts[s] + i;
            assert(!mprotect(x, span, PROT_READ | PROT_WRITE));
            assert(!mprotect(y, span, PROT_READ | PROT_WRITE));
            fill(x, y, span);
            assert(!mprotect(x, span, PROT_READ));
            assert(!mprotect(y, span, PROT_READ));
            for (unsigned edge = 0; edge < 4; ++edge) {
                int8_t *a = x + (edge & 1 ? span - n : 0);
                int8_t *b = y + (edge & 2 ? span - n : 0);
                int64_t expected = reference(a, b, n);
                for (size_t j = 0; j < count; ++j)
                    check_call(all[j].fn, a, b, n, expected);
            }
        }
    }
    assert(!fesetenv(&initial));
    assert(!munmap(x - page, span + 2 * page));
    assert(!munmap(y - page, span + 2 * page));
}

static int64_t tick(void) {
    struct timespec t;
    assert(!clock_gettime(CLOCK_MONOTONIC, &t));
    return t.tv_sec * INT64_C(1000000000) + t.tv_nsec;
}

static double measure(kernel fn, int8_t *x, int8_t *y, int64_t n, int repetitions) {
    int64_t expected = reference(x, y, n);
    assert(fn(x, y, n) == expected);
    volatile int64_t result = 0;
    int64_t start = tick();
    for (int i = 0; i < repetitions; ++i) {
        __asm__ volatile("" : : : "memory");
        result = fn(x, y, n);
    }
    int64_t elapsed = tick() - start;
    assert(result == expected && elapsed > 0);
    return (double)elapsed / repetitions;
}

#ifndef PRPL_PAIRED_PROFILE
static void time_one(variant v, int8_t *x, int8_t *y, int n) {
    int reps = 4000000 / n;
    for (int i = 0; i < 10; ++i) {
        int first = draw() & 1;
        double ns[2];
        kernel functions[] = {reference, v.fn};
        for (int j = 0; j < 2; ++j) {
            int k = j ^ first;
            ns[k] = measure(functions[k], x, y, n, reps);
        }
        printf("%s %d %d %d %.5f %.5f\n", v.name, n, reps, first, ns[0], ns[1]);
    }
}

int main(int argc, char **argv) {
    (void)argv;
    variant all[6];
    size_t count = variants(all);
    boundary(all, count);
    printf("guarded 1560");
    for (size_t j = 0; j < count; ++j)
        printf(" %s", all[j].name);
    puts("");
    if (argc > 1)
        return 0;
    _Alignas(64) int8_t x[65540], y[65540];
    fill(x, y, sizeof(x));
    const int sizes[] = {32, 33, 128, 129, 1536, 1537, 4096, 4097, 65536, 65537};
    for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); ++i) {
        int n = sizes[i];
        for (size_t j = 1; j < count; ++j)
            time_one(all[j], x + (n & 1), y + 3 * (n & 1), n);
    }
    return 0;
}
#endif
