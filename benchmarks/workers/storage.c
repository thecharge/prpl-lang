/* Record the actual slot indices, board counts and arena occupancy from the generated program. */
#define main run_readings
#define PRPL_PROFILE_SLOTS 1
#define PRPL_OBSERVE_STORAGE(action, position, size)                                               \
    fprintf(stderr, #action " %llu %llu %llu\n", (unsigned long long)(position),                   \
            (unsigned long long)(size), (unsigned long long)atomic_load(&prpl_slots.live))
#include "recent.c"
#undef main

static void after_cleanup(void) { prpl_slots_report(stderr); }

int main(int argc, char **argv) {
#if defined(PRPL_FIXED_SLAB)
    fputs("fixed_slab\n", stderr);
#elif defined(PRPL_MEM_ENGINE_SLAB)
    fputs("slab\n", stderr);
#elif defined(PRPL_MEM_ENGINE_HEAP)
    fputs("heap\n", stderr);
#elif defined(PRPL_MEM_ENGINE_TREE)
    fputs("tree\n", stderr);
#endif
    atexit(after_cleanup);
    return run_readings(argc, argv);
}
