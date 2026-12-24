/* Inject answers at the CPU/OS boundary, keeping the real dispatcher and arithmetic. */
#define _GNU_SOURCE
#include <assert.h>
#include <cpuid.h>
#include <immintrin.h>
#include <stdint.h>
static int scenario, reads, entries;
static int cpu_leaf(unsigned leaf, unsigned *a, unsigned *b, unsigned *c, unsigned *d) {
    assert(leaf == 1);
    *a = *b = *d = 0;
    *c = bit_XSAVE | bit_AVX | (scenario == 1 ? 0 : bit_OSXSAVE);
    return 1;
}
static int extended_leaf(unsigned leaf, unsigned sub, unsigned *a, unsigned *b, unsigned *c,
                         unsigned *d) {
    assert(leaf == 7 && sub == 0);
    *a = *d = 0;
    *b = bit_AVX2 | bit_AVX512F | bit_AVX512BW;
    *c = (1u << 11);
    return 1;
}
static uint64_t registers(unsigned n) {
    assert(n == 0 && scenario == 2);
    ++reads;
    return 2;
}

#define __get_cpuid cpu_leaf
#define __get_cpuid_count extended_leaf
#undef _xgetbv
#define _xgetbv registers
#define main fixture_main
#include "main.c"
#undef main
__attribute__((no_instrument_function)) void __cyg_profile_func_enter(void *fn, void *caller) {
    (void)caller;
    if (fn == pv_signed_vnni || fn == pv_signed_avx2 || fn == pv_signed_wide)
        ++entries;
}
__attribute__((no_instrument_function)) void __cyg_profile_func_exit(void *fn, void *caller) {
    (void)fn;
    (void)caller;
}

int main(int argc, char **argv) {
    (void)argv;
    scenario = argc;
    assert(scenario == 1 || scenario == 2);
    int8_t a[129], b[129];
    memset(a, -128, sizeof(a));
    memset(b, 127, sizeof(b));
    assert(pv_signed_product(a, b, 129) == -2097024);
    assert(pv_simd_tier() == PV_SCALAR);
    assert(!entries && reads == scenario - 1);
    puts("scalar fallback");
    return 0;
}
