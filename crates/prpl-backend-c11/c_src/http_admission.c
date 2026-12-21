#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <fcntl.h>
#include <poll.h>
#ifdef __linux__
#include <sched.h>
#endif

static long prpl_http_env_threads(void) {
    const char *env = getenv(PRPL_ENV_THREADS);
    if (!env || !*env)
        return 0;
    char *end = NULL;
    long forced = strtol(env, &end, 10);
    return (end != env && *end == '\0' && forced >= 1) ? forced : 0;
}

static long prpl_http_cgroup_cpus(void) {
#ifdef __linux__
    FILE *f = fopen("/sys/fs/cgroup/cpu.max", "r");
    if (!f)
        return 0;
    char buf[64];
    long long quota = -1, period = 100000;
    int ok = fgets(buf, sizeof(buf), f) && strncmp(buf, "max", 3) != 0 &&
             sscanf(buf, "%lld %lld", &quota, &period) == 2 && quota > 0 && period > 0;
    fclose(f);
    if (ok) {
        long limit = (long)((quota + period - 1) / period);
        return limit > 0 ? limit : 1;
    }
#endif
    return 0;
}

static size_t prpl_http_worker_count(void) {
    long forced = prpl_http_env_threads();
    if (forced >= 1)
        return forced < PRPL_HTTP_WORKERS ? (size_t)forced : PRPL_HTTP_WORKERS;
    long online = sysconf(_SC_NPROCESSORS_ONLN);
#ifdef __linux__
    cpu_set_t allowed;
    if (sched_getaffinity(0, sizeof(allowed), &allowed) == 0)
        online = CPU_COUNT(&allowed);
#endif
    long cgroup = prpl_http_cgroup_cpus();
    if (cgroup > 0 && cgroup < online)
        online = cgroup;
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

static bool prpl_http_admit(int listener, prpl_http_worker_slot *workers, size_t width,
                            atomic_bool *stop) {
    size_t next = 0;
    while (!atomic_load(stop)) {
        struct pollfd ready = {.fd = listener, .events = POLLIN};
        int n = poll(&ready, 1, 100);
        if (!n || (n < 0 && errno == EINTR))
            continue;
        if (n < 0 || !(ready.revents & POLLIN))
            return false;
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
        next = (index + 1) % width;
    }
    return true;
}
#endif
