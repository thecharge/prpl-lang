#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
enum { PRPL_CLIENT_BUSY = 1u << 0, PRPL_CLIENT_RECHECK = 1u << 1, PRPL_CLIENT_WRITING = 1u << 2 };

typedef struct {
    struct pollfd sockets[PRPL_HTTP_CONNECTIONS + 1];
    int64_t expires[PRPL_HTTP_CONNECTIONS + 1];
    prpl_http_input *pending[PRPL_HTTP_CONNECTIONS + 1];
    uint8_t flags[PRPL_HTTP_CONNECTIONS + 1];
    uint16_t fd_to_idx[4096];
    int64_t now;
    size_t count;
} prpl_http_clients;

static int64_t prpl_idle_deadline_from(int64_t now) {
    return now + PRPL_HTTP_IDLE * INT64_C(1000000000);
}

static int64_t prpl_idle_deadline(void) { return prpl_idle_deadline_from(pv_monotonic_now_ns()); }

enum { PRPL_CLOSE, PRPL_REUSE, PRPL_READ_MORE, PRPL_STREAM_BODY, PRPL_WRITE_MORE };

static void prpl_http_forget(prpl_http_input *in) {
    if (in) {
        prpl_http_release_tail(&in->tail);
        free(in);
    }
}

static int prpl_http_park(prpl_http_input **parked, prpl_http_input *in, int action) {
    if (!*parked) {
        *parked = malloc(sizeof(**parked));
        if (!*parked) {
            prpl_http_release_tail(&in->tail);
            return PRPL_CLOSE;
        }
        **parked = *in;
    }
    return action;
}

static int prpl_http_flush(int fd, prpl_http_input *in) {
    prpl_http_tail *tail = &in->tail;
    while (tail->offset < tail->size) {
        if (pv_monotonic_now_ns() >= in->deadline)
            return PRPL_CLOSE;
        ssize_t sent =
            send(fd, tail->bytes + tail->offset, tail->size - tail->offset, prpl_http_send_flags());
        if (sent < 0 && errno == EINTR)
            continue;
        if (sent < 0 && (errno == EAGAIN || errno == EWOULDBLOCK))
            return PRPL_WRITE_MORE;
        if (sent <= 0)
            return PRPL_CLOSE;
        tail->offset += (size_t)sent;
    }
    bool keep = tail->keep;
    prpl_http_release_tail(tail);
    return keep ? PRPL_REUSE : PRPL_CLOSE;
}

static int prpl_http_next(prpl_http_server *server, int fd, prpl_http_input *in) {
    int status = prpl_http_head_step(fd, in, &server->limits);
    if (status == -2)
        return PRPL_READ_MORE;
#if PRPL_ASYNC_FIBERS && defined(__linux__)
    // Move streaming bodies onto a resumable stack before entering a request scope.
    if (!status && in->body > in->size - in->header && g_prpl_reactor && !g_prpl_reactor->current)
        return PRPL_STREAM_BODY;
#endif
    prpl_trace_context previous = prpl_request_trace;
    if (g_prpl_otel_mode && !status)
        prpl_request_trace = in->trace.parent ? in->trace : prpl_otel_new_request();
    in->tail.limit = server->limits.body > PRPL_HTTP_BODY ? server->limits.body : PRPL_HTTP_BODY;
    bool keep = prpl_http_finish(server, fd, in, status);
    prpl_request_trace = previous;
    if (in->tail.bytes) {
        in->tail.keep = keep;
        in->deadline = prpl_idle_deadline();
        return PRPL_WRITE_MORE;
    }
    return keep ? PRPL_REUSE : PRPL_CLOSE;
}

static int prpl_http_handle_async(prpl_http_server *server, int fd, prpl_http_input **parked) {
    PRPL_UNINIT_IO_BUF prpl_http_input stack_in;
    if (!*parked) {
        stack_in.tail = (prpl_http_tail){0};
        stack_in.header = stack_in.body = stack_in.size = stack_in.scan = stack_in.extra =
            stack_in.consumed = 0;
        stack_in.deadline = 0;
        stack_in.upload[0] = '\0';
        stack_in.trace = (prpl_trace_context){0};
        stack_in.reuse = false;
        stack_in.has_ctype = false;
        stack_in.bytes[0] = '\0';
    }
    prpl_http_input *in = *parked ? *parked : &stack_in;
    for (;;) {
        int action = in->tail.bytes ? prpl_http_flush(fd, in) : prpl_http_next(server, fd, in);
        if (action >= PRPL_READ_MORE)
            return prpl_http_park(parked, in, action);
        if (atomic_load(&server->drain_until))
            action = PRPL_CLOSE;
        if (action == PRPL_CLOSE || !in->extra) {
            prpl_http_forget(*parked);
            *parked = NULL;
            return action;
        }
        // Never start the next pipelined response until the previous one has drained.
        memmove(in->bytes, in->bytes + in->size, in->extra);
        in->size = in->extra;
        in->header = in->body = in->extra = in->scan = in->consumed = 0;
        in->upload[0] = 0;
        in->deadline = prpl_idle_deadline();
    }
}

static void prpl_http_accept(prpl_http_worker_slot *slot, prpl_http_clients *set) {
    int fd = prpl_http_receive(slot);
    if (fd < 0)
        return;
    struct timeval tv = {.tv_sec = PRPL_HTTP_IDLE};
    int yes = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    set->sockets[++set->count] = (struct pollfd){.fd = fd, .events = POLLIN};
    set->expires[set->count] = prpl_idle_deadline();
    set->pending[set->count] = NULL;
    set->flags[set->count] = 0;
    if (fd >= 0 && fd < 4096)
        set->fd_to_idx[fd] = (uint16_t)set->count;
}

static void prpl_http_idle(int ready, size_t clients) {
#if defined(PRPL_MEM_ENGINE_TREE)
    if (!ready && !clients)
        prpl_release_spares();
#else
    (void)ready;
    (void)clients;
#endif
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    if (!ready && !clients && prpl_reserve > 0) {
        prpl_refund(prpl_reserve);
        prpl_reserve = 0;
    }
#endif
}

// During drain, finish admitted requests, including partial reads and parked fibers.
// Idle keep-alive connections cannot start another request or extend the deadline.
static bool prpl_http_running(prpl_http_worker_slot *slot, prpl_http_clients *set) {
    prpl_http_server *server = slot->server;
    if (atomic_load(&server->stop))
        return false;
    int64_t until = atomic_load(&server->drain_until);
    if (!until)
        return true;
    if (pv_monotonic_now_ns() >= until)
        return false;
    bool busy = atomic_load(&slot->clients) > set->count;
    for (size_t i = 1; i <= set->count; ++i) {
        if (!set->expires[i] || set->pending[i]) {
            busy = true;
            continue;
        }
        struct pollfd fd = {.fd = set->sockets[i].fd, .events = POLLIN};
        if (poll(&fd, 1, 0) != 0)
            busy = true;
        else
            shutdown(fd.fd, SHUT_RD);
    }
    return busy;
}

#ifdef __linux__
static void prpl_epoll_drop(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                            size_t idx) {
    int fd = set->sockets[idx].fd;
    epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL);
    close(fd);
    prpl_http_forget(set->pending[idx]);
    atomic_fetch_sub(&slot->clients, 1);
    if (fd >= 0 && fd < 4096)
        set->fd_to_idx[fd] = 0;
    size_t last = set->count--;
    if (idx <= set->count) {
        set->sockets[idx] = set->sockets[last];
        set->expires[idx] = set->expires[last];
        set->flags[idx] = set->flags[last];
        set->pending[idx] = set->pending[last];
        int moved = set->sockets[idx].fd;
        if (moved >= 0 && moved < 4096)
            set->fd_to_idx[moved] = (uint16_t)idx;
    }
}

static size_t prpl_epoll_find(const prpl_http_clients *set, int fd) {
    if (fd >= 0 && fd < 4096)
        return set->fd_to_idx[fd];
    for (size_t i = 1; i <= set->count; ++i)
        if (set->sockets[i].fd == fd)
            return i;
    return 0;
}

static bool prpl_epoll_is_readable(int fd) {
    struct pollfd pfd = {.fd = fd, .events = POLLIN};
    int r = poll(&pfd, 1, 0);
    if (r < 0 && errno == EINTR)
        return true;
    if (r <= 0 || !(pfd.revents & POLLIN) || (pfd.revents & (POLLERR | POLLHUP | POLLNVAL)))
        return false;
    char peek = 0;
    return recv(fd, &peek, 1u, MSG_PEEK | MSG_DONTWAIT) > 0;
}

static void prpl_epoll_sweep(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set) {
    int64_t now = pv_monotonic_now_ns();
    for (size_t i = set->count; i > 0; --i) {
        if (set->expires[i] > 0 && set->expires[i] <= now) {
            if (prpl_epoll_is_readable(set->sockets[i].fd)) {
                set->expires[i] = prpl_idle_deadline();
                continue;
            }
            prpl_epoll_drop(epfd, slot, set, i);
        }
    }
}

static bool prpl_epoll_continue(int res, uint32_t events) {
    if (res == PRPL_READ_MORE || res == PRPL_WRITE_MORE)
        return true;
    return res == PRPL_REUSE && !(events & (EPOLLERR | EPOLLHUP | EPOLLRDHUP));
}

static bool prpl_epoll_watch(int epfd, int fd, int operation, bool writing) {
    uint32_t mask = writing ? EPOLLOUT : EPOLLIN | EPOLLRDHUP;
#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
    mask |= EPOLLET;
#endif
    struct epoll_event ev = {.events = mask, .data = {.fd = fd}};
    return !epoll_ctl(epfd, operation, fd, &ev);
}

#if PRPL_ASYNC_FIBERS
typedef struct {
    int epfd;
    prpl_http_worker_slot *slot;
    prpl_http_clients *set;
    int fd;
    size_t idx_hint;
    uint32_t events;
} prpl_http_fiber_task;

enum { PRPL_HTTP_TASK_CACHE_MAX = 64 };
static PRPL_TLS prpl_http_fiber_task *g_prpl_task_cache[PRPL_HTTP_TASK_CACHE_MAX];
static PRPL_TLS size_t g_prpl_task_cache_len = 0;

static prpl_http_fiber_task *prpl_http_task_take(void) {
    if (g_prpl_task_cache_len)
        return g_prpl_task_cache[--g_prpl_task_cache_len];
    return (prpl_http_fiber_task *)malloc(sizeof(prpl_http_fiber_task));
}

static void prpl_http_task_put(prpl_http_fiber_task *task) {
    if (!task)
        return;
    if (g_prpl_task_cache_len < PRPL_HTTP_TASK_CACHE_MAX)
        g_prpl_task_cache[g_prpl_task_cache_len++] = task;
    else
        free(task);
}

static void prpl_http_task_cache_clear(void) {
    while (g_prpl_task_cache_len)
        free(g_prpl_task_cache[--g_prpl_task_cache_len]);
}

static size_t prpl_epoll_find_hint(const prpl_http_clients *set, int fd, size_t hint) {
    if (hint > 0 && hint <= set->count && set->sockets[hint].fd == fd)
        return hint;
    return prpl_epoll_find(set, fd);
}

static void prpl_http_fiber_finish(const prpl_http_fiber_task *task, size_t idx, int res,
                                   prpl_http_input *parked) {
    task->set->expires[idx] =
        parked && parked->deadline
            ? parked->deadline
            : (task->set->now ? prpl_idle_deadline_from(task->set->now) : prpl_idle_deadline());
    bool want_write = res == PRPL_WRITE_MORE;
#if defined(PRPL_MODULE_HAS_ASYNC)
    task->set->flags[idx] &= (uint8_t)~PRPL_CLIENT_BUSY;
    bool was_write = (task->set->flags[idx] & PRPL_CLIENT_WRITING) != 0;
    bool touched = g_prpl_reactor && g_prpl_reactor->current &&
                   g_prpl_reactor->current->last_wait_fd == task->fd;
    if (want_write != was_write || touched) {
        if (want_write)
            task->set->flags[idx] |= PRPL_CLIENT_WRITING;
        else
            task->set->flags[idx] &= (uint8_t)~PRPL_CLIENT_WRITING;
        if (!prpl_epoll_watch(task->epfd, task->fd, EPOLL_CTL_MOD, want_write))
            prpl_epoll_drop(task->epfd, task->slot, task->set, idx);
    }
#else
    if (!prpl_epoll_watch(task->epfd, task->fd, EPOLL_CTL_ADD, want_write))
        prpl_epoll_drop(task->epfd, task->slot, task->set, idx);
#endif
}

static void prpl_http_fiber_run(void *arg) {
    prpl_http_fiber_task task = *(prpl_http_fiber_task *)arg;
    prpl_http_task_put((prpl_http_fiber_task *)arg);
    size_t idx = prpl_epoll_find_hint(task.set, task.fd, task.idx_hint);
    if (!idx)
        return;
    for (;;) {
        prpl_http_input *parked = task.set->pending[idx];
        task.set->pending[idx] = NULL;
        int res = prpl_http_handle_async(task.slot->server, task.fd, &parked);
        idx = prpl_epoll_find_hint(task.set, task.fd, idx);
        if (!idx) {
            prpl_http_forget(parked);
            return;
        }
        task.set->pending[idx] = parked;
        if (!prpl_epoll_continue(res, task.events)) {
            prpl_epoll_drop(task.epfd, task.slot, task.set, idx);
            return;
        }
#if defined(PRPL_MODULE_HAS_ASYNC)
        if (res != PRPL_WRITE_MORE && (task.set->flags[idx] & PRPL_CLIENT_RECHECK)) {
            task.set->flags[idx] &= (uint8_t)~PRPL_CLIENT_RECHECK;
            task.events = EPOLLIN;
            continue;
        }
#endif
        prpl_http_fiber_finish(&task, idx, res, parked);
        return;
    }
}

static bool prpl_epoll_spawn(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                             size_t idx, uint32_t events) {
    int fd = set->sockets[idx].fd;
    if (g_prpl_reactor && (events & (EPOLLIN | EPOLLOUT))) {
        prpl_http_fiber_task *task = prpl_http_task_take();
        if (task) {
            *task = (prpl_http_fiber_task){epfd, slot, set, fd, idx, events};
#if !defined(PRPL_MODULE_HAS_ASYNC)
            epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL);
#else
            set->flags[idx] =
                (uint8_t)((set->flags[idx] | PRPL_CLIENT_BUSY) & ~PRPL_CLIENT_RECHECK);
#endif
            int64_t expiry = set->expires[idx];
            set->expires[idx] = 0;
            if (prpl_reactor_spawn(g_prpl_reactor, prpl_http_fiber_run, task))
                return true;
            set->expires[idx] = expiry;
            prpl_http_task_put(task);
#if defined(PRPL_MODULE_HAS_ASYNC)
            set->flags[idx] &= (uint8_t)~PRPL_CLIENT_BUSY;
            int op = EPOLL_CTL_MOD;
#else
            int op = EPOLL_CTL_ADD;
#endif
            if (!prpl_epoll_watch(epfd, fd, op, events & EPOLLOUT)) {
                prpl_epoll_drop(epfd, slot, set, idx);
                return true;
            }
        }
    }
    // No fiber available. Re-arm or let level-triggered epoll notify us again.
    if (g_prpl_reactor && g_prpl_reactor->suspended_reads && (events & EPOLLIN)) {
#if defined(PRPL_MODULE_HAS_ASYNC)
        if (!prpl_epoll_watch(epfd, fd, EPOLL_CTL_MOD, false))
            prpl_epoll_drop(epfd, slot, set, idx);
#endif
        return true;
    }
    return false;
}
#endif

static void prpl_epoll_dispatch_client(int epfd, prpl_http_worker_slot *slot,
                                       prpl_http_clients *set, size_t idx, uint32_t events) {
    int fd = set->sockets[idx].fd;
#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
    if (prpl_epoll_spawn(epfd, slot, set, idx, events))
        return;
#endif
    int res = (events & (EPOLLIN | EPOLLOUT))
                  ? prpl_http_handle_async(slot->server, fd, &set->pending[idx])
                  : PRPL_CLOSE;
#if PRPL_ASYNC_FIBERS
    if (res == PRPL_STREAM_BODY && prpl_epoll_spawn(epfd, slot, set, idx, EPOLLIN))
        return;
#endif
    if (prpl_epoll_continue(res, events)) {
        set->expires[idx] =
            set->pending[idx] && set->pending[idx]->deadline
                ? set->pending[idx]->deadline
                : (set->now ? prpl_idle_deadline_from(set->now) : prpl_idle_deadline());
#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
        if (!prpl_epoll_watch(epfd, fd, EPOLL_CTL_MOD, res == PRPL_WRITE_MORE))
            prpl_epoll_drop(epfd, slot, set, idx);
#else
        if ((res == PRPL_WRITE_MORE) != !!(events & EPOLLOUT)) {
            if (!prpl_epoll_watch(epfd, fd, EPOLL_CTL_MOD, res == PRPL_WRITE_MORE))
                prpl_epoll_drop(epfd, slot, set, idx);
        }
#endif
    } else
        prpl_epoll_drop(epfd, slot, set, idx);
}

static void prpl_epoll_step(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                            struct epoll_event *evs, int ready) {
    for (int k = 0; k < ready; ++k) {
#if PRPL_ASYNC_FIBERS
        if (evs[k].data.u64 & PRPL_UPSTREAM_TAG) {
            if (g_prpl_reactor)
                prpl_reactor_wake_pooled_fd(g_prpl_reactor,
                                            (int)(evs[k].data.u64 & ~PRPL_UPSTREAM_TAG));
            continue;
        }
        if (evs[k].data.u64 & PRPL_FIBER_TAG) {
            if (g_prpl_reactor)
                prpl_reactor_wake_fd(g_prpl_reactor, (size_t)(evs[k].data.u64 & ~PRPL_FIBER_TAG));
            continue;
        }
#endif
        int fd = evs[k].data.fd;
        if (fd == slot->channel[0]) {
            if (set->count < PRPL_HTTP_CONNECTIONS) {
                size_t before = set->count;
                prpl_http_accept(slot, set);
                if (set->count > before) {
                    if (!prpl_epoll_watch(epfd, set->sockets[set->count].fd, EPOLL_CTL_ADD, false))
                        prpl_epoll_drop(epfd, slot, set, set->count);
                }
            }
            continue;
        }
        size_t idx = prpl_epoll_find(set, fd);
        if (idx) {
#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
            if (set->flags[idx] & PRPL_CLIENT_BUSY) {
                set->flags[idx] |= PRPL_CLIENT_RECHECK;
                continue;
            }
#endif
            prpl_epoll_dispatch_client(epfd, slot, set, idx, evs[k].events);
        }
    }
}

#if PRPL_ASYNC_FIBERS
static int prpl_epoll_wait_ms(prpl_reactor *reactor, prpl_http_clients *set, int last_ready,
                              int wait_ms, int64_t *next_tick) {
    if (!reactor->active) {
        *next_tick = 0;
        return 100;
    }
    if (!last_ready || !set->now || set->now >= *next_tick) {
        int next = prpl_reactor_tick(reactor);
        int64_t tick_now = pv_monotonic_now_ns();
        set->now = tick_now;
        reactor->now_ns = tick_now;
        *next_tick = tick_now + INT64_C(1000000);
        return next;
    }
    return wait_ms > 1 ? 1 : wait_ms;
}

static void prpl_epoll_idle_release(prpl_reactor *reactor, int ready, unsigned *idle_ticks) {
    if (!ready) {
        if (++(*idle_ticks) >= 50u) {
            prpl_reactor_release_idle(reactor);
            *idle_ticks = 0;
        }
    } else {
        *idle_ticks = 0;
    }
}
#endif

static void prpl_epoll_maybe_sweep(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                                   int ready, int64_t *next_sweep) {
    if (!ready) {
        prpl_epoll_sweep(epfd, slot, set);
        *next_sweep = 0;
    } else if (set->count && set->now >= *next_sweep) {
        prpl_epoll_sweep(epfd, slot, set);
        *next_sweep = set->now + INT64_C(250000000);
    }
}

static void prpl_http_worker_loop(prpl_http_worker_slot *slot, prpl_http_clients *set) {
    int epfd = epoll_create1(EPOLL_CLOEXEC);
    if (epfd < 0)
        return;
#if PRPL_ASYNC_FIBERS
    prpl_reactor reactor;
    memset(&reactor, 0, sizeof(reactor));
    reactor.epfd = epfd;
    g_prpl_reactor = &reactor;
    g_prpl_async_sleep_hook = prpl_async_yield_timer;
    unsigned idle_ticks = 0;
    int64_t next_tick = 0;
    int last_ready = 0;
#endif
    struct epoll_event cev = {.events = EPOLLIN, .data = {.fd = slot->channel[0]}};
    epoll_ctl(epfd, EPOLL_CTL_ADD, slot->channel[0], &cev);
    struct epoll_event evs[128];
    int64_t next_sweep = 0;
    int wait_ms = 100;
    while (prpl_http_running(slot, set)) {
#if PRPL_ASYNC_FIBERS
        wait_ms = prpl_epoll_wait_ms(&reactor, set, last_ready, wait_ms, &next_tick);
#endif
        int ready = epoll_wait(epfd, evs, 128, wait_ms);
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready < 0)
            break;
        prpl_http_idle(ready, set->count);
#if PRPL_ASYNC_FIBERS
        last_ready = ready;
        prpl_epoll_idle_release(&reactor, ready, &idle_ticks);
#endif
        if (ready) {
            set->now = pv_monotonic_now_ns();
#if PRPL_ASYNC_FIBERS
            reactor.now_ns = set->now;
#endif
        }
        prpl_epoll_step(epfd, slot, set, evs, ready);
        prpl_epoll_maybe_sweep(epfd, slot, set, ready, &next_sweep);
    }
#if PRPL_ASYNC_FIBERS
    prpl_reactor_destroy(&reactor);
    g_prpl_async_sleep_hook = NULL;
    g_prpl_reactor = NULL;
#endif
    close(epfd);
}
#else
static void prpl_http_ready(prpl_http_worker_slot *slot, prpl_http_clients *set) {
    prpl_http_server *server = slot->server;
    int64_t now = pv_monotonic_now_ns();
    for (size_t i = set->count; i > 0; --i) {
        struct pollfd client = set->sockets[i];
        if (!client.revents) {
            if (set->expires[i] > now)
                continue;
            if (poll(&client, 1, 0) < 0 && errno == EINTR)
                continue;
        }
        if ((client.revents & client.events) &&
            prpl_http_handle_async(server, client.fd, &set->pending[i])) {
            set->sockets[i].events =
                set->pending[i] && set->pending[i]->tail.bytes ? POLLOUT : POLLIN;
            set->expires[i] = set->pending[i] && set->pending[i]->deadline
                                  ? set->pending[i]->deadline
                                  : prpl_idle_deadline();
            continue;
        }
        close(client.fd);
        atomic_fetch_sub(&slot->clients, 1);
        prpl_http_forget(set->pending[i]);
        set->pending[i] = set->pending[set->count];
        set->sockets[i] = set->sockets[set->count];
        set->expires[i] = set->expires[set->count--];
    }
    if (set->sockets[0].revents & POLLIN)
        prpl_http_accept(slot, set);
}

static void prpl_http_worker_loop(prpl_http_worker_slot *slot, prpl_http_clients *set) {
#if PRPL_ASYNC_FIBERS && (defined(__APPLE__) || defined(__FreeBSD__))
    prpl_reactor reactor;
    memset(&reactor, 0, sizeof(reactor));
    reactor.epfd = kqueue();
    if (reactor.epfd >= 0) {
        (void)fcntl(reactor.epfd, F_SETFD, FD_CLOEXEC);
        g_prpl_reactor = &reactor;
        g_prpl_async_sleep_hook = prpl_async_yield_timer;
    }
#endif
    while (prpl_http_running(slot, set)) {
        int listener = set->count < PRPL_HTTP_CONNECTIONS ? slot->channel[0] : -1;
        set->sockets[0] = (struct pollfd){.fd = listener, .events = POLLIN};
#if PRPL_ASYNC_FIBERS && (defined(__APPLE__) || defined(__FreeBSD__))
        int wait_ms = reactor.epfd >= 0 ? prpl_reactor_tick(&reactor) : 100;
#else
        int wait_ms = 100;
#endif
        int ready = poll(set->sockets, set->count + 1, wait_ms);
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready < 0 || (set->sockets[0].revents & (POLLERR | POLLHUP | POLLNVAL)))
            break;
        prpl_http_idle(ready, set->count);
        prpl_http_ready(slot, set);
    }
#if PRPL_ASYNC_FIBERS && (defined(__APPLE__) || defined(__FreeBSD__))
    if (reactor.epfd >= 0) {
        prpl_reactor_destroy(&reactor);
        g_prpl_async_sleep_hook = NULL;
        g_prpl_reactor = NULL;
        close(reactor.epfd);
    }
#endif
}
#endif

// Finish committed replies concurrently. Do not start another handler during shutdown.
static void prpl_http_drain_output(prpl_http_clients *set, int64_t stop) {
    if (!stop)
        stop = prpl_idle_deadline();
    for (;;) {
        int64_t now = pv_monotonic_now_ns();
        if (now >= stop)
            return;
        int64_t nearest = stop;
        size_t active = 0;
        struct pollfd ready[PRPL_HTTP_CONNECTIONS];
        for (size_t i = 1; i <= set->count; ++i) {
            prpl_http_input *in = set->pending[i];
            if (!in || !in->tail.bytes)
                continue;
            int fd = set->sockets[i].fd;
            if (prpl_http_flush(fd, in) != PRPL_WRITE_MORE) {
                prpl_http_release_tail(&in->tail);
                continue;
            }
            if (in->deadline < nearest)
                nearest = in->deadline;
            ready[active++] = (struct pollfd){.fd = fd, .events = POLLOUT};
        }
        if (!active)
            return;
        int wait_ms = (int)((nearest - now + 999999) / 1000000);
        if (poll(ready, active, wait_ms) < 0 && errno != EINTR)
            return;
    }
}

static void *prpl_http_worker(void *arg) {
    prpl_http_worker_slot *slot = arg;
    prpl_http_server *server = slot->server;
    g_prpl_is_worker_thread = true;
    g_prpl_worker_served = 0;
    g_prpl_worker_idx = (size_t)(slot - server->workers);
    prpl_credit = &server->available;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    int64_t saved_reserve = prpl_reserve;
    prpl_reserve = 0;
#endif
    prpl_depth = server->depth;
    prpl_http_clients set = {0};
    prpl_http_worker_loop(slot, &set);
    int64_t until = atomic_load(&server->drain_until);
    prpl_http_drain_output(&set, until);
    while (set.count) {
        prpl_http_forget(set.pending[set.count]);
        close(set.sockets[set.count--].fd);
    }
    if (g_prpl_worker_served) {
        atomic_fetch_add(&server->served, g_prpl_worker_served);
        g_prpl_worker_served = 0;
    }
    if (!until)
        atomic_store(&server->stop, true);
    prpl_http_wake(server);
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    if (prpl_reserve > 0)
        prpl_refund(prpl_reserve);
    prpl_reserve = saved_reserve;
#endif
    prpl_credit = NULL;
    prpl_client_pool_clear();
#if PRPL_ASYNC_FIBERS && defined(__linux__)
    prpl_http_task_cache_clear();
#endif
    prpl_rt_thread_cleanup();
    return NULL;
}
#endif
