// Time the full generated operation and compare every output bit before measurement.
#define main prpl_array_fixture
#include "main.c"
#undef main
// Zig enables NDEBUG in optimized builds. The benchmark must still run every check.
static void require_result(bool valid) {
    if (!valid)
        abort();
}

static volatile double consume;
static uint32_t sequence = 19483;
static uint32_t next_word(void) {
    sequence = 1664525u * sequence + 1013904223u;
    return sequence;
}
static double elapsed_ns(void) {
    struct timespec stamp;
    require_result(clock_gettime(CLOCK_MONOTONIC, &stamp) == 0);
    return 1e9 * (double)stamp.tv_sec + (double)stamp.tv_nsec;
}
static prpl_val_t input_matrix(int64_t n, int64_t m, int offset) {
    pv_num_t a = {.rank = 2, .shape = {n, m}, .kind = PV_FLOAT};
    a.data = pv_num_alloc(PV_FLOAT, n * m + offset, 1);
    a.step[0] = 8 * m;
    a.step[1] = 8;
    if (offset) {
        a.offset = 8;
        a.data.as.list->numbers[0] = NAN;
    }
    for (int64_t i = 0; i < n * m; ++i)
        a.data.as.list->numbers[i + offset] = ((double)(next_word() % 251) - 125.0) / 13.0;
    return pv_num_record(&a, true);
}
static prpl_val_t data_of(prpl_val_t result) { return pv_rec_get_field(result, "data"); }
static double timed(const prpl_val_t *args, bool blocked, int repeats) {
    prpl_arena_mark_t mark = prpl_arena_save();
    const double start = elapsed_ns();
    for (int j = 0; j < repeats; ++j) {
        prpl_val_t data =
            data_of(pv_product_run(false, args, 1, blocked ? PV_MATMUL_PANEL : PV_MATMUL_SCALAR));
        consume = data.as.list->numbers[j % data.as.list->len];
        prpl_arena_rewind(mark);
    }
    const double end = elapsed_ns();
    require_result(g_prpl_live_bytes == mark.live);
    require_result(end > start);
    return (end - start) / (double)repeats;
}
static void check_equal(const prpl_val_t *args, int64_t size, bool packed) {
    pv_num_pair p = {0};
    require_result(!pv_num_read(&p.a, args[0]) && !pv_num_read(&p.b, args[1]));
    require_result(!pv_product_plan(&p, false, 1));
    require_result(pv_product_blocked(&p) == packed);
    prpl_val_t baseline = data_of(pv_product_run(false, args, 1, PV_MATMUL_SCALAR));
    if (packed)
        require_result(
            memcmp(baseline.as.list->numbers, p.out.data.as.list->numbers, (size_t)size * 8) == 0);
    prpl_val_t candidate = data_of(pv_product_run(false, args, 1, PV_MATMUL_PANEL));
    prpl_val_t choice = data_of(pv_num_product(false, args, 1));
    require_result(choice.as.list->len == size);
    require_result(memcmp(baseline.as.list->numbers, choice.as.list->numbers, (size_t)size * 8) ==
                   0);
    require_result(baseline.as.list->len == size && candidate.as.list->len == size);
    require_result(
        memcmp(baseline.as.list->numbers, candidate.as.list->numbers, (size_t)size * 8) == 0);
}
static void compare(int64_t n, int64_t k, int64_t m, int repeats) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {input_matrix(n, k, 0), input_matrix(k, m, 0)};
    check_equal(args, n * m, true);
    for (int j = 0; j < 10; ++j) {
        bool first = next_word() >> 31;
        double a = timed(args, first, repeats);
        double b = timed(args, !first, repeats);
        printf("%lld %lld %lld %d %d %d %.1f %.1f\n", (long long)n, (long long)k, (long long)m,
               repeats, j + 1, first, first ? b : a, first ? a : b);
    }
    prpl_arena_rewind(mark);
}
static void tails(void) {
    for (int k = 1; k <= 67; ++k) {
        prpl_arena_mark_t mark = prpl_arena_save();
        prpl_val_t args[] = {input_matrix(3, k, 1), input_matrix(k, 71 - k, 1)};
        check_equal(args, 3 * (71 - k), true);
        prpl_arena_rewind(mark);
    }
    for (int k = 4095; k <= 4097; ++k) {
        prpl_arena_mark_t mark = prpl_arena_save();
        prpl_val_t args[] = {input_matrix(1, k, 0), input_matrix(k, 1, 0)};
        double *left = data_of(args[0]).as.list->numbers,
               *right = data_of(args[1]).as.list->numbers;
        for (int j = 0; j < k; ++j) {
            left[j] = -0.0;
            right[j] = 1.0;
        }
        check_equal(args, 1, k <= 4096);
        left[0] = 1e16;
        left[1] = 1.0;
        left[2] = -1e16;
        left[3] = 2.0;
        check_equal(args, 1, k <= 4096);
        require_result(
            data_of(pv_product_run(false, args, 1, PV_MATMUL_PANEL)).as.list->numbers[0] == 2.0);
        prpl_arena_rewind(mark);
    }
}
#ifndef PRPL_PANEL_PROFILE
int main(int argc, char **argv) {
    (void)argv;
    tails();
    if (argc == 1) {
        compare(4, 4, 4, 1000);
        compare(16, 16, 16, 100);
        compare(64, 64, 64, 5);
        compare(128, 128, 128, 1);
        compare(31, 83, 47, 10);
    }
    prpl_rt_thread_cleanup();
    return 0;
}
#endif
