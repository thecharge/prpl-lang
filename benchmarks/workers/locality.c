/* Exercise the generated scheduler with an explicitly stalled owner.
 * The queue labels are synthetic. Separately observe real first-touch workers. */
#define _GNU_SOURCE
#include <stddef.h>
static int home[2];
static void claim(size_t, size_t, size_t, int, int);
static void touch(size_t *, size_t);
#define PRPL_CHUNK_NODE(lane) (home[lane] == -2 ? prpl_current_node() : home[lane])
#define PRPL_OBSERVE_CHUNK claim
#define PRPL_OBSERVE_SCRATCH touch
#define main prpl_application_main
#include "runtime.c"
#undef main

static void check(int ok) {
    if (!ok)
        abort();
}

static _Atomic unsigned visits[65], stolen[3], local, fallback, helpers;
static size_t answers[65];
static pthread_barrier_t entry;
static _Atomic bool returned;

static void claim(size_t owner, size_t runner, size_t index, int origin, int node) {
    check(owner < 2 && runner < 2);
    if (home[0] != -2)
        check(origin == home[owner] && node == home[runner]);
    check(owner == index % 2 && runner == prpl_lane);
    if (owner != runner)
        ++stolen[origin < 0 || node < 0 ? 2 : origin != node];
}

static void touch(size_t *index, size_t bytes) {
    check(bytes && bytes % sizeof(size_t) == 0);
    for (size_t i = 0; i < bytes / sizeof(size_t); ++i)
        check(!index[i]);
    if (PRPL_CHUNK_NODE(prpl_lane) < 0)
        ++fallback;
    else
        ++local;
    if (g_prpl_is_worker_thread)
        ++helpers;
}

static void compute(void *context, size_t index) {
    check(index < *(size_t *)context && atomic_fetch_add(&visits[index], 1) == 0);
    answers[index] = index * index;
}

static void stall(void *context, size_t index) {
    compute(context, index);
    if (index >= 2)
        return;
    int result = pthread_barrier_wait(&entry);
    check(!result || result == PTHREAD_BARRIER_SERIAL_THREAD);
    if (index == 0) {
        while (!atomic_load(&returned))
            sched_yield();
    } else {
        /* Cross the remote threshold while the other lane still owns unclaimed work. */
        uint64_t start = prpl_chunk_time();
        check(start != 0);
        while (prpl_chunk_time() - start < 250000)
            sched_yield();
    }
}

static void runner(void *context, size_t index) {
    prpl_chunk_work(context, index);
    if (index == 1)
        atomic_store(&returned, true);
}

static void dispatch(size_t count, prpl_lane_action action, void *context) {
    check(action == prpl_chunk_work);
    prpl_cap_dispatch(count, runner, context);
}

static void verify(size_t count) {
    for (size_t i = 0; i < count; ++i) {
        check(atomic_exchange(&visits[i], 0) == 1);
        check(answers[i] == i * i);
        answers[i] = SIZE_MAX;
    }
}

static void compare(int label) {
    size_t count = 63;
    home[1] = label;
    returned = false;
    prpl_run_lanes = dispatch;
    prpl_run_chunks(count, stall, &count);
    prpl_run_lanes = prpl_cap_dispatch;
    verify(count);
    for (int i = 0; i < 3; ++i)
        check(atomic_exchange(&stolen[i], 0) == (i == (label < 0 ? 2 : label) ? 31u : 0u));
}

static void scratch(int label) {
    home[0] = home[1] = label;
    char rows[4 * 32768 + 1];
    for (size_t i = 0; i < 32768; ++i)
        memcpy(rows + 4 * i, "a;3\n", 4);
    rows[sizeof(rows) - 1] = 0;
    pv_fixed_part parts[PRPL_FRAME_GROUP_LANES];
    size_t count = pv_fixed_partition(parts, rows, ';', 0, 1);
    check(count == 16);
    for (size_t i = 0; label == -1 && i < count; ++i) {
        pv_fixed_map *m = &parts[i].map;
        memset(m->index, 0xff, (m->mask + 1) * sizeof(*m->index));
    }
    prpl_run_chunks(count, pv_fixed_scan, parts);
    int64_t total = 0;
    for (size_t i = 0; i < count; ++i) {
        check(parts[i].map.used == 1 && !parts[i].invalid);
        total += parts[i].map.groups[0].count;
        check(parts[i].map.groups[0].lower == 3 * parts[i].rows);
    }
    check(total == 32768);
}

int main(void) {
    check(!prpl_remote_due(0, 500000) && !prpl_remote_due(100, 99));
    check(!prpl_remote_due(1, 250000) && prpl_remote_due(1, 250001));
    prpl_cap_start(2);
    check(prpl_caps.size == 1 && !pthread_barrier_init(&entry, NULL, 2));
    for (int label = -1; label <= 1; ++label)
        compare(label);
    check(!pthread_barrier_destroy(&entry));
    for (size_t n = 0; n <= 65; ++n) {
        prpl_run_chunks(n, compute, &n);
        verify(n);
    }
    scratch(-2);
    check(local == 16 && !fallback && helpers);
    scratch(-1);
    check(local == 16 && fallback == 16);
    prpl_cap_shutdown();
    puts("31 local, 31 remote, 31 unknown steals; 16 worker first touches, 16 fallback");
    return 0;
}
