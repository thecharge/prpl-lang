/* Exercise the exact definitions included with a compiler-emitted program. */
#define main fixture_entry
#include "main.c"
#undef main
#include <assert.h>
#ifdef NDEBUG
#error "The packed arithmetic probe requires active assertions"
#endif

static void check_dispatch(void) {
#ifdef PRPL_WIDE_PRODUCTS
    unsigned base = bit_XSAVE | bit_OSXSAVE | bit_AVX;
    unsigned wide = bit_AVX2 | bit_AVX512F | bit_AVX512BW;
    unsigned vnni = 1u << 11;
    assert(pv_vector_level(0, wide, vnni, 0xe6) == PV_SCALAR);
    assert(pv_vector_level(base ^ bit_OSXSAVE, wide, vnni, 0xe6) == PV_SCALAR);
    assert(pv_vector_level(base ^ bit_XSAVE, wide, vnni, 0xe6) == PV_SCALAR);
    assert(pv_vector_level(base ^ bit_AVX, wide, vnni, 0xe6) == PV_SCALAR);
    assert(pv_vector_level(base, wide, vnni, 2) == PV_SCALAR);
    assert(pv_vector_level(base, wide ^ bit_AVX2, vnni, 0xe6) == PV_SCALAR);
    assert(pv_vector_level(base, wide ^ bit_AVX512BW, vnni, 0xe6) == PV_AVX2);
    assert(pv_vector_level(base, wide, vnni, 6) == PV_AVX2);
    assert(pv_vector_level(base, wide, 0, 0xe6) == PV_AVX512);
    assert(pv_vector_level(base, wide, vnni, 0xe6) == PV_VNNI);
    printf("host tier %d\n", pv_simd_tier());
#endif
}

static void check_pair(int8_t *a, int8_t *b, int64_t n, int64_t total, int64_t norm) {
    prpl_vlist_t l = {.len = n, .signed_bytes = a}, r = {.len = n, .signed_bytes = b};
    prpl_val_t q = {.tag = PV_LIST, .as.list = &l}, s = {.tag = PV_LIST, .as.list = &r};
    prpl_val_t x = pv_int(7), y = pv_int(-4);
    bool used = pv_try_packed_pair(&x, &y, q, q, s, n);
    assert(used == (n > 0 && n <= 65536));
    assert(x.as.i == (used ? 7 + norm : 7) && y.as.i == (used ? total - 4 : -4));
    assert(!pv_try_packed_pair(&x, &x, q, q, s, n));
    assert(x.as.i == (used ? 7 + norm : 7));
    x = pv_int(INT64_MAX);
    assert(!pv_try_packed_sum(&x, q, q, n) && x.as.i == INT64_MAX);
    assert(!pv_try_packed_sum(&x, q, q, INT64_MAX / 16384 + 1));
}

static void check_bytes(int64_t n, int mode) {
    int8_t *left = malloc((size_t)n + 1), *right = malloc((size_t)n + 3);
    assert(left && right);
    int8_t *a = left + 1, *b = right + 3;
    int64_t total = 0, norm = 0;
    for (int64_t i = 0; i < n; i++) {
        a[i] = mode == 0 ? (int8_t)((i * 37) % 256 - 128) : (mode == 1 ? -128 : 127);
        b[i] = mode == 0 ? (int8_t)((i * 79) % 256 - 128) : -128;
        total += (int64_t)a[i] * b[i];
        norm += (int64_t)a[i] * a[i];
    }
    assert(pv_signed_product(a, b, n) == total);
    assert(pv_signed_product(a, a, n) == norm);
#ifdef PRPL_WIDE_PRODUCTS
    int tier = pv_simd_tier();
    if (tier >= PV_AVX2)
        assert(pv_signed_avx2(a, b, n) == total);
    if (tier >= PV_AVX512)
        assert(pv_signed_wide(a, b, n) == total);
    if (tier >= PV_VNNI)
        assert(pv_signed_vnni(a, b, n) == total);
#endif
    check_pair(a, b, n, total, norm);
    free(left);
    free(right);
}

static bool same(double x, double y) { return !memcmp(&x, &y, sizeof(double)); }

static void check_floats(int64_t n, int mode) {
    double *storage = malloc(((size_t)n + 1) * sizeof(double));
    double *weights = malloc(((size_t)n + 3) * sizeof(double));
    int8_t *codes = malloc((size_t)n + 1);
    assert(storage && weights && codes);
    double *a = storage + 1, *b = weights + 3;
    const double pattern[] = {1e16, 1.0, -1e16, 2.0, 0.0, -0.0, 0x1.0000000000001p0, -1.0};
    double total = 0, asym = 0;
    for (int64_t i = 0; i < n; i++) {
        a[i] = pattern[i % 8];
        b[i] = mode && i % 8 == 6 ? 0x1.ffffffffffffep-1 : 1;
        codes[1 + i] = mode ? (int8_t)(i % 253 - 126) : 1;
        volatile double p = a[i] * b[i], q = a[i] * (double)codes[1 + i];
        total += p;
        asym += q;
    }
    prpl_vlist_t l = {.len = n, .numbers = a}, r = {.len = n, .numbers = b},
                 c = {.len = n, .signed_bytes = codes + 1};
    prpl_val_t x = pv_float(0.0), y = pv_float(0.0);
    assert(pv_float_product(&x, &l, &r, n) && same(total, x.as.f));
    assert(pv_float_signed_product(&y, &l, &c, n) && same(asym, y.as.f));
    prpl_val_t src = {.tag = PV_LIST, .as.list = &l}, row = {.tag = PV_LIST, .as.list = &c};
    x = pv_float(0.0);
    y = pv_float(0.0);
    assert(pv_try_packed_pair(&x, &y, src, row, row, n) == (n > 0));
    assert(same(x.as.f, asym) && same(y.as.f, asym));
    free(storage);
    free(weights);
    free(codes);
}

static int8_t oracle(double value) {
    if (value >= 127.0)
        return 127;
    if (!(value > -127.0))
        return -127;
    return (int8_t)((int)floor((value + 127.0) + 0.5) - 127);
}

static void check_quantization(void) {
    enum { n = 768 };
    double storage[n + 1], *samples = storage + 1;
    int8_t result[n + 2];
    int i = 0;
    for (int k = -127; k < 127; k++) {
        double mid = k + 0.5;
        samples[i++] = nextafter(mid, -INFINITY);
        samples[i++] = mid;
        samples[i++] = nextafter(mid, INFINITY);
    }
    samples[i++] = -INFINITY;
    samples[i++] = INFINITY;
    samples[i++] = NAN;
    samples[i++] = -127;
    samples[i++] = 127;
    samples[i++] = -0.0;
    assert(i == n);
    pv_sq8_range range = {-127, 127, 1};
    for (int j = 0; j < n; j++)
        assert(pv_sq8_one(samples[j], range) == oracle(samples[j]));
#ifdef PRPL_WIDE_PRODUCTS
    if (pv_simd_tier() < PV_AVX2)
        return;
    float buffer[n + 1], *singles = buffer + 1;
    for (int j = 0; j < n; j++)
        singles[j] = (float)samples[j];
    for (int m = 0; m <= n; m++) {
        memset(result, 0x55, sizeof(result));
        int64_t done = pv_sq8_avx2(samples, NULL, result + 1, m, range);
        assert(done == m - m % 4 && result[0] == 0x55 && result[done + 1] == 0x55);
        for (int j = 0; j < done; j++)
            assert(result[j + 1] == oracle(samples[j]));
        memset(result, 0x55, sizeof(result));
        done = pv_sq8_avx2(NULL, singles, result + 1, m, range);
        assert(done == m - m % 4 && result[0] == 0x55 && result[done + 1] == 0x55);
        for (int j = 0; j < done; j++)
            assert(result[j + 1] == oracle(singles[j]));
    }
    puts("768 quantization boundaries and all prefix lengths");
#else
    (void)result;
#endif
}

int main(void) {
    check_quantization();
    check_dispatch();
    for (int64_t n = 0; n <= 129; n++) {
        for (int mode = 0; mode < 3; mode++)
            check_bytes(n, mode);
        for (int mode = 0; mode < 2; mode++)
            check_floats(n, mode);
    }
    const int64_t lengths[] = {1535, 1536, 1537, 65535, 65536, 65537, 131071, 131072, 131073};
    for (size_t i = 0; i < sizeof(lengths) / sizeof(*lengths); i++)
        for (int mode = 0; mode < 3; mode++)
            check_bytes(lengths[i], mode);
    puts("417 integer and 260 ordered floating cases");
    return 0;
}
