// Diagnostic build only. A single monotonic epoch covers all HTTP and cap workers.
#include <assert.h>
enum trace_lock { CATALOG_READ, CATALOG_WRITE, SCHEDULE, CAP, OTEL, FILES, GREP, LOCK_COUNT };
static const char *trace_names[] = {"catalog.read", "catalog.write", "schedule", "cap",
                                    "otel.writer",  "filesystem",    "grep"};
typedef struct {
    atomic_uint_fast64_t calls, wait, hold, sleep;
} trace_counter;
static trace_counter trace_counts[LOCK_COUNT];
static _Thread_local uint64_t trace_entered[LOCK_COUNT];
static _Thread_local unsigned trace_catalog;
static uint64_t trace_now(void) {
    struct timespec t;
    assert(!clock_gettime(CLOCK_MONOTONIC, &t));
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static void trace_acquired(unsigned id, uint64_t start) {
    uint64_t now = trace_now();
    assert(!trace_entered[id]);
    trace_entered[id] = now;
    atomic_fetch_add(&trace_counts[id].calls, 1);
    atomic_fetch_add(&trace_counts[id].wait, now - start);
}
static void trace_leave(unsigned id) {
    assert(trace_entered[id]);
    atomic_fetch_add(&trace_counts[id].hold, trace_now() - trace_entered[id]);
    trace_entered[id] = 0;
}
static void trace_mutex(pthread_mutex_t *mutex, unsigned id) {
    uint64_t start = trace_now();
    assert(!pthread_mutex_lock(mutex));
    trace_acquired(id, start);
}
static void trace_rw(pthread_rwlock_t *lock, unsigned id) {
    uint64_t start = trace_now();
    int error = id == CATALOG_READ ? pthread_rwlock_rdlock(lock) : pthread_rwlock_wrlock(lock);
    assert(!error);
    trace_catalog = id;
    trace_acquired(id, start);
}
static void trace_sleep(pthread_cond_t *cond, pthread_mutex_t *mutex, unsigned id) {
    trace_leave(id);
    uint64_t start = trace_now();
    assert(!pthread_cond_wait(cond, mutex));
    trace_entered[id] = trace_now();
    atomic_fetch_add(&trace_counts[id].sleep, trace_entered[id] - start);
}
typedef struct {
    uint64_t recv, decode, enqueue, reply;
} trace_http;
typedef struct {
    uint64_t dequeue, scale, plan, publish, end, swap;
    void *owner;
} trace_segment;
static trace_http trace_batches[64];
static trace_segment trace_jobs[8192];
static _Thread_local trace_http trace_request;
static _Thread_local trace_segment *trace_job;
static atomic_uint trace_batch_count, trace_job_count, trace_queries;
static void trace_output(void) {
    uint64_t start = trace_batches[0].recv;
    printf("batch recv_start_ms decode_end_ms enqueue_end_ms http_reply_ms\n");
    for (unsigned i = 0; i < trace_batch_count; i++) {
        trace_http b = trace_batches[i];
        printf("%u %.6f %.6f %.6f %.6f\n", i, (b.recv - start) / 1e6, (b.decode - start) / 1e6,
               (b.enqueue - start) / 1e6, (b.reply - start) / 1e6);
    }
    puts("job segment dequeue_ms scale_end_ms plan_end_ms publish_start_ms publish_end_ms swap_ms");
    void *owners[8] = {0};
    for (unsigned i = 0; i < trace_job_count; i++) {
        trace_segment s = trace_jobs[i];
        unsigned lane = 0;
        while (lane < 8 && owners[lane] && owners[lane] != s.owner)
            ++lane;
        assert(lane < 8 && s.swap);
        owners[lane] = s.owner;
        printf("%u %u %.6f %.6f ", i, lane, (s.dequeue - start) / 1e6, (s.scale - start) / 1e6);
        if (s.plan)
            printf("%.6f %.6f %.6f ", (s.plan - start) / 1e6, (s.publish - start) / 1e6,
                   (s.end - start) / 1e6);
        else
            printf("bootstrap bootstrap bootstrap ");
        printf("%.6f\n", (s.swap - start) / 1e6);
    }
    fflush(stdout);
}
static void trace_totals(unsigned query) {
    printf("lock_snapshot query=%u calls wait_ns hold_ns condition_sleep_and_reacquire_ns\n",
           query);
    for (unsigned i = 0; i < LOCK_COUNT; ++i) {
        trace_counter *c = &trace_counts[i];
        printf("%s %ju %ju %ju %ju\n", trace_names[i], (uintmax_t)c->calls, (uintmax_t)c->wait,
               (uintmax_t)c->hold, (uintmax_t)c->sleep);
    }
    fflush(stdout);
}
