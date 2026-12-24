/* Compile this header into a local trace build. Serialize the clock with its log entry. */
#ifndef PRPL_OBSERVE_LESSON
#define PRPL_OBSERVE_LESSON
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static void record_cap(const char *event, int64_t index, size_t width, size_t lane) {
    static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
    pthread_mutex_lock(&lock);
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now))
        abort();
    fprintf(stderr, "cap %s %lld %zu %zu %lld\n", event, (long long)index, width, lane,
            (long long)now.tv_sec * 1000000000 + now.tv_nsec);
    pthread_mutex_unlock(&lock);
}
#define PRPL_OBSERVE_CAP(event, index, width, lane) record_cap(#event, index, width, lane)
#endif
