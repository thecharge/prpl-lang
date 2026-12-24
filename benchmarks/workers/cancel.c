/* Drive real generated PRPL functions from two concurrent callers using the same four workers. */
#define main fixture_main
enum event { started, finished, failed };
static void record_event(enum event);
#define PRPL_OBSERVE_CAP(event, index, width, lane) record_event(event##_event)
#define start_event started
#define finish_event finished
#define fault_event failed
#include "recover.c"
#undef main
#include <assert.h>
#ifdef NDEBUG
#error "The nested recovery probe requires active assertions"
#endif

static _Atomic unsigned starts, finishes, faults, retries;
static pthread_barrier_t ready;
static void record_event(enum event event) {
    assert(prpl_stride == 2 && prpl_partition_width == 4);
    if (event == started)
        ++starts;
    if (event == finished)
        ++finishes;
    if (event == failed)
        ++faults;
}

static void check_packets(prpl_val_t list) {
    assert(list.tag == PV_LIST && list.as.list->len == 32);
    for (int i = 0; i < 32; ++i) {
        prpl_val_t value = pv_at(list.as.list, i);
        assert(value.tag == PV_INT && value.as.i == 2016 + 64 * i);
    }
}

static void invoke(int reject) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_unwind_frame_t frame = {.prev = g_prpl_unwind};
    g_prpl_unwind = &frame;
    if (setjmp(frame.jb) == 0) {
        prpl_val_t packet = pv_int(reject);
        prpl_val_t list = prpl_fn_collect_packets(NULL, 1, &packet);
        assert(reject < 0);
        check_packets(list);
        ++retries;
    } else {
        assert(reject >= 0 && g_prpl_in_fault && !strcmp(g_prpl_fault_code, "F001"));
        assert(g_prpl_fault_line == 7 && strstr(g_prpl_fault_msg, "rejected packet"));
        g_prpl_in_fault = false;
    }
    g_prpl_unwind = frame.prev;
    prpl_arena_rewind(mark);
}

static void nested(void *data, size_t index) {
    (void)data;
    int wait = pthread_barrier_wait(&ready);
    assert(!wait || wait == PTHREAD_BARRIER_SERIAL_THREAD);
    bool worker = g_prpl_is_worker_thread;
    invoke((int)index);
    invoke(-1);
    assert(!g_prpl_unwind && !g_prpl_in_fault && prpl_dispatch_depth == 1);
    assert(prpl_partition_width == 2 && prpl_lane == index && prpl_stride == 2);
    assert(g_prpl_is_worker_thread == worker);
}

int main(void) {
    g_prpl_fault_hook = prpl_unwind_raise;
    pv_init_global_budget();
    prpl_cap_start(4);
    assert(prpl_caps.size == 3 && !pthread_barrier_init(&ready, NULL, 2));
    for (unsigned i = 1; i <= 128; ++i) {
        prpl_cap_dispatch(2, nested, NULL);
        assert(!prpl_dispatch_depth && !prpl_partition_width && !prpl_stride);
        assert(!prpl_caps.head && !prpl_caps.tail && !g_prpl_is_worker_thread);
        assert(faults == 2 * i && retries == 2 * i && starts == finishes + faults);
    }
    assert(!pthread_barrier_destroy(&ready));
    prpl_cap_shutdown();
    assert(!prpl_caps.size && !prpl_caps.threads && !prpl_run_lanes);
    puts("256 nested cancellations and 8192 ordered retry results");
    return 0;
}
