#if defined(_WIN32)
#define PRPL_EXPORT __declspec(dllexport)
#else
#define PRPL_EXPORT __attribute__((visibility("default")))
#endif
#include <stdatomic.h>

enum { PRPL_INIT_COLD, PRPL_INIT_BUSY, PRPL_INIT_READY, PRPL_INIT_FAILED };
static _Atomic int g_prpl_shared_inited = PRPL_INIT_COLD;

static bool prpl_try_init(void) {
    int state = PRPL_INIT_COLD;
    if (!atomic_compare_exchange_strong(&g_prpl_shared_inited, &state, PRPL_INIT_BUSY)) {
        while (state == PRPL_INIT_BUSY)
            state = atomic_load(&g_prpl_shared_inited);
        return state == PRPL_INIT_READY;
    }
    prpl_unwind_frame_t frame = {.prev = g_prpl_unwind};
    g_prpl_unwind = &frame;
    if (setjmp(frame.jb) == 0) {
        char *argv[2] = {(char *)"prpl_shared", NULL};
        int rc = prpl_lib_main_init(1, argv);
        state = rc == 0 ? PRPL_INIT_READY : PRPL_INIT_FAILED;
    } else {
        g_prpl_in_fault = false;
        state = PRPL_INIT_FAILED;
    }
    g_prpl_unwind = frame.prev;
    atomic_store(&g_prpl_shared_inited, state);
    return state == PRPL_INIT_READY;
}

PRPL_EXPORT void prpl_init(void) { (void)prpl_try_init(); }

PRPL_EXPORT void prpl_free(char *ptr) { free(ptr); }
