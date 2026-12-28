/* Exercise one generated runtime under controlled resource failures. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

static int fail_at, started, joined, fail_alloc, interrupt_read, fail_read;

static int checked_barrier(pthread_barrier_t *barrier, const pthread_barrierattr_t *attr,
                           unsigned count) {
    return fail_at == 0 ? EAGAIN : pthread_barrier_init(barrier, attr, count);
}

static int checked_create(pthread_t *thread, const pthread_attr_t *attr, void *(*run)(void *),
                          void *arg) {
    if (started + 1 == fail_at)
        return EAGAIN;
    ++started;
    return pthread_create(thread, attr, run, arg);
}

static int checked_join(pthread_t thread, void **result) {
    int status = pthread_join(thread, result);
    if (!status)
        ++joined;
    return status;
}

static void *checked_malloc(size_t size) {
    if (fail_alloc && size == 3 * sizeof(int64_t))
        return NULL;
    return malloc(size);
}

static ssize_t checked_read(int fd, void *buf, size_t count, off_t offset) {
    if (interrupt_read) {
        interrupt_read = 0;
        errno = EINTR;
        return -1;
    }
    if (fail_read) {
        errno = EIO;
        return -1;
    }
    return pread(fd, buf, count, offset);
}

#define pthread_barrier_init checked_barrier
#define pthread_create checked_create
#define pthread_join checked_join
#define malloc checked_malloc
#define pread checked_read
#define main fixture_main
#include "runtime.c"
#undef main

static int radix(int n, int fail) {
    static int64_t data[65536];
    for (int i = 0; i < n; ++i)
        data[i] = n - i;
    fail_at = fail;
    started = joined = 0;
    prpl_uvec_i64_t result = prpl_usort_radix_parallel_i64((prpl_uvec_i64_t){data, n, NULL, 0});
    int expected = n < 65536 || fail == 0 ? 0 : fail - 1;
    if (started != expected || joined != expected || result.len != n)
        return 10;
    for (int i = 0; i < n; ++i)
        if (result.data[i] != i + 1)
            return 11;
    return 0;
}

static int lines(int shard) {
    prpl_uline_reader_t reader;
    prpl_utext_t line;
    interrupt_read = 1;
    if (!prpl_uline_open_shard(&reader, (prpl_utext_t){"data", 4}, shard, 2))
        return 12;
    while (prpl_uline_next(&reader, &line))
        printf("%.*s\n", (int)line.len, line.ptr);
    prpl_uline_close(&reader);
    return interrupt_read;
}

int main(int argc, char **argv) {
    if (argc != 2)
        return 13;
    switch (argv[1][0]) {
    case 'r':
        for (int fail = 0; fail <= 8; ++fail)
            if (radix(65536, fail))
                return 14;
        return radix(65535, 8);
    case 'm':
        fail_alloc = 1;
        (void)pv_std_sort_f64_argsort((prpl_uvec_f64_t){(double[]){3.0, 1.0, 1.0}, 3});
        return 15;
    case 'f':
        return fixture_main(argc, argv);
    case 'a':
    case 'e':
        fail_read = 1;
        return lines(argv[1][0] == 'a');
    case 's': {
        prpl_uline_reader_t reader;
        prpl_utext_t line;
        if (!prpl_uline_open(&reader, (prpl_utext_t){".", 1}))
            return 16;
        (void)prpl_uline_next(&reader, &line);
        return 17;
    }
    default:
        return lines(0) || lines(1);
    }
}
