// Compare complete emitted operations on the same immutable input buffers.
#define main prpl_signal_fixture
#include "main.c"
#undef main
#include <assert.h>

static volatile double consume;
static double elapsed_ns(void) {
    struct timespec stamp;
    assert(clock_gettime(CLOCK_MONOTONIC, &stamp) == 0);
    return 1e9 * (double)stamp.tv_sec + (double)stamp.tv_nsec;
}

static double timed_signal(const char *op, const prpl_val_t *args, int repeats) {
    prpl_arena_mark_t mark = prpl_arena_save();
    const double begin = elapsed_ns();
    for (int j = 0; j < repeats; ++j) {
        prpl_val_t result = pv_std_signal(op, 3, args, 1);
        consume = result.as.list->numbers[j % result.as.list->len];
        prpl_arena_rewind(mark);
    }
    const double end = elapsed_ns();
    assert(g_prpl_live_bytes == mark.live);
    return (end - begin) / repeats;
}

static int order_ns(const void *a, const void *b) {
    double left = *(const double *)a, right = *(const double *)b;
    return (left > right) - (left < right);
}

static void compare_signal(int64_t n) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {pv_num_alloc(PV_FLOAT, n, 1), pv_num_alloc(PV_FLOAT, n, 1),
                         pv_text("full")};
    for (int64_t j = 0; j < n; ++j) {
        args[0].as.list->numbers[j] = (double)(j * 31 % 97 - 43) / 16.0;
        args[1].as.list->numbers[j] = (double)(j * 17 % 53 - 33) / 8.0;
    }
    prpl_val_t direct = pv_std_signal("convolve", 3, args, 1);
    prpl_val_t fast = pv_std_signal("fftconvolve", 3, args, 1);
    assert(direct.as.list->len == 2 * n - 1 && fast.as.list->len == 2 * n - 1);
    double error = 0;
    for (int64_t i = 0; i < 2 * n - 1; ++i) {
        double reference = direct.as.list->numbers[i];
        double difference = fabs(reference - fast.as.list->numbers[i]);
        assert(difference <= 2e-8 + 2e-10 * fabs(reference));
        if (difference > error)
            error = difference;
    }
    double scalar[11], fourier[11];
    int repeats = (int)(4096 / n);
    for (int j = 0; j < 11; ++j) {
        if (j % 2) {
            scalar[j] = timed_signal("convolve", args, repeats);
            fourier[j] = timed_signal("fftconvolve", args, repeats);
        } else {
            fourier[j] = timed_signal("fftconvolve", args, repeats);
            scalar[j] = timed_signal("convolve", args, repeats);
        }
    }
    qsort(scalar, 11, sizeof(double), order_ns);
    qsort(fourier, 11, sizeof(double), order_ns);
    printf("%lld %.1f %.1f %.12g\n", (long long)n, scalar[5], fourier[5], error);
    prpl_arena_rewind(mark);
}
int main(void) {
    for (int64_t n = 8; n <= 4096; n *= 2)
        compare_signal(n);
    prpl_rt_thread_cleanup();
    return 0;
}
