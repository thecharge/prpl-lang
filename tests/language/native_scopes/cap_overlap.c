// Exercise the generated runtime with two independent submitting threads.
#define main prpl_program_main
#include "test_server.c"
#undef main
#include <assert.h>

static pthread_barrier_t overlap;

static void *meet(void *pointer) {
    size_t *visits = pointer;
    assert(prpl_lane == 1 && prpl_stride == 2);
    assert(prpl_credit && prpl_reserve == 0);
    prpl_claim(32);
    prpl_claim(64);
    assert(atomic_load(prpl_credit) == 3 * PRPL_TREE_PAGE_BYTES);
    assert(prpl_reserve == PRPL_TREE_PAGE_BYTES - 96);
    prpl_refund(96);
    ++*visits;
    int result = pthread_barrier_wait(&overlap);
    assert(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
    return NULL;
}

static void *submit(void *pointer) {
    _Atomic int64_t budget = 4 * PRPL_TREE_PAGE_BYTES;
    prpl_credit = &budget;
    for (size_t i = 0; i < 1000; ++i) {
        prpl_cap_job job = {0};
        prpl_cap_submit(&job, meet, pointer, 2);
        prpl_cap_finish(&job);
        assert(atomic_load(&budget) == 4 * PRPL_TREE_PAGE_BYTES);
        assert(*(size_t *)pointer == i + 1);
    }
    prpl_credit = NULL;
    return NULL;
}

int main(void) {
    pthread_t callers[2];
    size_t visits[2] = {0};
    assert(!pthread_barrier_init(&overlap, NULL, 2));
    prpl_cap_start(3);
    atomic_uint readers = 2;
    prpl_request_readers = &readers;
    prpl_cap_job inline_job = {0};
    prpl_cap_submit(&inline_job, meet, visits, 2);
    assert(inline_job.width == 1);
    prpl_cap_finish(&inline_job);
    prpl_request_readers = NULL;
    for (size_t i = 0; i < 2; ++i)
        assert(!pthread_create(&callers[i], NULL, submit, &visits[i]));
    for (size_t i = 0; i < 2; ++i)
        assert(!pthread_join(callers[i], NULL));
    assert(!pthread_barrier_destroy(&overlap));
    puts("Concurrent cap submissions: 1000 paired worker rendezvous passed.");
    return 0;
}
