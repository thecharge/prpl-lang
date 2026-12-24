#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <fcntl.h>
#include <poll.h>

static size_t prpl_http_worker_count(void) {
    int64_t online = prpl_effective_cpus();
    size_t budget = prpl_http_remaining();
    if (budget < (size_t)1024 * 1024 * 1024) {
        long mem_cap = (long)(budget / (4UL * 1024UL * 1024UL));
        if (mem_cap < 1)
            mem_cap = 1;
        if (mem_cap < online)
            online = mem_cap;
    }
    if (online < 1)
        return 1;
    return online < PRPL_HTTP_WORKERS ? (size_t)online : PRPL_HTTP_WORKERS;
}

// One acceptor owns the listener. Worker counts include descriptors in transit.
typedef struct {
    void *server;
    pthread_t thread;
    int channel[2];
    atomic_size_t clients;
} prpl_http_worker_slot;

#ifdef PRPL_OBSERVE_HTTP
#include "prpl_http_observer.h"
#else
#define prpl_observe_workers(workers, width) ((void)0)
#define prpl_observe_response(result) ((void)0)
#define prpl_observe_relay(relay) ((void)0)
#define prpl_observe_request(enter) ((void)0)
#endif

static int prpl_http_receive(prpl_http_worker_slot *slot) {
    int fd = -1;
    ssize_t n;
    do {
        n = read(slot->channel[0], &fd, sizeof(fd));
    } while (n < 0 && errno == EINTR);
    return n == sizeof(fd) ? fd : -1;
}

// Both pipe ends stay open until the worker has joined. Drain any unclaimed descriptors.
static void prpl_http_dispose(prpl_http_worker_slot *slot) {
    close(slot->channel[1]);
    int fd;
    while ((fd = prpl_http_receive(slot)) >= 0)
        close(fd);
    close(slot->channel[0]);
}

static bool prpl_http_channel(prpl_http_worker_slot *slot, void *server) {
    slot->server = server;
    atomic_init(&slot->clients, 0);
    if (pipe(slot->channel))
        return false;
    for (size_t i = 0; i < 2; ++i) {
        int fd = slot->channel[i];
        if (fcntl(fd, F_SETFD, FD_CLOEXEC) < 0 || fcntl(fd, F_SETFL, O_NONBLOCK) < 0) {
            prpl_http_dispose(slot);
            return false;
        }
    }
    return true;
}

static size_t prpl_http_choose(prpl_http_worker_slot *workers, size_t width, size_t start) {
    size_t best = width;
    size_t least = PRPL_HTTP_CONNECTIONS;
    for (size_t i = 0; i < width; ++i) {
        size_t index = (start + i) % width;
        size_t count = atomic_load(&workers[index].clients);
        if (!count)
            return index;
        if (count < least) {
            least = count;
            best = index;
        }
    }
    return best;
}

static bool prpl_http_assign(prpl_http_worker_slot *slot, int fd) {
    atomic_fetch_add(&slot->clients, 1);
    ssize_t n;
    do {
        n = write(slot->channel[1], &fd, sizeof(fd));
    } while (n < 0 && errno == EINTR);
    if (n == sizeof(fd))
        return true;
    atomic_fetch_sub(&slot->clients, 1);
    close(fd);
    return false;
}

// Signal handlers must never retain a pointer into a finished server's stack.
static atomic_bool prpl_http_quiesce = false;

static bool prpl_http_admitting(atomic_bool *stop, size_t notice_ms, int64_t *until) {
    if (atomic_load(stop))
        return false;
    if (!atomic_load(&prpl_http_quiesce))
        return true;
    int64_t now = pv_monotonic_now_ns();
    if (!*until)
        *until = now + (int64_t)notice_ms * INT64_C(1000000);
    return now < *until;
}

static bool prpl_http_admit(int listener, prpl_http_worker_slot *workers, size_t width,
                            atomic_bool *stop, size_t notice_ms) {
    size_t next = 0;
    int64_t until = 0;
    while (prpl_http_admitting(stop, notice_ms, &until)) {
        prpl_observe_workers(workers, width);
        struct pollfd ready = {.fd = listener, .events = POLLIN};
        int n = poll(&ready, 1, 100);
        if (!n || (n < 0 && errno == EINTR))
            continue;
        if (n < 0 || !(ready.revents & POLLIN))
            return false;
        if (!prpl_http_admitting(stop, notice_ms, &until))
            break;
        size_t index = prpl_http_choose(workers, width, next);
        if (index == width) {
            poll(NULL, 0, 1);
            continue;
        }
        int fd = accept(listener, NULL, NULL);
        if (fd < 0) {
            if (errno == EAGAIN || errno == EINTR || errno == ECONNABORTED)
                continue;
            return false;
        }
        (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
#ifdef SO_NOSIGPIPE
        int nosig = 1;
        (void)setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &nosig, sizeof(nosig));
#endif
        if (!prpl_http_assign(&workers[index], fd))
            return false;
        // Reuse a warm idle worker for serial clients. Overlap still selects the least busy.
        next = index;
    }
    return true;
}
#endif
