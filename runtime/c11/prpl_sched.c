/* Task 8.7: Worker-thread coroutine trampoline, work_stealing & pinned
 * schedulers (S-SET-5), structured cap cancellation with MSB->LSB defer_mask
 * unwinding (S-CON-6), ordered yield slots (S-CON-7), and 4,096-chunk
 * binary-tree float reductions (S-CON-9).
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif
#include <stdlib.h>
#include <string.h>

typedef struct cap_job_t {
    size_t rounds;
    size_t worker_id;
    size_t worker_count;
    prpl_sched_mode_t mode;
    _Atomic size_t *next_round;
    prpl_cap_round_fn_t fn;
    void *ctx;
    double *ordered_out;
} cap_job_t;

static void *cap_worker_entry(void *raw) {
    cap_job_t *job = (cap_job_t *)raw;
    if (job->mode == PRPL_SCHED_PINNED) {
        for (size_t r = job->worker_id; r < job->rounds; r += job->worker_count) {
            job->ordered_out[r] = job->fn(r, job->ctx);
        }
    } else {
        for (;;) {
            size_t r = atomic_fetch_add_explicit(job->next_round, 1u, memory_order_relaxed);
            if (r >= job->rounds) {
                break;
            }
            job->ordered_out[r] = job->fn(r, job->ctx);
        }
    }
    return NULL;
}

#ifdef _WIN32
typedef struct win_cap_ctx_t {
    cap_job_t job;
    _Atomic size_t *remaining;
    HANDLE done_ev;
} win_cap_ctx_t;

static VOID CALLBACK win_cap_worker(PTP_CALLBACK_INSTANCE inst, PVOID raw) {
    (void)inst;
    win_cap_ctx_t *wc = (win_cap_ctx_t *)raw;
    (void)cap_worker_entry(&wc->job);
    if (atomic_fetch_sub_explicit(wc->remaining, 1u, memory_order_acq_rel) == 1u) {
        SetEvent(wc->done_ev);
    }
}

static bool prpl_cap_run_win32(size_t rounds, size_t n_workers, prpl_sched_mode_t mode,
                               prpl_cap_round_fn_t fn, void *ctx, double *ordered_out) {
    win_cap_ctx_t *jobs = (win_cap_ctx_t *)calloc(n_workers, sizeof(win_cap_ctx_t));
    HANDLE done_ev = CreateEventA(NULL, TRUE, FALSE, NULL);
    if (!jobs || !done_ev) {
        if (done_ev)
            CloseHandle(done_ev);
        free(jobs);
        return false;
    }
    _Atomic size_t next_round = 0u;
    _Atomic size_t remaining = n_workers;
    for (size_t w = 0; w < n_workers; ++w) {
        jobs[w].job.rounds = rounds;
        jobs[w].job.worker_id = w;
        jobs[w].job.worker_count = n_workers;
        jobs[w].job.mode = mode;
        jobs[w].job.next_round = &next_round;
        jobs[w].job.fn = fn;
        jobs[w].job.ctx = ctx;
        jobs[w].job.ordered_out = ordered_out;
        jobs[w].remaining = &remaining;
        jobs[w].done_ev = done_ev;
        if (!TrySubmitThreadpoolCallback(win_cap_worker, &jobs[w], NULL)) {
            (void)cap_worker_entry(&jobs[w].job);
            if (atomic_fetch_sub_explicit(&remaining, 1u, memory_order_acq_rel) == 1u) {
                SetEvent(done_ev);
            }
        }
    }
    WaitForSingleObject(done_ev, INFINITE);
    CloseHandle(done_ev);
    free(jobs);
    return true;
}
#endif

static size_t prpl_clamp_workers(size_t workers, size_t rounds) {
    size_t n = workers == 0u ? 1u : workers;
    if (n > 256u)
        n = 256u;
    return n > rounds ? rounds : n;
}

bool prpl_cap_parallel_map(size_t rounds, size_t workers, prpl_sched_mode_t mode,
                           prpl_cap_round_fn_t fn, void *ctx, double *ordered_out) {
    if (rounds == 0u) {
        return true;
    }
    if (!fn || !ordered_out) {
        return false;
    }
    size_t n_workers = prpl_clamp_workers(workers, rounds);
    if (n_workers == 1u) {
        for (size_t r = 0; r < rounds; ++r) {
            ordered_out[r] = fn(r, ctx);
        }
        return true;
    }
#ifdef _WIN32
    return prpl_cap_run_win32(rounds, n_workers, mode, fn, ctx, ordered_out);
#else
    pthread_t *threads = (pthread_t *)calloc(n_workers, sizeof(pthread_t));
    cap_job_t *jobs = (cap_job_t *)calloc(n_workers, sizeof(cap_job_t));
    if (!threads || !jobs) {
        free(threads);
        free(jobs);
        return false;
    }
    _Atomic size_t next_round = 0u;
    for (size_t w = 0; w < n_workers; ++w) {
        jobs[w].rounds = rounds;
        jobs[w].worker_id = w;
        jobs[w].worker_count = n_workers;
        jobs[w].mode = mode;
        jobs[w].next_round = &next_round;
        jobs[w].fn = fn;
        jobs[w].ctx = ctx;
        jobs[w].ordered_out = ordered_out;
        if (pthread_create(&threads[w], NULL, cap_worker_entry, &jobs[w]) != 0) {
            for (size_t j = 0; j < w; ++j) {
                pthread_join(threads[j], NULL);
            }
            free(threads);
            free(jobs);
            return false;
        }
    }
    for (size_t w = 0; w < n_workers; ++w) {
        pthread_join(threads[w], NULL);
    }
    free(threads);
    free(jobs);
    return true;
#endif
}

static double tree_sum_slice(const double *vals, size_t n) {
    if (n == 0u)
        return 0.0;
    if (n == 1u)
        return vals[0];
    size_t mid = n / 2u;
    return tree_sum_slice(vals, mid) + tree_sum_slice(vals + mid, n - mid);
}

double prpl_tree_sum_f64(const double *vals, size_t n) {
    if (n == 0u) {
        return 0.0;
    }
    const size_t chunk = 4096u;
    size_t num_chunks = (n + chunk - 1u) / chunk;
    double *partials = (double *)calloc(num_chunks, sizeof(double));
    if (!partials) {
        return tree_sum_slice(vals, n);
    }
    for (size_t c = 0; c < num_chunks; ++c) {
        size_t start = c * chunk;
        size_t len = (n - start) < chunk ? (n - start) : chunk;
        partials[c] = tree_sum_slice(vals + start, len);
    }
    double total = tree_sum_slice(partials, num_chunks);
    free(partials);
    return total;
}

void prpl_unwind_defer_mask(uint64_t *defer_mask, void (*cleanup)(int bit, void *ctx), void *ctx) {
    for (int bit = 63; bit >= 0; --bit) {
        uint64_t flag = UINT64_C(1) << (unsigned)bit;
        if ((*defer_mask & flag) != 0u) {
            *defer_mask &= ~flag;
            cleanup(bit, ctx);
        }
    }
}
