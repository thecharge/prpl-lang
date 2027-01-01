#if defined(__GNUC__) || defined(__clang__)
static PRPL_TLS uint64_t prpl_socket_read_ns __attribute__((unused));
#else
static PRPL_TLS uint64_t prpl_socket_read_ns;
#endif

#if defined(__has_feature)
#if __has_feature(thread_sanitizer) || __has_feature(memory_sanitizer)
#define PRPL_SANITIZED_CONTEXT 1
#endif
#endif

#if (defined(__unix__) || defined(__APPLE__)) && (defined(__x86_64__) || defined(__aarch64__)) &&  \
    !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__SANITIZE_THREAD__) &&       \
    !defined(__SANITIZE_MEMORY__) && !defined(PRPL_SANITIZED_CONTEXT)
#define PRPL_ASYNC_FIBERS 1
#include <poll.h>
#ifdef __linux__
#define PRPL_REACTOR_EPOLL 1
#define PRPL_REACTOR_KQUEUE 0
#include <sys/epoll.h>
#elif defined(__APPLE__) || defined(__FreeBSD__) || defined(__OpenBSD__) || defined(__NetBSD__)
#define PRPL_REACTOR_EPOLL 0
#define PRPL_REACTOR_KQUEUE 1
#include <sys/event.h>
#ifndef EPOLLIN
#define EPOLLIN POLLIN
#endif
#ifndef EPOLLOUT
#define EPOLLOUT POLLOUT
#endif
#else
#define PRPL_REACTOR_EPOLL 0
#define PRPL_REACTOR_KQUEUE 0
#ifndef EPOLLIN
#define EPOLLIN POLLIN
#endif
#ifndef EPOLLOUT
#define EPOLLOUT POLLOUT
#endif
#endif
#include <sys/mman.h>

#if defined(__SANITIZE_ADDRESS__)
void __sanitizer_start_switch_fiber(void **fake_stack_save, const void *bottom, size_t size);
void __sanitizer_finish_switch_fiber(void *fake_stack_save, const void **bottom_old,
                                     size_t *size_old);
#define PRPL_ASAN_START_SWITCH(save, bot, sz) __sanitizer_start_switch_fiber((save), (bot), (sz))
#define PRPL_ASAN_FINISH_SWITCH(save, bot, sz) __sanitizer_finish_switch_fiber((save), (bot), (sz))
#define PRPL_FIBER_STACK_SIZE (512u * 1024u)
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
void __sanitizer_start_switch_fiber(void **fake_stack_save, const void *bottom, size_t size);
void __sanitizer_finish_switch_fiber(void *fake_stack_save, const void **bottom_old,
                                     size_t *size_old);
#define PRPL_ASAN_START_SWITCH(save, bot, sz) __sanitizer_start_switch_fiber((save), (bot), (sz))
#define PRPL_ASAN_FINISH_SWITCH(save, bot, sz) __sanitizer_finish_switch_fiber((save), (bot), (sz))
#define PRPL_FIBER_STACK_SIZE (512u * 1024u)
#else
#define PRPL_ASAN_START_SWITCH(save, bot, sz) ((void)0)
#define PRPL_ASAN_FINISH_SWITCH(save, bot, sz) ((void)0)
#define PRPL_FIBER_STACK_SIZE (128u * 1024u)
#endif
#else
#define PRPL_ASAN_START_SWITCH(save, bot, sz) ((void)0)
#define PRPL_ASAN_FINISH_SWITCH(save, bot, sz) ((void)0)
#define PRPL_FIBER_STACK_SIZE (128u * 1024u)
#endif

#define PRPL_FIBER_MAX 128u
#define PRPL_FIBER_TAG (UINT64_C(1) << 63)
#define PRPL_UPSTREAM_TAG (UINT64_C(1) << 62)
#define PRPL_REACTOR_FD_CAP 4096u

enum {
    PRPL_FIBER_FREE = 0,
    PRPL_FIBER_READY = 1,
    PRPL_FIBER_WAIT_TIMER = 2,
    PRPL_FIBER_WAIT_FD = 3,
    PRPL_FIBER_DONE = 4
};

typedef struct {
    void *sp;
} prpl_fiber_ctx;

typedef struct prpl_fiber prpl_fiber;
typedef struct prpl_reactor prpl_reactor;

// Request arenas may finish in a different order than they were created.
typedef struct {
#ifdef PRPL_HAS_ARENA_SCOPE
    prpl_storage storage;
    prpl_scope *scope;
    unsigned depth, read_depth;
    bool conflict;
#endif
#ifdef PRPL_PACKAGE_COUNT
    size_t package;
#endif
    prpl_unwind_frame_t *unwind;
    prpl_mem_budget_t *mem;
    size_t call_depth;
    atomic_uint *readers;
    int span_depth;
    prpl_trace_context trace;
    uint64_t socket_read_ns;
#if defined(PRPL_MEM_ENGINE_TREE)
    size_t spare_pages;
#endif
    uint64_t spans[64];
} prpl_fiber_locals;

static void prpl_fiber_locals_init(prpl_fiber_locals *state) {
#ifdef PRPL_HAS_ARENA_SCOPE
    memset(&state->storage, 0, sizeof(state->storage));
    state->scope = NULL;
    state->depth = prpl_depth;
    state->read_depth = 0;
    state->conflict = false;
#endif
#ifdef PRPL_PACKAGE_COUNT
    state->package = 0;
#endif
    state->unwind = NULL;
    state->mem = g_prpl_mem;
    state->call_depth = 0;
    state->readers = NULL;
    state->span_depth = 0;
    if (g_prpl_otel_mode != PRPL_OTEL_RT_OFF)
        memset(&state->trace, 0, sizeof(state->trace));
    state->socket_read_ns = 0;
#if defined(PRPL_MEM_ENGINE_TREE)
    state->spare_pages = 0;
#endif
}

static void prpl_fiber_save(prpl_fiber_locals *state) {
#ifdef PRPL_HAS_ARENA_SCOPE
    state->storage = prpl_storage_take();
    state->depth = prpl_depth;
    state->scope = prpl_current_scope;
    state->read_depth = prpl_read_depth;
    state->conflict = prpl_read_conflict;
#endif
#ifdef PRPL_PACKAGE_COUNT
    state->package = prpl_package_id;
#endif
    state->call_depth = g_prpl_call_depth;
    state->unwind = g_prpl_unwind;
    state->mem = g_prpl_mem;
    state->readers = prpl_request_readers;
    state->span_depth = g_prpl_otel_depth;
    if (g_prpl_otel_mode != PRPL_OTEL_RT_OFF)
        state->trace = prpl_request_trace;
    state->socket_read_ns = prpl_socket_read_ns;
#if defined(PRPL_MEM_ENGINE_TREE)
    state->spare_pages = prpl_spare_pages;
#endif
    if (state->span_depth)
        memcpy(state->spans, g_prpl_otel_stack, (size_t)state->span_depth * sizeof(uint64_t));
}

static void prpl_fiber_restore(const prpl_fiber_locals *state) {
#ifdef PRPL_HAS_ARENA_SCOPE
    prpl_storage_restore(state->storage);
    g_prpl_live_bytes = state->storage.mark.live;
    prpl_owned_bytes = state->storage.mark.owned;
    prpl_depth = state->depth;
    prpl_current_scope = state->scope;
    prpl_read_depth = state->read_depth;
    prpl_read_conflict = state->conflict;
#endif
#ifdef PRPL_PACKAGE_COUNT
    prpl_package_id = state->package;
#endif
    g_prpl_call_depth = state->call_depth;
    g_prpl_unwind = state->unwind;
    g_prpl_mem = state->mem;
    prpl_request_readers = state->readers;
    g_prpl_otel_depth = state->span_depth;
    if (g_prpl_otel_mode != PRPL_OTEL_RT_OFF)
        prpl_request_trace = state->trace;
    prpl_socket_read_ns = state->socket_read_ns;
#if defined(PRPL_MEM_ENGINE_TREE)
    prpl_spare_pages = state->spare_pages;
#endif
    if (state->span_depth)
        memcpy(g_prpl_otel_stack, state->spans, (size_t)state->span_depth * sizeof(uint64_t));
}

struct prpl_fiber {
    prpl_fiber_ctx ctx;
    uint8_t *stack;
    void (*entry)(void *);
    void *arg;
    int state;
    int wait_fd;
    int last_wait_fd;
    uint32_t wait_events;
    int fd_ready;
    int64_t wake_ns;
    void *asan_fake;
    prpl_fiber_locals locals;
    pthread_rwlock_t *held_rdlock;
    bool holding_wrlock;
};

struct prpl_reactor {
    int epfd;
    prpl_fiber_ctx sched_ctx;
    void *sched_asan_fake;
    const void *sched_stack_bottom;
    size_t sched_stack_size;
    prpl_fiber *current;
    size_t active, suspended_reads;
    int64_t now_ns;
    bool closing;
    uint64_t active_mask[2];
    uint64_t wait_mask[2];
    uint8_t fd_waiter[PRPL_REACTOR_FD_CAP];
    uint8_t fd_armed[PRPL_REACTOR_FD_CAP];
    prpl_fiber slots[PRPL_FIBER_MAX];
};

static inline void prpl_mask_set(uint64_t mask[2], size_t idx) {
    mask[idx >> 6] |= UINT64_C(1) << (idx & 63u);
}

static inline void prpl_mask_clear(uint64_t mask[2], size_t idx) {
    mask[idx >> 6] &= ~(UINT64_C(1) << (idx & 63u));
}

static inline size_t prpl_ctz64(uint64_t bits) {
#if defined(__GNUC__) || defined(__clang__)
    return (size_t)__builtin_ctzll(bits);
#else
    size_t n = 0;
    while (!(bits & UINT64_C(1))) {
        bits >>= 1;
        ++n;
    }
    return n;
#endif
}

static size_t prpl_reactor_find_free(const prpl_reactor *r) {
    for (size_t w = 0; w < 2u; ++w) {
        uint64_t inv = ~r->active_mask[w];
        if (inv)
            return w * 64u + prpl_ctz64(inv);
    }
    return PRPL_FIBER_MAX;
}

static _Thread_local prpl_reactor *g_prpl_reactor = NULL;

static inline int64_t prpl_reactor_now_ns(void) {
    return g_prpl_reactor && g_prpl_reactor->now_ns ? g_prpl_reactor->now_ns
                                                    : pv_monotonic_now_ns();
}

#if defined(__APPLE__)
#define PRPL_ASM_SYM(name) "_" #name
#else
#define PRPL_ASM_SYM(name) #name
#endif

#if defined(__x86_64__)
__asm__(".text\n"
        ".align 16\n" PRPL_ASM_SYM(prpl_ctx_swap) ":\n"
                                                  "  pushq %rbp\n"
                                                  "  pushq %rbx\n"
                                                  "  pushq %r12\n"
                                                  "  pushq %r13\n"
                                                  "  pushq %r14\n"
                                                  "  pushq %r15\n"
                                                  "  movq %rsp, (%rdi)\n"
                                                  "  movq (%rsi), %rsp\n"
                                                  "  popq %r15\n"
                                                  "  popq %r14\n"
                                                  "  popq %r13\n"
                                                  "  popq %r12\n"
                                                  "  popq %rbx\n"
                                                  "  popq %rbp\n"
                                                  "  ret\n");
extern void prpl_ctx_swap(prpl_fiber_ctx *from, prpl_fiber_ctx *to);
#elif defined(__aarch64__)
__asm__(".text\n"
        ".align 4\n" PRPL_ASM_SYM(prpl_ctx_swap) ":\n"
                                                 "  sub sp, sp, #160\n"
                                                 "  stp x19, x20, [sp, #0]\n"
                                                 "  stp x21, x22, [sp, #16]\n"
                                                 "  stp x23, x24, [sp, #32]\n"
                                                 "  stp x25, x26, [sp, #48]\n"
                                                 "  stp x27, x28, [sp, #64]\n"
                                                 "  stp x29, x30, [sp, #80]\n"
                                                 "  stp d8, d9, [sp, #96]\n"
                                                 "  stp d10, d11, [sp, #112]\n"
                                                 "  stp d12, d13, [sp, #128]\n"
                                                 "  stp d14, d15, [sp, #144]\n"
                                                 "  mov x9, sp\n"
                                                 "  str x9, [x0]\n"
                                                 "  ldr x9, [x1]\n"
                                                 "  mov sp, x9\n"
                                                 "  ldp d14, d15, [sp, #144]\n"
                                                 "  ldp d12, d13, [sp, #128]\n"
                                                 "  ldp d10, d11, [sp, #112]\n"
                                                 "  ldp d8, d9, [sp, #96]\n"
                                                 "  ldp x29, x30, [sp, #80]\n"
                                                 "  ldp x27, x28, [sp, #64]\n"
                                                 "  ldp x25, x26, [sp, #48]\n"
                                                 "  ldp x23, x24, [sp, #32]\n"
                                                 "  ldp x21, x22, [sp, #16]\n"
                                                 "  ldp x19, x20, [sp, #0]\n"
                                                 "  add sp, sp, #160\n"
                                                 "  ret\n");
extern void prpl_ctx_swap(prpl_fiber_ctx *from, prpl_fiber_ctx *to);
#endif

static void prpl_fiber_yield_to_sched(prpl_reactor *r, prpl_fiber *f) {
    // Board references remain borrowed until the handler finishes, including I/O waits.
    if (f->held_rdlock)
        ++r->suspended_reads;
    r->current = NULL;
    PRPL_ASAN_START_SWITCH(&f->asan_fake, r->sched_stack_bottom, r->sched_stack_size);
    prpl_ctx_swap(&f->ctx, &r->sched_ctx);
    PRPL_ASAN_FINISH_SWITCH(f->asan_fake, &r->sched_stack_bottom, &r->sched_stack_size);
    r->current = f;
    if (f->held_rdlock)
        --r->suspended_reads;
}

static void prpl_fiber_trampoline(void) {
    prpl_reactor *r = g_prpl_reactor;
    prpl_fiber *f = r->current;
    PRPL_ASAN_FINISH_SWITCH(NULL, &r->sched_stack_bottom, &r->sched_stack_size);
    f->entry(f->arg);
    f->state = PRPL_FIBER_DONE;
    f->held_rdlock = NULL;
    r->current = NULL;
    PRPL_ASAN_START_SWITCH(NULL, r->sched_stack_bottom, r->sched_stack_size);
    prpl_ctx_swap(&f->ctx, &r->sched_ctx);
}

static void prpl_fiber_init_ctx(prpl_fiber *f) {
    uintptr_t top = ((uintptr_t)(f->stack + PRPL_FIBER_STACK_SIZE)) & ~(uintptr_t)15u;
#if defined(__x86_64__)
    // System V x86_64 ABI requires RSP % 16 == 8 on function entry (after ret).
    uint64_t *sp = (uint64_t *)(top - 8u);
    *(--sp) = (uint64_t)(uintptr_t)prpl_fiber_trampoline;
    for (int i = 0; i < 6; ++i)
        *(--sp) = 0;
    f->ctx.sp = sp;
#elif defined(__aarch64__)
    uint64_t *sp = (uint64_t *)(top - 160u);
    memset(sp, 0, 160u);
    sp[11] = (uint64_t)(uintptr_t)prpl_fiber_trampoline;
    f->ctx.sp = sp;
#endif
}

static void prpl_reactor_resume(prpl_reactor *r, prpl_fiber *f) {
    prpl_fiber_locals scheduler;
    prpl_fiber_save(&scheduler);
    r->current = f;
    prpl_fiber_restore(&f->locals);
    PRPL_ASAN_START_SWITCH(&r->sched_asan_fake, f->stack, PRPL_FIBER_STACK_SIZE);
    prpl_ctx_swap(&r->sched_ctx, &f->ctx);
    PRPL_ASAN_FINISH_SWITCH(r->sched_asan_fake, NULL, NULL);
    r->current = NULL;
    if (f->state == PRPL_FIBER_DONE) {
        size_t idx = (size_t)(f - r->slots);
        f->state = PRPL_FIBER_FREE;
        prpl_mask_clear(r->active_mask, idx);
        prpl_mask_clear(r->wait_mask, idx);
        if (r->active > 0)
            --r->active;
    } else {
        prpl_fiber_save(&f->locals);
    }
    prpl_fiber_restore(&scheduler);
}

static bool prpl_reactor_spawn(prpl_reactor *r, void (*entry)(void *), void *arg) {
    size_t idx = prpl_reactor_find_free(r);
    if (idx >= PRPL_FIBER_MAX)
        return false;
    prpl_fiber *f = &r->slots[idx];
    if (!f->stack) {
        size_t page_sz = 4096u;
        void *mem = mmap(NULL, PRPL_FIBER_STACK_SIZE + page_sz, PROT_READ | PROT_WRITE,
                         MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (mem == MAP_FAILED)
            return false;
        (void)mprotect(mem, page_sz, PROT_NONE);
        f->stack = (uint8_t *)mem + page_sz;
    }
    f->entry = entry;
    f->arg = arg;
    f->state = PRPL_FIBER_READY;
    f->wait_fd = -1;
    f->last_wait_fd = -1;
    f->fd_ready = 0;
    f->wake_ns = 0;
    f->asan_fake = NULL;
    prpl_fiber_locals_init(&f->locals);
    f->held_rdlock = NULL;
    f->holding_wrlock = false;
    prpl_fiber_init_ctx(f);
    prpl_mask_set(r->active_mask, idx);
    ++r->active;
    prpl_reactor_resume(r, f);
    return true;
}

static bool prpl_async_yield_timer(int64_t ms) {
    prpl_reactor *r = g_prpl_reactor;
    if (r && r->closing)
        return true;
    if (!r || !r->current || r->current->holding_wrlock || ms <= 0)
        return false;
    prpl_fiber *f = r->current;
    size_t idx = (size_t)(f - r->slots);
    f->wake_ns = pv_monotonic_now_ns() + ms * INT64_C(1000000);
    f->state = PRPL_FIBER_WAIT_TIMER;
    prpl_mask_set(r->wait_mask, idx);
    prpl_fiber_yield_to_sched(r, f);
    prpl_mask_clear(r->wait_mask, idx);
    return true;
}

static int prpl_reactor_arm_fd(prpl_reactor *r, size_t idx, int fd, uint32_t events) {
#if PRPL_REACTOR_EPOLL
    if (fd >= 0 && (size_t)fd < PRPL_REACTOR_FD_CAP) {
        r->fd_waiter[fd] = 0;
        r->fd_armed[fd] = 0;
    }
    struct epoll_event ev = {.events = events | EPOLLONESHOT,
                             .data = {.u64 = PRPL_FIBER_TAG | idx}};
    if (epoll_ctl(r->epfd, EPOLL_CTL_MOD, fd, &ev) < 0 &&
        (errno != ENOENT || epoll_ctl(r->epfd, EPOLL_CTL_ADD, fd, &ev) < 0))
        return 0;
#elif PRPL_REACTOR_KQUEUE
    struct kevent kev;
    int16_t filt = (events & EPOLLOUT) ? EVFILT_WRITE : EVFILT_READ;
    EV_SET(&kev, (uintptr_t)fd, filt, EV_ADD | EV_ENABLE | EV_ONESHOT, 0, 0,
           (void *)(uintptr_t)(PRPL_FIBER_TAG | idx));
    if (r->epfd >= 0 && kevent(r->epfd, &kev, 1, NULL, 0, NULL) < 0)
        return 0;
#else
    (void)r;
    (void)idx;
    (void)fd;
    (void)events;
#endif
    return 1;
}

static void prpl_reactor_disarm_fd(prpl_reactor *r, int fd, uint32_t events) {
#if PRPL_REACTOR_EPOLL
    (void)events;
    if (fd >= 0 && (size_t)fd < PRPL_REACTOR_FD_CAP) {
        r->fd_waiter[fd] = 0;
        r->fd_armed[fd] = 0;
    }
    epoll_ctl(r->epfd, EPOLL_CTL_DEL, fd, NULL);
#elif PRPL_REACTOR_KQUEUE
    if (r->epfd >= 0) {
        struct kevent del_ev;
        int16_t filt = (events & EPOLLOUT) ? EVFILT_WRITE : EVFILT_READ;
        EV_SET(&del_ev, (uintptr_t)fd, filt, EV_DELETE, 0, 0, NULL);
        (void)kevent(r->epfd, &del_ev, 1, NULL, 0, NULL);
    }
#else
    (void)r;
    (void)fd;
    (void)events;
#endif
}

static int prpl_async_wait_fd(int fd, uint32_t events, int64_t timeout_ms) {
    prpl_reactor *r = g_prpl_reactor;
    if (r && r->closing)
        return 0;
    if (!r || !r->current || r->current->holding_wrlock) {
        struct pollfd pfd = {.fd = fd, .events = (short)((events & EPOLLOUT) ? POLLOUT : POLLIN)};
        return poll(&pfd, 1, (int)(timeout_ms > 0 ? timeout_ms : 2000)) > 0 ? 1 : 0;
    }
    prpl_fiber *f = r->current;
    size_t idx = (size_t)(f - r->slots);
    if (!prpl_reactor_arm_fd(r, idx, fd, events))
        return 0;
    f->wait_fd = fd;
    f->last_wait_fd = fd;
    f->wait_events = events;
    f->fd_ready = 0;
    f->wake_ns = prpl_reactor_now_ns() + (timeout_ms > 0 ? timeout_ms : 2000) * INT64_C(1000000);
    f->state = PRPL_FIBER_WAIT_FD;
    prpl_mask_set(r->wait_mask, idx);
    prpl_fiber_yield_to_sched(r, f);
    prpl_mask_clear(r->wait_mask, idx);
    if (!f->fd_ready)
        prpl_reactor_disarm_fd(r, fd, events);
    f->wait_fd = -1;
    f->wait_events = 0;
    return f->fd_ready;
}

static void prpl_reactor_forget_fd(int fd) {
    if (g_prpl_reactor && fd >= 0 && (size_t)fd < PRPL_REACTOR_FD_CAP) {
        g_prpl_reactor->fd_waiter[fd] = 0;
        g_prpl_reactor->fd_armed[fd] = 0;
    }
}

static int prpl_async_wait_fd_pooled(int fd, int64_t timeout_ms) {
#if PRPL_REACTOR_EPOLL
    prpl_reactor *r = g_prpl_reactor;
    if (!r || !r->current || r->current->holding_wrlock || fd < 0 ||
        (size_t)fd >= PRPL_REACTOR_FD_CAP)
        return prpl_async_wait_fd(fd, EPOLLIN, timeout_ms);
    if (r->closing)
        return 0;
    if (!r->fd_armed[fd]) {
        struct epoll_event ev = {.events = EPOLLIN | EPOLLRDHUP | EPOLLET,
                                 .data = {.u64 = PRPL_UPSTREAM_TAG | (uint64_t)(unsigned)fd}};
        if (epoll_ctl(r->epfd, EPOLL_CTL_ADD, fd, &ev) < 0 &&
            (errno != EEXIST || epoll_ctl(r->epfd, EPOLL_CTL_MOD, fd, &ev) < 0))
            return 0;
        r->fd_armed[fd] = 1;
    }
    prpl_fiber *f = r->current;
    size_t idx = (size_t)(f - r->slots);
    f->wait_fd = fd;
    f->last_wait_fd = fd;
    f->wait_events = EPOLLIN;
    f->fd_ready = 0;
    f->wake_ns = prpl_reactor_now_ns() + (timeout_ms > 0 ? timeout_ms : 2000) * INT64_C(1000000);
    f->state = PRPL_FIBER_WAIT_FD;
    r->fd_waiter[fd] = (uint8_t)(idx + 1u);
    prpl_mask_set(r->wait_mask, idx);
    prpl_fiber_yield_to_sched(r, f);
    prpl_mask_clear(r->wait_mask, idx);
    if (r->fd_waiter[fd] == (uint8_t)(idx + 1u))
        r->fd_waiter[fd] = 0;
    f->wait_fd = -1;
    f->wait_events = 0;
    return f->fd_ready;
#else
    return prpl_async_wait_fd(fd, EPOLLIN, timeout_ms);
#endif
}

static void prpl_reactor_wake_fd(prpl_reactor *r, size_t idx) {
    if (idx >= PRPL_FIBER_MAX)
        return;
    prpl_fiber *f = &r->slots[idx];
    if (f->state != PRPL_FIBER_WAIT_FD)
        return;
    prpl_mask_clear(r->wait_mask, idx);
    f->fd_ready = 1;
    f->state = PRPL_FIBER_READY;
    prpl_reactor_resume(r, f);
}

static void prpl_reactor_wake_pooled_fd(prpl_reactor *r, int fd) {
    if (fd < 0 || (size_t)fd >= PRPL_REACTOR_FD_CAP)
        return;
    uint8_t w = r->fd_waiter[fd];
    if (w) {
        r->fd_waiter[fd] = 0;
        prpl_reactor_wake_fd(r, (size_t)(w - 1u));
        return;
    }
#if PRPL_REACTOR_EPOLL
    epoll_ctl(r->epfd, EPOLL_CTL_DEL, fd, NULL);
#endif
    r->fd_armed[fd] = 0;
}

static int prpl_reactor_tick(prpl_reactor *r) {
    if (!r->wait_mask[0] && !r->wait_mask[1])
        return 100;
    int64_t now = pv_monotonic_now_ns();
    int wait_ms = 100;
    for (size_t w = 0; w < 2u; ++w) {
        uint64_t bits = r->wait_mask[w];
        while (bits) {
            size_t i = w * 64u + prpl_ctz64(bits);
            bits &= bits - UINT64_C(1);
            prpl_fiber *f = &r->slots[i];
            if (f->state != PRPL_FIBER_WAIT_TIMER && f->state != PRPL_FIBER_WAIT_FD)
                continue;
            if (f->wake_ns <= now) {
                prpl_mask_clear(r->wait_mask, i);
                f->fd_ready = 0;
                f->state = PRPL_FIBER_READY;
                prpl_reactor_resume(r, f);
                now = pv_monotonic_now_ns();
            } else {
                int64_t rem = (f->wake_ns - now) / INT64_C(1000000) + 1;
                if (rem < wait_ms)
                    wait_ms = (int)rem;
            }
        }
    }
    return wait_ms < 1 ? 1 : wait_ms;
}

static void prpl_reactor_release_idle(prpl_reactor *r) {
    if (r->active > 0)
        return;
    for (size_t i = 0; i < PRPL_FIBER_MAX; ++i) {
        if (r->slots[i].state == PRPL_FIBER_FREE && r->slots[i].stack) {
            munmap(r->slots[i].stack - 4096u, PRPL_FIBER_STACK_SIZE + 4096u);
            r->slots[i].stack = NULL;
        }
    }
}

static void prpl_reactor_destroy(prpl_reactor *r) {
    // Resume suspended calls with a failed wait so their normal unwind releases
    // the socket, arena and snapshot. Parked writers may run once readers finish.
    r->closing = true;
    for (size_t i = 0; i < PRPL_FIBER_MAX; ++i) {
        prpl_fiber *f = &r->slots[i];
        if (f->held_rdlock) {
            f->fd_ready = 0;
            prpl_reactor_resume(r, f);
        }
    }
    for (size_t i = 0; i < PRPL_FIBER_MAX; ++i) {
        if (r->slots[i].state != PRPL_FIBER_FREE) {
            r->slots[i].fd_ready = 0;
            prpl_reactor_resume(r, &r->slots[i]);
        }
        if (r->slots[i].stack) {
            munmap(r->slots[i].stack - 4096u, PRPL_FIBER_STACK_SIZE + 4096u);
            r->slots[i].stack = NULL;
        }
    }
}

static _Thread_local prpl_reactor g_prpl_top_reactor;
static _Thread_local bool g_prpl_top_reactor_init = false;

static void prpl_top_reactor_cleanup(void) {
    if (!g_prpl_top_reactor_init)
        return;
    prpl_reactor_destroy(&g_prpl_top_reactor);
    if (g_prpl_top_reactor.epfd >= 0) {
        close(g_prpl_top_reactor.epfd);
        g_prpl_top_reactor.epfd = -1;
    }
    if (g_prpl_reactor == &g_prpl_top_reactor)
        g_prpl_reactor = NULL;
    g_prpl_top_reactor_init = false;
}

/* Ensure a thread-local async reactor exists for any PRPL program (not only http.serve). */
static prpl_reactor *prpl_reactor_ensure(void) {
    if (g_prpl_reactor)
        return g_prpl_reactor;
    if (!g_prpl_top_reactor_init) {
        memset(&g_prpl_top_reactor, 0, sizeof(g_prpl_top_reactor));
#if PRPL_REACTOR_EPOLL
        g_prpl_top_reactor.epfd = epoll_create1(EPOLL_CLOEXEC);
#elif PRPL_REACTOR_KQUEUE
        g_prpl_top_reactor.epfd = kqueue();
#else
        g_prpl_top_reactor.epfd = -1;
#endif
        g_prpl_top_reactor_init = true;
        g_prpl_async_sleep_hook = prpl_async_yield_timer;
        (void)atexit(prpl_top_reactor_cleanup);
    }
    g_prpl_reactor = &g_prpl_top_reactor;
    return g_prpl_reactor;
}

/* Pump timers and armed fds until all spawned fibers in the top-level reactor complete. */
static void prpl_reactor_run_until_idle(prpl_reactor *r) {
    if (!r)
        return;
    while (r->active > 0) {
        int wait_ms = prpl_reactor_tick(r);
        if (r->active == 0)
            break;
#if PRPL_REACTOR_EPOLL
        struct epoll_event evs[32];
        int n = epoll_wait(r->epfd, evs, 32, wait_ms);
        for (int i = 0; i < n; ++i) {
            if (evs[i].data.u64 & PRPL_UPSTREAM_TAG)
                prpl_reactor_wake_pooled_fd(r, (int)(evs[i].data.u64 & ~PRPL_UPSTREAM_TAG));
            else if (evs[i].data.u64 & PRPL_FIBER_TAG)
                prpl_reactor_wake_fd(r, (size_t)(evs[i].data.u64 & ~PRPL_FIBER_TAG));
        }
#elif PRPL_REACTOR_KQUEUE
        struct kevent evs[32];
        struct timespec ts = {.tv_sec = wait_ms / 1000, .tv_nsec = (wait_ms % 1000) * 1000000L};
        int n = kevent(r->epfd, NULL, 0, evs, 32, &ts);
        for (int i = 0; i < n; ++i) {
            uintptr_t tag = (uintptr_t)evs[i].udata;
            if (tag & PRPL_FIBER_TAG)
                prpl_reactor_wake_fd(r, (size_t)(tag & ~PRPL_FIBER_TAG));
        }
#else
        struct timespec ts = {.tv_sec = wait_ms / 1000, .tv_nsec = (wait_ms % 1000) * 1000000L};
        (void)nanosleep(&ts, NULL);
#endif
    }
    prpl_reactor_release_idle(r);
}
#else
#define PRPL_ASYNC_FIBERS 0
static inline int64_t prpl_reactor_now_ns(void) { return pv_monotonic_now_ns(); }
static inline void prpl_reactor_forget_fd(int fd) { (void)fd; }
#endif
