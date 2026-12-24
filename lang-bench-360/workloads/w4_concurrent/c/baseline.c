#define _GNU_SOURCE
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define NUM_SHARDS 16
#define KEYS_PER_SHARD 256
#define NUM_THREADS 8
#define OPS_PER_THREAD 500000

typedef struct {
    pthread_mutex_t lock;
    int64_t values[KEYS_PER_SHARD];
    int64_t writes;
} __attribute__((aligned(64))) Shard;

static Shard shards[NUM_SHARDS];

typedef struct {
    int tid;
    int64_t reads;
    int64_t writes;
    int64_t hits;
    int64_t p99_ns;
} ThreadResult;

static inline int64_t now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + ts.tv_nsec;
}

static int cmp_i64(const void *a, const void *b) {
    int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return (x > y) - (x < y);
}

static void *worker(void *arg) {
    ThreadResult *r = (ThreadResult *)arg;
    uint64_t rng = 0x9E3779B97F4A7C15ULL ^ ((uint64_t)(r->tid + 1) * 0xBF58476D1CE4E5B9ULL);
    int64_t reads = 0, writes = 0, hits = 0;
    // Sample every 64th op latency for p99
    int sample_cap = OPS_PER_THREAD / 64;
    int64_t *samples = malloc((size_t)sample_cap * sizeof(int64_t));
    int sc = 0;

    for (int i = 0; i < OPS_PER_THREAD; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        int is_write = ((rng >> 32) % 5ULL) == 0;
        // Hot-key skew: 50% hit first 32 keys
        int key = ((rng >> 35) & 1ULL) ? (int)((rng >> 40) & 31ULL) : (int)((rng >> 40) & 4095ULL);
        int shard = key & (NUM_SHARDS - 1);
        int slot = (key >> 4) & (KEYS_PER_SHARD - 1);

        int do_sample = ((i & 63) == 0) && (sc < sample_cap);
        int64_t t0 = do_sample ? now_ns() : 0;

        pthread_mutex_lock(&shards[shard].lock);
        if (is_write) {
            shards[shard].values[slot] = (int64_t)(rng & 0xFFFFULL) + 1;
            shards[shard].writes++;
            writes++;
        } else {
            if (shards[shard].values[slot] != 0) hits++;
            reads++;
        }
        pthread_mutex_unlock(&shards[shard].lock);

        if (do_sample) {
            samples[sc++] = now_ns() - t0;
        }
    }

    qsort(samples, (size_t)sc, sizeof(int64_t), cmp_i64);
    r->reads = reads;
    r->writes = writes;
    r->hits = hits;
    r->p99_ns = samples[(sc * 99) / 100];
    free(samples);
    return NULL;
}

int main(void) {
    for (int s = 0; s < NUM_SHARDS; s++) {
        pthread_mutex_init(&shards[s].lock, NULL);
        for (int k = 0; k < KEYS_PER_SHARD; k++) shards[s].values[k] = k + 1;
        shards[s].writes = 0;
    }

    pthread_t th[NUM_THREADS];
    ThreadResult res[NUM_THREADS];
    for (int i = 0; i < NUM_THREADS; i++) {
        res[i].tid = i;
        pthread_create(&th[i], NULL, worker, &res[i]);
    }

    int64_t total_reads = 0, total_writes = 0, total_hits = 0, max_p99 = 0;
    for (int i = 0; i < NUM_THREADS; i++) {
        pthread_join(th[i], NULL);
        total_reads += res[i].reads;
        total_writes += res[i].writes;
        total_hits += res[i].hits;
        if (res[i].p99_ns > max_p99) max_p99 = res[i].p99_ns;
    }

    int64_t shard_writes = 0;
    for (int s = 0; s < NUM_SHARDS; s++) {
        shard_writes += shards[s].writes;
        pthread_mutex_destroy(&shards[s].lock);
    }
    if (shard_writes != total_writes) {
        fprintf(stderr, "WRITE INTEGRITY MISMATCH\n");
        return 2;
    }

    printf("W4 threads=%d ops=%lld reads=%lld writes=%lld hits=%lld p99_ns=%lld\n",
           NUM_THREADS, (long long)(total_reads + total_writes),
           (long long)total_reads, (long long)total_writes,
           (long long)total_hits, (long long)max_p99);
    return 0;
}
