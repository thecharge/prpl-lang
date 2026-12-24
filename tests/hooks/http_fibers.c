/* Resume two requests in arrival order, deliberately crossing their arena lifetimes. */
#define main gateway_entry
#include "application.c"
#undef main
#include <assert.h>

#if PRPL_ASYNC_FIBERS
static unsigned finished;
static void handle(void *arg) {
    unsigned id = *(unsigned *)arg;
    prpl_scope scope;
    prpl_scope_begin(&scope);
    char *payload = prpl_rt_alloc(128);
    memset(payload, (int)id, 128);
    g_prpl_otel_stack[0] = id;
    g_prpl_otel_depth = 1;
    prpl_request_trace = (prpl_trace_context){1, id, id + 2, 1};
    assert(prpl_async_yield_timer(10));
    assert(prpl_current_scope == &scope);
    assert(prpl_arena_save().page != NULL || prpl_arena_save().used);
    assert(g_prpl_live_bytes == 128);
    assert(prpl_depth == 1 && g_prpl_otel_depth == 1 && g_prpl_otel_stack[0] == id);
    assert(prpl_request_trace.lo == id && prpl_request_trace.parent == id + 2);
    for (size_t j = 0; j < 128; ++j)
        assert(payload[j] == (char)id);
    g_prpl_otel_depth = 0;
    prpl_scope_end(&scope, pv_null(), true);
    ++finished;
}
#endif

int main(void) {
#if PRPL_ASYNC_FIBERS
    prpl_reactor reactor = {0};
    g_prpl_reactor = &reactor;
    _Atomic int64_t available = 4096;
    prpl_credit = &available;
    unsigned ids[] = {17, 26, 32};
    for (unsigned i = 0; i < 1000; ++i) {
        assert(prpl_reactor_spawn(&reactor, handle, &ids[0]));
        assert(prpl_reactor_spawn(&reactor, handle, &ids[1]));
        assert(atomic_load(&available) == 4096 - 256);
        prpl_reactor_resume(&reactor, &reactor.slots[0]);
        assert(atomic_load(&available) == 4096 - 128);
        assert(prpl_reactor_spawn(&reactor, handle, &ids[2]));
        prpl_reactor_resume(&reactor, &reactor.slots[1]);
        prpl_reactor_resume(&reactor, &reactor.slots[0]);
        assert(atomic_load(&available) == 4096);
        assert(!g_prpl_live_bytes && !prpl_depth && !g_prpl_otel_depth && !reactor.active);
    }
    assert(finished == 3000);
    prpl_reactor_destroy(&reactor);
    puts("3000 isolated requests");
#else
    puts("No fiber scheduler on this target");
#endif
}
