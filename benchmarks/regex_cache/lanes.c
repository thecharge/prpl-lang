/* Include exactly one generated runtime in this translation unit. */
#define main prpl_application_main
#include "runtime.c"
#undef main
#define CHECK(expression)                                                                          \
    do {                                                                                           \
        if (!(expression)) {                                                                       \
            fprintf(stderr, "failed line %d: %s\n", __LINE__, #expression);                        \
            abort();                                                                               \
        }                                                                                          \
    } while (0)

#define LANES 8
static pthread_barrier_t sync_point;
static const char pattern[] = "^ticket[0-9]+$";
static const prpl_rx_prog_t *shared[LANES];

static prpl_val_t probe_match(const char *pat, const char *hay, bool icase) {
    return pv_regex_is_match(prpl_utext_from_cstr(pat), prpl_utext_from_cstr(hay), icase);
}

static prpl_val_t checked_match(const char *pat, const char *hay, bool icase) {
    prpl_val_t result = probe_match(pat, hay, icase);
    CHECK(result.tag == PV_BOOL);
    return result;
}

static void sync_lanes(void) {
    int result = pthread_barrier_wait(&sync_point);
    CHECK(result == 0 || result == PTHREAD_BARRIER_SERIAL_THREAD);
}

static void *worker(void *argument) {
    size_t lane = (size_t)argument;
    sync_lanes();
#ifdef BASELINE
    shared[lane] = prpl_rx_cached_compile(pattern, strlen(pattern), false);
#else
    prpl_rx_slot *pinned = prpl_rx_acquire(pattern, strlen(pattern), false);
    CHECK(pinned);
    shared[lane] = pinned->prog;
#endif
    sync_lanes();
    sync_lanes();
    for (unsigned i = 0; i < 2048; ++i) {
        CHECK(checked_match(pattern, "ticket999", false).as.b);
        CHECK(!checked_match(pattern, "Ticket999", false).as.b);
        CHECK(checked_match(pattern, "Ticket999", true).as.b);
        CHECK(probe_match("(", "invalid", false).tag == PV_NULL);
        if (i % 16 == 0) {
            char dynamic[32];
            snprintf(dynamic, sizeof(dynamic), "lane%zu-%u", lane, i);
            CHECK(checked_match(dynamic, dynamic, false).as.b);
            CHECK(!checked_match(dynamic, "missing", false).as.b);
        }
    }
#ifndef BASELINE
    CHECK(pinned->prog == shared[lane]);
    prpl_rx_release(pinned);
#endif
    return NULL;
}

#ifndef BASELINE
/* Only inspect the counts while every lane is parked or joined. */
static size_t programs(void) {
    size_t count = 0;
    for (size_t i = 0; i < PRPL_RX_CACHE_SLOTS; ++i)
        count += g_prpl_rx_cache[i].prog != NULL;
    return count;
}

static void check_replacement(void) {
    prpl_rx_slot *pins[PRPL_RX_CACHE_SLOTS];
    CHECK(g_prpl_rx_cache[0].prog == shared[0]);
    for (unsigned i = 1; i < PRPL_RX_CACHE_SLOTS; ++i) {
        char word[32];
        snprintf(word, sizeof(word), "held%u", i);
        pins[i] = prpl_rx_acquire(word, strlen(word), false);
        CHECK(pins[i] && pins[i]->prog && pins[i]->readers == 1);
    }
    CHECK(programs() == PRPL_RX_CACHE_SLOTS);
    CHECK(checked_match("overflow", "overflow", false).as.b);
    for (unsigned i = 1; i < PRPL_RX_CACHE_SLOTS; ++i) {
        CHECK(pins[i]->readers == 1);
        prpl_rx_release(pins[i]);
    }
    for (unsigned i = 0; i < 100; ++i)
        CHECK(probe_match("[", "invalid", false).tag == PV_NULL);
    CHECK(programs() == PRPL_RX_CACHE_SLOTS - 1);
    char long_word[400];
    memset(long_word, 'q', sizeof(long_word) - 1);
    long_word[sizeof(long_word) - 1] = '\0';
    CHECK(checked_match(long_word, long_word, false).as.b);
    CHECK(!checked_match(long_word, "q", false).as.b);
    CHECK(programs() == PRPL_RX_CACHE_SLOTS - 1);
    for (unsigned i = 0; i < PRPL_RX_CACHE_SLOTS; ++i) {
        CHECK(!g_prpl_rx_cache[i].readers);
        free(g_prpl_rx_cache[i].prog);
        g_prpl_rx_cache[i].prog = NULL;
    }
}
#endif

int main(void) {
    pthread_t workers[LANES];
    CHECK(pthread_barrier_init(&sync_point, NULL, LANES + 1) == 0);
#ifndef BASELINE
    CHECK(programs() == 0);
#endif
    for (size_t i = 0; i < LANES; ++i)
        CHECK(!pthread_create(&workers[i], NULL, worker, (void *)i));
    sync_lanes();
    sync_lanes();
    for (size_t i = 0; i < LANES; ++i) {
        CHECK(shared[i]);
        for (size_t j = 0; j < i; ++j) {
#ifdef BASELINE
            CHECK(shared[i] != shared[j]);
#else
            CHECK(shared[i] == shared[j]);
#endif
        }
    }
    size_t reserved = sizeof(g_prpl_rx_cache) + sizeof(g_prpl_rx_next);
#ifdef BASELINE
    size_t single = reserved * LANES, full = single;
#else
    CHECK(programs() == 1);
    reserved += sizeof(g_prpl_rx_lock) + sizeof(g_prpl_rx_fixed_ready);
    size_t single = reserved + sizeof(prpl_rx_prog_t);
    size_t full = reserved + PRPL_RX_CACHE_SLOTS * sizeof(prpl_rx_prog_t);
#endif
    sync_lanes();
    for (size_t i = 0; i < LANES; ++i)
        CHECK(!pthread_join(workers[i], NULL));
    CHECK(!pthread_barrier_destroy(&sync_point));
#ifndef BASELINE
    check_replacement();
#endif
    printf("%zu %zu %zu\n", single, full, LANES * sizeof(g_prpl_rx_vm));
    return 0;
}
