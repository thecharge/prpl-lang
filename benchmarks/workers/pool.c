/* Run the generated scheduler with a barrier so every lane must participate. */
#define main prpl_application_main
#include "runtime.c"
#undef main

static pthread_barrier_t entry;
static _Atomic unsigned visits[7], active, peak;
static size_t results[7];

static void check(int ok) {
    if (!ok)
        abort();
}

static void square(void *arg, size_t index) {
    size_t width = *(size_t *)arg;
    check(index < 7 && atomic_fetch_add(&visits[index], 1) == 0);
    check(prpl_stride == width && prpl_lane == index % width);
    unsigned concurrent = atomic_fetch_add(&active, 1) + 1;
    unsigned seen = atomic_load(&peak);
    while (seen < concurrent && !atomic_compare_exchange_weak(&peak, &seen, concurrent)) {
    }
    if (index < width) {
        int result = pthread_barrier_wait(&entry);
        check(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
    }
    results[index] = (index + 1) * (index + 1);
    atomic_fetch_sub(&active, 1);
}

int main(void) {
    for (int round = 0; round < 32; ++round) {
        size_t width = 1u + (unsigned)round % 4u;
        prpl_cap_start((int64_t)width);
        check(prpl_caps.size + 1 == width);
        check(!pthread_barrier_init(&entry, NULL, (unsigned)width));
        prpl_run_lanes(7, square, &width);
        check(!pthread_barrier_destroy(&entry));
        for (size_t i = 0; i < 7; ++i) {
            check(atomic_exchange(&visits[i], 0) == 1);
            check(results[i] == (i + 1) * (i + 1));
        }
        check(!atomic_load(&active) && atomic_exchange(&peak, 0) == width);
        prpl_cap_shutdown();
        check(!prpl_caps.threads && !prpl_caps.size && !prpl_caps.head && !prpl_caps.tail &&
              !prpl_run_lanes);
    }
    puts("32 starts, 224 results");
    return 0;
}
