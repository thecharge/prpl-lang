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

#ifdef __linux__
static void prpl_epoll_drop(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set,
                            size_t idx) {
    int fd = set->sockets[idx].fd;
    epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL);
    close(fd);
    free(set->pending[idx]);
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

static void prpl_epoll_sweep(int epfd, prpl_http_worker_slot *slot, prpl_http_clients *set) {
    int64_t now = pv_monotonic_now_ns();
    for (size_t i = set->count; i > 0; --i) {
        if (set->expires[i] > 0 && set->expires[i] <= now)
            prpl_epoll_drop(epfd, slot, set, i);
    }
}

#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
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
        free(parked);
        return;
    }
    task.set->pending[idx] = parked;
    if (res == 2 || (res == 1 && !(task.events & (EPOLLERR | EPOLLHUP | EPOLLRDHUP)))) {
        task.set->expires[idx] = prpl_idle_deadline();
        struct epoll_event ev = {.events = EPOLLIN | EPOLLRDHUP, .data = {.fd = task.fd}};
        epoll_ctl(task.epfd, EPOLL_CTL_ADD, task.fd, &ev);
    } else {
        prpl_epoll_drop(task.epfd, task.slot, task.set, idx);
    }
}
#endif

static void prpl_epoll_dispatch_client(int epfd, prpl_http_worker_slot *slot,
                                       prpl_http_clients *set, size_t idx, uint32_t events) {
    int fd = set->sockets[idx].fd;
#if PRPL_ASYNC_FIBERS && defined(PRPL_MODULE_HAS_ASYNC)
    if (g_prpl_reactor && (events & EPOLLIN)) {
        prpl_http_fiber_task *task = (prpl_http_fiber_task *)malloc(sizeof(*task));
        if (task) {
            *task = (prpl_http_fiber_task){epfd, slot, set, fd, events};
            epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL);
            set->expires[idx] = 0;
            if (prpl_reactor_spawn(g_prpl_reactor, prpl_http_fiber_run, task))
                return;
            free(task);
            struct epoll_event ev = {.events = EPOLLIN | EPOLLRDHUP, .data = {.fd = fd}};
            epoll_ctl(epfd, EPOLL_CTL_ADD, fd, &ev);
        }
    }
#endif
    int res = (events & EPOLLIN) ? prpl_http_handle_async(slot->server, fd, &set->pending[idx]) : 0;
    if (res == 2 || (res == 1 && !(events & (EPOLLERR | EPOLLHUP | EPOLLRDHUP))))
        set->expires[idx] = prpl_idle_deadline();
    else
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
    prpl_http_server *server = slot->server;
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
    while (!atomic_load(&server->stop)) {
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
    g_prpl_async_sleep_hook = NULL;
    g_prpl_reactor = NULL;
    prpl_reactor_destroy(&reactor);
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
        if ((client.revents & POLLIN) && prpl_http_handle(server, client.fd)) {
            set->expires[i] = prpl_idle_deadline();
            continue;
        }
        close(client.fd);
        atomic_fetch_sub(&slot->clients, 1);
        set->sockets[i] = set->sockets[set->count];
        set->expires[i] = set->expires[set->count--];
    }
    if (set->sockets[0].revents & POLLIN)
        prpl_http_accept(slot, set);
}

static void prpl_http_worker_loop(prpl_http_worker_slot *slot, prpl_http_clients *set) {
    prpl_http_server *server = slot->server;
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
    while (!atomic_load(&server->stop)) {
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
        g_prpl_async_sleep_hook = NULL;
        g_prpl_reactor = NULL;
        prpl_reactor_destroy(&reactor);
        close(reactor.kqfd);
    }
#endif
}
#endif

static void *prpl_http_worker(void *arg) {
    prpl_http_worker_slot *slot = arg;
    prpl_http_server *server = slot->server;
    g_prpl_is_worker_thread = true;
    prpl_credit = &server->available;
    prpl_depth = server->depth;
    prpl_http_clients set = {0};
    prpl_http_worker_loop(slot, &set);
    while (set.count) {
        free(set.pending[set.count]);
        close(set.sockets[set.count--].fd);
    }
    atomic_store(&server->stop, true);
    prpl_http_wake(server);
    prpl_credit = NULL;
    prpl_rt_thread_cleanup();
    return NULL;
}
#endif
