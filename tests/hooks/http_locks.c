/* Observe the generated program at pthread admission without modifying its source.
 * Only test code blocks after acquisition. Each stdin byte releases one request. */
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <inttypes.h>
#include <pthread.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>

int __real_pthread_rwlock_rdlock(pthread_rwlock_t *);
int __real_pthread_rwlock_wrlock(pthread_rwlock_t *);

static uint64_t nanos(void) {
    struct timespec time;
    assert(clock_gettime(CLOCK_MONOTONIC, &time) == 0);
    return (uint64_t)time.tv_sec * UINT64_C(1000000000) + (uint64_t)time.tv_nsec;
}

static int observe(pthread_rwlock_t *lock, char mode, int (*acquire)(pthread_rwlock_t *)) {
    fprintf(stderr, "attempt %c\n", mode);
    uint64_t started = nanos();
    int rc = acquire(lock);
    assert(!rc);
    fprintf(stderr, "acquired %c %" PRIu64 "\n", mode, nanos() - started);
    char token;
    assert(read(STDIN_FILENO, &token, 1) == 1);
    return rc;
}

int __wrap_pthread_rwlock_rdlock(pthread_rwlock_t *lock) {
    return observe(lock, 'R', __real_pthread_rwlock_rdlock);
}

int __wrap_pthread_rwlock_wrlock(pthread_rwlock_t *lock) {
    return observe(lock, 'W', __real_pthread_rwlock_wrlock);
}
