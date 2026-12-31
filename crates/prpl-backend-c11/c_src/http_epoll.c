#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    struct pollfd sockets[PRPL_HTTP_CONNECTIONS + 1];
    int64_t expires[PRPL_HTTP_CONNECTIONS + 1];
    prpl_http_input *pending[PRPL_HTTP_CONNECTIONS + 1];
    size_t count;
} prpl_http_clients;

static int64_t prpl_idle_deadline(void) {
    return pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
}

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

static PRPL_TLS prpl_http_input g_prpl_http_scratch_in;
static PRPL_TLS bool g_prpl_http_scratch_busy = false;

static prpl_http_input *prpl_http_acquire_input(prpl_http_input *parked, bool *use_scratch,
                                                prpl_http_input **heap_tmp) {
    if (parked)
        return parked;
    if (!g_prpl_http_scratch_busy) {
        g_prpl_http_scratch_busy = true;
        *use_scratch = true;
        prpl_http_input *in = &g_prpl_http_scratch_in;
        in->tail = (prpl_http_tail){0};
        in->header = in->body = in->size = in->scan = in->extra = in->consumed = 0;
        in->deadline = 0;
        in->upload[0] = '\0';
        in->trace = (prpl_trace_context){0};
        in->reuse = false;
        in->bytes[0] = '\0';
        return in;
    }
    *heap_tmp = calloc(1, sizeof(**heap_tmp));
    return *heap_tmp;
}

static int prpl_http_handle_async(prpl_http_server *server, int fd, prpl_http_input **parked) {
    bool use_scratch = false;
    prpl_http_input *heap_tmp = NULL;
    prpl_http_input *in = prpl_http_acquire_input(*parked, &use_scratch, &heap_tmp);
    if (!in)
        return PRPL_CLOSE;
    int result = PRPL_CLOSE;
    for (;;) {
        int action = in->tail.bytes ? prpl_http_flush(fd, in) : prpl_http_next(server, fd, in);
        if (action >= PRPL_READ_MORE) {
            if (heap_tmp) {
                *parked = heap_tmp;
                heap_tmp = NULL;
                result = action;
            } else {
                result = prpl_http_park(parked, in, action);
            }
            break;
        }
        if (atomic_load(&server->drain_until))
            action = PRPL_CLOSE;
        if (action == PRPL_CLOSE || !in->extra) {
            prpl_http_forget(*parked);
            *parked = NULL;
            result = action;
            break;
        }
        // Never start the next pipelined response until the previous one has drained.
        memmove(in->bytes, in->bytes + in->size, in->extra);
        in->size = in->extra;
        in->header = in->body = in->extra = in->scan = in->consumed = 0;
        in->upload[0] = 0;
        in->deadline = prpl_idle_deadline();
    }
    if (heap_tmp) {
        prpl_http_release_tail(&heap_tmp->tail);
        free(heap_tmp);
    }
    if (use_scratch)
        g_prpl_http_scratch_busy = false;
    return result;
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
}

static void prpl_http_idle(int ready, size_t clients) {
#if defined(PRPL_MEM_ENGINE_TREE)
    if (!ready && !clients)
        prpl_release_spares();
#else
    (void)ready;
    (void)clients;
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
    set->sockets[idx] = set->sockets[set->count];
    set->expires[idx] = set->expires[set->count];
    set->pending[idx] = set->pending[set->count--];
}

static size_t prpl_epoll_find(const prpl_http_clients *set, int fd) {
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
    struct epoll_event ev = {.events = mask, .data = {.fd = fd}};
    return !epoll_ctl(epfd, operation, fd, &ev);
}

#if PRPL_ASYNC_FIBERS
typedef struct {
    int epfd;
    prpl_http_worker_slot *slot;
    prpl_http_clients *set;
    int fd;
    uint32_t events;
} prpl_http_fiber_task;

static void prpl_http_fiber_run(void *arg) {
    prpl_http_fiber_task task = *(prpl_http_fiber_task *)arg;
    free(arg);
    size_t idx = prpl_epoll_find(task.set, task.fd);
    if (!idx)
        return;
    prpl_http_input *parked = task.set->pending[idx];
    task.set->pending[idx] = NULL;
    int res = prpl_http_handle_async(task.slot->server, task.fd, &parked);
    idx = prpl_epoll_find(task.set, task.fd);
    if (!idx) {
        prpl_http_forget(parked);
        return;
    }
    task.set->pending[idx] = parked;
    if (prpl_epoll_continue(res, task.events)) {
        task.set->expires[idx] =
            parked && parked->deadline ? parked->deadline : prpl_idle_deadline();
        if (!prpl_epoll_watch(task.epfd, task.fd, EPOLL_CTL_ADD, res == PRPL_WRITE_MORE))
            prpl_epoll_drop(task.epfd, task.slot, task.set, idx);
    } else {
        prpl_epoll_drop(task.epfd, task.slot, task.set, idx);
    }
}

static bool prpl_epoll_spawn(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                             size_t idx, uint32_t events) {
    int fd = set->sockets[idx].fd;
    if (g_prpl_reactor && (events & (EPOLLIN | EPOLLOUT))) {
        prpl_http_fiber_task *task = (prpl_http_fiber_task *)malloc(sizeof(*task));
        if (task) {
            *task = (prpl_http_fiber_task){epfd, slot, set, fd, events};
            epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL);
            int64_t expiry = set->expires[idx];
            set->expires[idx] = 0;
            if (prpl_reactor_spawn(g_prpl_reactor, prpl_http_fiber_run, task))
                return true;
            set->expires[idx] = expiry;
            free(task);
            if (!prpl_epoll_watch(epfd, fd, EPOLL_CTL_ADD, events & EPOLLOUT)) {
                prpl_epoll_drop(epfd, slot, set, idx);
                return true;
            }
        }
    }
    // No fiber available. Level-triggered epoll will notify us again.
    return g_prpl_reactor && g_prpl_reactor->suspended_reads && (events & EPOLLIN);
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
        set->expires[idx] = set->pending[idx] && set->pending[idx]->deadline
                                ? set->pending[idx]->deadline
                                : prpl_idle_deadline();
        if ((res == PRPL_WRITE_MORE) != !!(events & EPOLLOUT)) {
            if (!prpl_epoll_watch(epfd, fd, EPOLL_CTL_MOD, res == PRPL_WRITE_MORE))
                prpl_epoll_drop(epfd, slot, set, idx);
        }
    } else
        prpl_epoll_drop(epfd, slot, set, idx);
}

static void prpl_epoll_step(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                            struct epoll_event *evs, int ready) {
    for (int k = 0; k < ready; ++k) {
#if PRPL_ASYNC_FIBERS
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
                    struct epoll_event ev = {.events = EPOLLIN | EPOLLRDHUP,
                                             .data = {.fd = set->sockets[set->count].fd}};
                    epoll_ctl(epfd, EPOLL_CTL_ADD, set->sockets[set->count].fd, &ev);
                }
            }
            continue;
        }
        size_t idx = prpl_epoll_find(set, fd);
        if (idx)
            prpl_epoll_dispatch_client(epfd, slot, set, idx, evs[k].events);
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
#endif
    struct epoll_event cev = {.events = EPOLLIN, .data = {.fd = slot->channel[0]}};
    epoll_ctl(epfd, EPOLL_CTL_ADD, slot->channel[0], &cev);
    struct epoll_event evs[64];
    unsigned idle_ticks = 0;
    while (prpl_http_running(slot, set)) {
#if PRPL_ASYNC_FIBERS
        int wait_ms = prpl_reactor_tick(&reactor);
#else
        int wait_ms = 100;
#endif
        int ready = epoll_wait(epfd, evs, 64, wait_ms);
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready < 0)
            break;
        prpl_http_idle(ready, set->count);
#if PRPL_ASYNC_FIBERS
        if (!ready) {
            if (++idle_ticks >= 50u) {
                prpl_reactor_release_idle(&reactor);
                idle_ticks = 0;
            }
        } else {
            idle_ticks = 0;
        }
#endif
        prpl_epoll_step(epfd, slot, set, evs, ready);
        prpl_epoll_sweep(epfd, slot, set);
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
    reactor.kqfd = kqueue();
    if (reactor.kqfd >= 0) {
        (void)fcntl(reactor.kqfd, F_SETFD, FD_CLOEXEC);
        g_prpl_reactor = &reactor;
        g_prpl_async_sleep_hook = prpl_async_yield_timer;
    }
#endif
    while (prpl_http_running(slot, set)) {
        int listener = set->count < PRPL_HTTP_CONNECTIONS ? slot->channel[0] : -1;
        set->sockets[0] = (struct pollfd){.fd = listener, .events = POLLIN};
#if PRPL_ASYNC_FIBERS && (defined(__APPLE__) || defined(__FreeBSD__))
        int wait_ms = reactor.kqfd >= 0 ? prpl_reactor_tick(&reactor) : 100;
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
    if (reactor.kqfd >= 0) {
        prpl_reactor_destroy(&reactor);
        g_prpl_async_sleep_hook = NULL;
        g_prpl_reactor = NULL;
        close(reactor.kqfd);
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
    prpl_credit = &server->available;
    prpl_depth = server->depth;
    prpl_http_clients set = {0};
    prpl_http_worker_loop(slot, &set);
    int64_t until = atomic_load(&server->drain_until);
    prpl_http_drain_output(&set, until);
    while (set.count) {
        prpl_http_forget(set.pending[set.count]);
        close(set.sockets[set.count--].fd);
    }
    if (!until)
        atomic_store(&server->stop, true);
    prpl_http_wake(server);
    prpl_credit = NULL;
    prpl_client_pool_clear();
    prpl_rt_thread_cleanup();
    return NULL;
}
#endif
