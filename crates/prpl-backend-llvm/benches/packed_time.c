/* The timer excludes process launch, initialization, validation and reporting. */
#define main prpl_benchmark_program
#include "generated.c"
#undef main
#include <time.h>

static int64_t (*volatile dot_kernel)(const int8_t *, const int8_t *, int64_t) = pv_signed_product;

static uint64_t nanoseconds(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0)
        abort();
    return (uint64_t)now.tv_sec * UINT64_C(1000000000) + (uint64_t)now.tv_nsec;
}

int main(int argc, char **argv) {
    if (argc != 2)
        return 2;
    uint64_t calls = strtoull(argv[1], NULL, 10);
    enum { length = 20001 };
    static int8_t a[length], b[length];
    for (int i = 0; i < length; i++) {
        a[i] = (int8_t)(i % 251 - 125);
        b[i] = (int8_t)(i % 241 - 120);
    }
    int64_t expected = dot_kernel(a, b, length);
    uint64_t checksum = 0;
    uint64_t start = nanoseconds();
    for (uint64_t i = 0; i < calls; i++)
        checksum += (uint64_t)dot_kernel(a, b, length);
    uint64_t elapsed = nanoseconds() - start;
    if (checksum != calls * (uint64_t)expected)
        return 1;
    printf("%" PRId64 " %" PRIu64 "\n", expected, elapsed);
    return 0;
}
