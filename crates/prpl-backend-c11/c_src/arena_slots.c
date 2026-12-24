#ifndef PRPL_OBSERVE_STORAGE
#define PRPL_OBSERVE_STORAGE(action, position, size) ((void)0)
#endif

// Observe aligned storage only after a successful reservation. A detached arena can be
// released on another thread, so occupancy belongs to the whole process.
#ifdef PRPL_PROFILE_SLOTS
#include <stdatomic.h>

typedef struct {
    _Atomic uint64_t live, peak, acquired, released, thread_peak_charge;
} prpl_slot_counts;
static prpl_slot_counts prpl_slots;
#ifdef PRPL_PACKAGE_COUNT
static _Atomic uint64_t prpl_package_bytes[PRPL_PACKAGE_COUNT];
static void prpl_otel_json_esc(const char *src, char *dst, size_t cap);

static void prpl_report_packages(FILE *stream) {
    static const char *const engines[] = {"tree", "slab", "fixed_slab", "heap"};
    for (size_t i = 0; i < PRPL_PACKAGE_COUNT; ++i) {
        uint64_t bytes = atomic_load(&prpl_package_bytes[i]);
        if (!bytes)
            continue;
        char name[1024];
        prpl_otel_json_esc(prpl_package_names[i], name, sizeof(name));
        fprintf(stream, "\036{\"package\":\"%s\",\"engine\":\"%s\",\"arena_bytes\":%llu}\n", name,
                engines[prpl_engine[i]], (unsigned long long)bytes);
    }
}
#endif

static void prpl_observe_charge(uint64_t bytes) {
    uint64_t prior = atomic_load(&prpl_slots.thread_peak_charge);
    while (bytes > prior &&
           !atomic_compare_exchange_weak(&prpl_slots.thread_peak_charge, &prior, bytes)) {
    }
}

static void prpl_slots_take(size_t bytes) {
    uint64_t units = bytes / 16;
    uint64_t now = atomic_fetch_add(&prpl_slots.live, units) + units;
    atomic_fetch_add(&prpl_slots.acquired, units);
    uint64_t prior = atomic_load(&prpl_slots.peak);
    while (now > prior && !atomic_compare_exchange_weak(&prpl_slots.peak, &prior, now)) {
    }
}

static void prpl_slots_drop(size_t bytes) {
    atomic_fetch_sub(&prpl_slots.live, bytes / 16);
    atomic_fetch_add(&prpl_slots.released, bytes / 16);
}

static void prpl_slots_report(FILE *stream) {
#ifdef PRPL_PACKAGE_COUNT
    prpl_report_packages(stream);
#endif
    fprintf(stream,
            "\036{\"slots\":{\"live\":%llu,\"peak\":%llu,\"acquired\":%llu,\"released\":%llu},"
            "\"thread_peak_charged_bytes\":%llu}\n",
            (unsigned long long)atomic_load(&prpl_slots.live),
            (unsigned long long)atomic_load(&prpl_slots.peak),
            (unsigned long long)atomic_load(&prpl_slots.acquired),
            (unsigned long long)atomic_load(&prpl_slots.released),
            (unsigned long long)atomic_load(&prpl_slots.thread_peak_charge));
}
#else
#define prpl_observe_charge(bytes) ((void)0)
#define prpl_slots_take(bytes) ((void)0)
#define prpl_slots_drop(bytes) ((void)0)
#endif
