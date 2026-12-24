/* Only use this queue for independent indexed outputs. Request lanes keep their affinity. */
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
#ifdef __linux__
#include <sys/syscall.h>
#endif
#include <time.h>
static PRPL_TLS size_t prpl_stride;

static inline int prpl_current_node(void) {
#if defined(__linux__) && defined(SYS_getcpu)
    unsigned node;
    if (syscall(SYS_getcpu, NULL, &node, NULL) == 0 && node <= INT_MAX)
        return (int)node;
#endif
    return -1;
}

static uint64_t prpl_chunk_time(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0)
        return 0;
    return (uint64_t)now.tv_sec * 1000000000u + (uint64_t)now.tv_nsec;
}

#ifndef PRPL_CHUNK_NODE
#define PRPL_CHUNK_NODE(lane) prpl_current_node()
#endif
#ifndef PRPL_OBSERVE_CHUNK
#define PRPL_OBSERVE_CHUNK(owner, runner, index, home, here) ((void)0)
#endif

typedef struct {
    _Atomic size_t next;
    _Atomic bool ready;
    int node;
    uint64_t started;
} prpl_chunk_queue;

typedef struct {
    prpl_lane_action action;
    void *context;
    size_t count;
    prpl_chunk_queue lanes[64];
} prpl_chunks;

/* Reserve each lane's first item. The owner and helpers race only for the tail. */
static void prpl_chunk_drain(prpl_chunks *work, size_t owner, size_t runner) {
    (void)runner;
    prpl_chunk_queue *queue = &work->lanes[owner];
    for (;;) {
        size_t index = atomic_fetch_add_explicit(&queue->next, prpl_stride, memory_order_relaxed);
        if (index >= work->count)
            return;
        PRPL_OBSERVE_CHUNK(owner, runner, index, queue->node, work->lanes[runner].node);
        work->action(work->context, index);
    }
}

static bool prpl_remote_due(uint64_t started, uint64_t now) {
    return started && now >= started && now - started >= 250000u;
}

/* Consult a remote queue only after local work runs out and the queue has waited 250 us.
 * Never spin waiting for another lane or a clock. Unknown locality uses the shared pool. */
static void prpl_chunk_help(prpl_chunks *work, size_t lane, bool remote) {
    int node = work->lanes[lane].node;
    for (size_t step = 1; step < prpl_stride; ++step) {
        size_t owner = (lane + step) % prpl_stride;
        prpl_chunk_queue *q = &work->lanes[owner];
        if (!atomic_load_explicit(&q->ready, memory_order_acquire))
            continue;
        bool different = node >= 0 && q->node >= 0 && node != q->node;
        if (different != remote ||
            atomic_load_explicit(&q->next, memory_order_relaxed) >= work->count)
            continue;
        if (remote && !prpl_remote_due(q->started, prpl_chunk_time()))
            continue;
        prpl_chunk_drain(work, owner, lane);
    }
}

static void prpl_chunk_work(void *context, size_t lane) {
    prpl_chunks *work = context;
    if (prpl_stride == 1 || prpl_stride == work->count) {
        work->action(work->context, lane);
        return;
    }
    if (lane >= prpl_stride)
        return;
    prpl_chunk_queue *q = &work->lanes[lane];
    q->node = PRPL_CHUNK_NODE(lane);
    q->started = prpl_chunk_time();
    atomic_store_explicit(&q->next, lane + prpl_stride, memory_order_relaxed);
    atomic_store_explicit(&q->ready, true, memory_order_release);
    work->action(work->context, lane);
    prpl_chunk_drain(work, lane, lane);
    prpl_chunk_help(work, lane, false);
    prpl_chunk_help(work, lane, true);
}

static inline void prpl_run_chunks(size_t count, prpl_lane_action action, void *context) {
    prpl_chunks work = {.action = action, .context = context, .count = count};
    if (count > sizeof(work.lanes) / sizeof(work.lanes[0]))
        prpl_run_lanes(count, action, context);
    else
        prpl_run_lanes(count, prpl_chunk_work, &work);
}
#endif
