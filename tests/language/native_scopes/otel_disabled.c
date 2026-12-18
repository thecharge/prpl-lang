// Link against the generated runtime. Count direct heap and mapping calls inside the span loop.
#define main prpl_program_main
#include "scopes.c"
#undef main
#include <assert.h>

static unsigned allocations;

void *__real_malloc(size_t);
void *__real_calloc(size_t, size_t);
void *__real_realloc(void *, size_t);
void *__real_mmap(void *, size_t, int, int, int, off_t);

void *__wrap_malloc(size_t count) {
    ++allocations;
    return __real_malloc(count);
}

void *__wrap_calloc(size_t count, size_t size) {
    ++allocations;
    return __real_calloc(count, size);
}

void *__wrap_realloc(void *ptr, size_t size) {
    ++allocations;
    return __real_realloc(ptr, size);
}

void *__wrap_mmap(void *addr, size_t length, int prot, int flags, int fd, off_t offset) {
    ++allocations;
    return __real_mmap(addr, length, prot, flags, fd, offset);
}

int main(void) {
    assert(g_prpl_otel_mode == PRPL_OTEL_RT_OFF);
    prpl_arena_mark_t before = prpl_arena_save();
    for (int i = 0; i < 100000; ++i) {
        prpl_otel_span_t span = prpl_otel_span_enter("disabled");
        assert(!span.active);
        prpl_otel_span_exit(&span);
    }
    prpl_arena_mark_t after = prpl_arena_save();
    assert(before.used == after.used && before.page == after.page && before.live == after.live);
    assert(!allocations && !g_prpl_otel_depth && !g_prpl_otel_buf);
    puts("100000 disabled spans. No heap, mmap or arena allocation.");
}
