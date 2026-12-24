/* Call the emitted PRPL function on real threads even when cap preserves
 * the order of its effects. All workers share the same log destination. */
#define main prpl_log_fixture
#include "main.c"
#undef main

enum { WORKERS = 8, LINES = 400 };
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER;
static size_t waiting;

static void start_together(void) {
    pthread_mutex_lock(&lock);
    if (++waiting == WORKERS)
        pthread_cond_broadcast(&ready);
    else
        while (waiting != WORKERS)
            pthread_cond_wait(&ready, &lock);
    pthread_mutex_unlock(&lock);
}

static void *emit_events(void *arg) {
    g_prpl_is_worker_thread = true;
    start_together();
    for (int i = *(int *)arg; i < LINES; i += WORKERS) {
        prpl_val_t row = pv_int(i);
        (void)prpl_fn_record_event(NULL, 1, &row);
        if (g_prpl_in_fault)
            abort();
    }
    prpl_rt_thread_cleanup();
    return NULL;
}

int main(void) {
    pthread_t workers[WORKERS];
    int first[WORKERS];
    for (int i = 0; i < WORKERS; ++i) {
        first[i] = i;
        if (pthread_create(&workers[i], NULL, emit_events, first + i))
            return EXIT_FAILURE;
    }
    for (int i = 0; i < WORKERS; ++i)
        if (pthread_join(workers[i], NULL))
            return EXIT_FAILURE;
    return EXIT_SUCCESS;
}
