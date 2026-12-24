/* Replay the generated array sum tree inside and outside nested pool work. */
#define main prpl_application_main
#include "runtime.c"
#undef main
#include <sys/resource.h>

static void check(int ok) {
    if (!ok)
        abort();
}

static pv_num_t input(int64_t length) {
    const double pattern[] = {1e16, 1, -1e16, 2, 1e-10, 3, -1e-10};
    pv_num_t values = {
        .rank = 1, .shape = {length}, .count = length, .kind = PV_FLOAT, .step = {8}};
    values.data = pv_num_alloc(PV_FLOAT, length, 1);
    for (int64_t i = 0; i < length; ++i)
        values.data.as.list->numbers[i] = pattern[i % 7];
    return values;
}

static void same(double x, double y) { check(memcmp(&x, &y, sizeof(x)) == 0); }
static pthread_barrier_t entry;
static _Atomic unsigned active, peak, processed;

static void counted(void *group, size_t index) {
    check(prpl_stride == 2 && prpl_partition_width == 4);
    unsigned n = atomic_fetch_add(&active, 1) + 1;
    unsigned seen = atomic_load(&peak);
    while (seen < n && !atomic_compare_exchange_weak(&peak, &seen, n)) {
    }
    if (index < 2) {
        int ok = pthread_barrier_wait(&entry);
        check(!ok || ok == PTHREAD_BARRIER_SERIAL_THREAD);
    }
    pv_sum_part(group, index);
    atomic_fetch_add(&processed, 1);
    atomic_fetch_sub(&active, 1);
}

static void observe(size_t count, prpl_lane_action action, void *group) {
    prpl_chunks *chunks = group;
    check(action == prpl_chunk_work && chunks->action == pv_sum_part && count == 9);
    chunks->action = counted;
    prpl_cap_dispatch(count, action, group);
}

static void outer(void *data, size_t index) {
    const pv_lane *lane = data;
    check(prpl_partition_width == 2);
    double sum = pv_lane_total(lane, index == 1, 0.25);
    same(sum, pv_lane_sum(lane, 0, lane->n, index == 1, 0.25));
    check(prpl_partition_width == 2);
}

static void nested(pv_lane lane) {
    lane.n = 32769;
    prpl_cap_start(4);
    prpl_run_lanes = observe;
    check(!pthread_barrier_init(&entry, NULL, 4));
    prpl_cap_dispatch(2, outer, &lane);
    check(!pthread_barrier_destroy(&entry));
    check(!active && peak == 4 && processed == 18 && !prpl_partition_width);
    prpl_cap_shutdown();
}

static void compare(pv_lane lane) {
    const int64_t lengths[] = {32767, 32768, 32769, 61443, 262143, 262144, 262145, 524303};
    for (int width = 1; width <= 4; width++) {
        prpl_cap_start(width);
        for (size_t j = 0; j < sizeof(lengths) / sizeof(lengths[0]); ++j) {
            lane.n = lengths[j];
            for (int op = 0; op < 3; ++op) {
                lane.rhs = op == 2 ? lane.a : NULL;
                double ref = pv_lane_sum(&lane, 0, lane.n, op == 1, 0.25);
                same(ref, pv_lane_total(&lane, op == 1, 0.25));
            }
        }
        prpl_cap_shutdown();
    }
}

static double seconds(void) {
    struct timespec now;
    check(clock_gettime(CLOCK_MONOTONIC, &now) == 0);
    return (double)now.tv_sec + (double)now.tv_nsec * 1e-9;
}

/* Same leaf and merge order, with an explicit scalar bounds check per load. */
static double checked_sum(const pv_lane *lane, int64_t start, int64_t count) {
    if (count > 4096) {
        int64_t left = 4096;
        while (left <= (count - 1) / 2)
            left *= 2;
        double result = checked_sum(lane, start, left);
        return result + checked_sum(lane, start + left, count - left);
    }
    double result = 0.0;
    for (int64_t i = 0; i < count; ++i) {
        int64_t slot = pv_num_slot(lane->a, start + i);
        check(slot >= 0 && slot < lane->a->data.as.list->len);
        result += pv_at(lane->a->data.as.list, slot).as.f;
    }
    return result;
}

static void measure(pv_lane lane, int width) {
    double reference = pv_lane_sum(&lane, 0, lane.n, false, 0);
    same(reference, checked_sum(&lane, 0, lane.n));
    if (width > 0) {
        prpl_cap_start(width);
        check(prpl_caps.size + 1 == (size_t)width);
    }
    same(reference, pv_lane_total(&lane, false, 0));
    double start = seconds();
    for (int r = 0; r < 32; ++r) {
        double value = width < 0 ? checked_sum(&lane, 0, lane.n) : pv_lane_total(&lane, false, 0);
        same(reference, value);
    }
    double elapsed = seconds() - start;
    struct rusage usage;
    check(!getrusage(RUSAGE_SELF, &usage));
    printf("%.9f %a %ld\n", elapsed, reference, usage.ru_maxrss);
    prpl_cap_shutdown();
}

int main(int argc, char **argv) {
    pv_num_t values = input(524303);
    pv_lane lane = {.a = &values, .n = values.count, .step = 1, .stride = 1};
    if (argc == 2) {
        measure(lane, atoi(argv[1]));
        return 0;
    }
    check(!pv_sum_values(&lane, values.count, 1));
    check(!pv_sum_values(&lane, INT64_MAX, 1));
    check(!pv_sum_values(&lane, -1, 1));
    check(pv_sum_values(&lane, values.count - 1, 1) != NULL);
    nested(lane);
    compare(lane);
    puts("4 simultaneous workers, 96 bitwise comparisons");
    return 0;
}
