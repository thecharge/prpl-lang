#include "prpl_bpe.h"
#include <assert.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <string.h>

static _Atomic int64_t active;
static _Atomic unsigned completed;
static _Atomic bool done;

static void check_batch(int64_t handle) {
    uint8_t input[] = "Hello, PRPL!Hello, PRPL!";
    uint64_t starts[] = {0, 12, 12, 24}, ends[4];
    int32_t expected[] = {39, 1104, 296, 11, 984, 0, 39, 1104, 296, 11, 984, 0};
    int32_t *ids = NULL;
    uint32_t status = prpl_bpe_batch_v1(handle, input, 24, starts, 3, &ids, ends);
    if (status == PRPL_V1_STATE) {
        assert(!ids);
        return;
    }
    assert(!status && ids && !memcmp(ids, expected, sizeof(expected)));
    assert(ends[0] == 0 && ends[1] == 6 && ends[2] == 6 && ends[3] == 12);
    prpl_free((char *)ids);
    atomic_fetch_add(&completed, 1);
}

static void *read_batches(void *unused) {
    (void)unused;
    while (!atomic_load(&done))
        check_batch(atomic_load(&active));
    return NULL;
}

static int64_t open_model(const char *path) {
    uint64_t vocab = 0;
    int64_t handle = prpl_bpe_open_v1(path, &vocab);
    assert(vocab == 2048 && handle > 0);
    return handle;
}

static void random_bytes(int64_t handle) {
    uint32_t seed = 802;
    uint8_t input[2048];
    for (size_t n = 1; n <= sizeof(input); n += 7) {
        for (size_t i = 0; i < n; i++) {
            seed = seed * 1664525u + 1013904223u;
            input[i] = (uint8_t)(seed >> 24);
        }
        uint64_t starts[] = {0, n}, ends[2], size;
        int32_t *ids = NULL;
        uint8_t *bytes = NULL;
        assert(!prpl_bpe_batch_v1(handle, input, n, starts, 1, &ids, ends));
        assert(!prpl_bpe_bytes_v1(handle, ids, ends[1], &bytes, &size));
        assert(size == n && !memcmp(input, bytes, n));
        prpl_free((char *)ids);
        prpl_free((char *)bytes);
    }
}

static void stream_boundary(int64_t handle) {
    uint8_t input[65537];
    memset(input, 'x', sizeof(input));
    uint64_t used = 0, count = 0;
    int32_t *triples = NULL;
    assert(prpl_bpe_scan_v1(handle, input, sizeof(input), 1, &used, &triples, &count) ==
           PRPL_V1_BOUNDS);
    assert(prpl_bpe_scan_v1(handle, input, 65536, 0, &used, &triples, &count) == PRPL_V1_BOUNDS);
    assert(!triples);
    input[60000] = '\n';
    assert(!prpl_bpe_scan_v1(handle, input, 65536, 0, &used, &triples, &count));
    assert(used == 60001 && count > 0 && triples[3 * count - 1] == 60001);
    prpl_free((char *)triples);
    triples = NULL;
    input[0] = 0xf0;
    assert(prpl_bpe_scan_v1(handle, input, 1, 1, &used, &triples, &count) == PRPL_V1_ENCODING);
    assert(!triples);
    assert(!prpl_bpe_scan_v1(handle, input + 1, 1, 1, &used, &triples, &count));
    assert(count == 1 && used == 1);
    prpl_free((char *)triples);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    int64_t current = open_model(argv[1]);
    random_bytes(current);
    stream_boundary(current);
    atomic_store(&active, current);
    pthread_t workers[3];
    for (unsigned i = 0; i < 3; i++)
        assert(!pthread_create(&workers[i], NULL, read_batches, NULL));
    for (unsigned i = 0; i < 20; i++) {
        unsigned last = atomic_load(&completed);
        int64_t next = open_model(argv[1]);
        while (atomic_load(&completed) == last) {
        }
        atomic_store(&active, next);
        assert(!prpl_bpe_close_v1(current));
        assert(prpl_bpe_close_v1(current) == PRPL_V1_STATE);
        uint64_t ends[1], starts[] = {0};
        int32_t *ids = NULL;
        assert(prpl_bpe_batch_v1(current, NULL, 0, starts, 0, &ids, ends) == PRPL_V1_STATE);
        current = next;
    }
    atomic_store(&done, true);
    for (unsigned i = 0; i < 3; i++)
        assert(!pthread_join(workers[i], NULL));
    assert(!prpl_bpe_close_v1(current));
    return 0;
}
