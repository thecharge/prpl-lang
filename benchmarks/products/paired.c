/* Time every eligible implementation on the same buffers in randomized order. */
#define PRPL_PAIRED_PROFILE
#include "../../tests/hooks/product_host.c"
#include <sys/resource.h>

static void round_trip(variant *table, size_t count, int8_t *a, int8_t *b, int n, int offset,
                       int round) {
    for (size_t i = count; i > 1; --i) {
        size_t j = draw() % i;
        variant temp = table[i - 1];
        table[i - 1] = table[j];
        table[j] = temp;
    }
    int reps = 8000000 / n;
    int64_t value = reference(a, b, n);
    for (size_t i = 0; i < count; ++i) {
        double ns = measure(table[i].fn, a, b, n, reps);
        printf("%d %d %d %zu %s %d %lld %.6f\n", n, offset, round, i, table[i].name, reps,
               (long long)value, ns);
    }
}

int main(void) {
    variant table[6];
    size_t count = variants(table);
    boundary(table, count);
    _Alignas(64) int8_t x[65540], y[65540];
    fill(x, y, sizeof(x));
    const int sizes[] = {32, 33, 64, 65, 128, 129, 1536, 1537, 4096, 4097, 65536, 65537};
    for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); ++i)
        for (int align = 0; align < 2; ++align)
            for (int trial = 0; trial < 10; ++trial)
                round_trip(table, count, x + align, y + 3 * align, sizes[i], align, trial);
    struct rusage usage;
    assert(!getrusage(RUSAGE_SELF, &usage));
    printf("peak %ld\n", usage.ru_maxrss);
    return 0;
}
