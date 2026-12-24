// Fixed-response loopback HTTP/1.1 subset. Workers only share immutable response bytes.
// They never enter the PRPL allocator, handler VM, or mutable runtime state.
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <poll.h>
#include <strings.h>
enum { FX_SLOTS = 2, FX_HEAD = 2048, FX_QUEUE = 8192, FX_MAX_REPLY = 512 };
typedef struct {
    int listener;
    const char *path;
    size_t path_len, size;
    char reply[FX_MAX_REPLY];
    atomic_bool stop;
} fx_config;
typedef struct {
    char input[FX_HEAD + 1], output[FX_QUEUE];
    size_t used, sent, queued;
    time_t since;
    bool closing;
} fx_conn;

static const char fx_missing[] =
    "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nContent-Type: text/plain\r\n\r\nnot found";
static const char fx_invalid[] =
    "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";

typedef struct {
    bool host;
    bool connection;
} fx_headers;

static bool fx_ascii(const char *begin, const char *end, char minimum) {
    for (; begin < end; ++begin)
        if (*begin < minimum || *begin > '~')
            return false;
    return true;
}

static bool fx_token(const char *p, size_t n, const char *token, size_t len) {
    return n == len && strncasecmp(p, token, len) == 0;
}

static bool fx_accept_header(const char *p, const char *end, fx_headers *headers, bool *closing) {
    const char *colon = memchr(p, ':', (size_t)(end - p));
    if (!colon || colon == p)
        return false;
    size_t key = (size_t)(colon - p);
    if (fx_token(p, key, "Host", 4)) {
        if (headers->host || !prpl_http_host(colon + 1, end))
            return false;
        headers->host = true;
        return true;
    }
    const char *value = colon + 1;
    while (value < end && *value == ' ')
        ++value;
    if (!fx_ascii(value, end, ' '))
        return false;
    size_t n = (size_t)(end - value);
    if (fx_token(p, key, "Connection", 10)) {
        if (headers->connection)
            return false;
        headers->connection = true;
        if (fx_token(value, n, "close", 5)) {
            *closing = true;
            return true;
        }
        return fx_token(value, n, "keep-alive", 10);
    }
    return fx_token(p, key, "Accept", 6) || fx_token(p, key, "User-Agent", 10);
}

// Only accept bodyless GET. Reject ambiguous framing, unknown extensions and folded lines.
static int fx_parse(const char *p, const char *end, const fx_config *cfg, bool *closing) {
    const char *line = strstr(p, "\r\n");
    if (!line || line - p < 14 || memcmp(p, "GET /", 5) || memcmp(line - 9, " HTTP/1.1", 9))
        return 400;
    const char *path = p + 4;
    size_t len = (size_t)(line - 9 - path);
    if (!fx_ascii(path, path + len, '!'))
        return 400;
    fx_headers headers = {0};
    for (p = line + 2; p < end; p = line + 2) {
        line = strstr(p, "\r\n");
        if (!line || line > end || !fx_accept_header(p, line, &headers, closing))
            return 400;
    }
    if (!headers.host)
        return 400;
    return len == cfg->path_len && !memcmp(path, cfg->path, len) ? 200 : 404;
}

static void fx_batch(fx_conn *c, const fx_config *cfg) {
    size_t offset = 0;
    c->input[c->used] = 0;
    while (!c->closing && offset < c->used && FX_QUEUE - c->queued >= FX_MAX_REPLY) {
        char *start = c->input + offset;
        char *end = strstr(start, "\r\n\r\n");
        if (!end && c->used - offset < FX_HEAD && !memchr(start, 0, c->used - offset))
            break;
        int code = end ? fx_parse(start, end, cfg, &c->closing) : 400;
        const char *reply = cfg->reply;
        size_t size = cfg->size;
        if (code == 400) {
            c->closing = true;
            reply = fx_invalid;
            size = sizeof(fx_invalid) - 1;
        } else if (code == 404) {
            reply = fx_missing;
            size = sizeof(fx_missing) - 1;
        }
        memcpy(c->output + c->queued, reply, size);
        c->queued += size;
        offset = c->closing ? c->used : (size_t)(end - c->input) + 4;
    }
    c->used -= offset;
    if (offset && c->used)
        memmove(c->input, c->input + offset, c->used);
}

static bool fx_flush(int fd, fx_conn *c, const fx_config *cfg, time_t now) {
    ssize_t n = send(fd, c->output + c->sent, c->queued - c->sent, MSG_NOSIGNAL);
    if (n < 0 && errno != EAGAIN && errno != EINTR)
        return false;
    if (n > 0)
        c->sent += (size_t)n;
    if (c->sent == c->queued) {
        if (c->closing)
            return false;
        c->sent = c->queued = 0;
        c->since = now;
        if (c->used)
            fx_batch(c, cfg);
    }
    return true;
}

static bool fx_step(struct pollfd *fd, fx_conn *c, const fx_config *cfg, time_t now) {
    if (now - c->since >= 5 || (fd->revents & (POLLERR | POLLNVAL | POLLHUP)))
        return false;
    if (fd->revents & POLLIN) {
        ssize_t n = recv(fd->fd, c->input + c->used, FX_HEAD - c->used, 0);
        if (n <= 0)
            return n < 0 && (errno == EAGAIN || errno == EINTR);
        c->used += (size_t)n;
        fx_batch(c, cfg);
    }
    if (c->queued && (fd->revents & (POLLIN | POLLOUT))) {
        if (!fx_flush(fd->fd, c, cfg, now))
            return false;
    }
    fd->events = c->queued ? POLLOUT : POLLIN;
    return true;
}

static bool fx_accept(const fx_config *cfg, struct pollfd *fd, fx_conn *slot, time_t now) {
    int client = accept4(cfg->listener, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
    if (client < 0) {
        return errno == EINTR || errno == EAGAIN || errno == ECONNABORTED;
    }
    int one = 1;
    setsockopt(client, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    *fd = (struct pollfd){.fd = client, .events = POLLIN};
    *slot = (fx_conn){.since = now};
    return true;
}

static int fx_free_slot(const struct pollfd *fds) {
    for (int i = FX_SLOTS; i > 0; --i)
        if (fds[i].fd < 0)
            return i;
    return 0;
}

static void fx_service_clients(struct pollfd *fds, fx_conn *slots, const fx_config *cfg,
                               time_t now) {
    for (int i = 1; i <= FX_SLOTS; ++i) {
        if (fds[i].fd >= 0 && !fx_step(&fds[i], &slots[i - 1], cfg, now)) {
            close(fds[i].fd);
            fds[i].fd = -1;
        }
    }
}

static void *fx_worker(void *arg) {
    fx_config *cfg = arg;
    struct pollfd fds[FX_SLOTS + 1] = {{.fd = cfg->listener, .events = POLLIN}};
    fx_conn *slots = calloc(FX_SLOTS, sizeof(*slots));
    for (int i = 1; i <= FX_SLOTS; ++i)
        fds[i].fd = -1;
    while (slots && !atomic_load(&cfg->stop)) {
        int free_slot = fx_free_slot(fds);
        fds[0].events = free_slot ? POLLIN : 0;
        int ready = poll(fds, FX_SLOTS + 1, 500);
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready < 0 || (fds[0].revents & (POLLERR | POLLNVAL | POLLHUP)))
            break;
        struct timespec ts;
        if (clock_gettime(CLOCK_MONOTONIC, &ts))
            break;
        fx_service_clients(fds, slots, cfg, ts.tv_sec);
        if (free_slot && (fds[0].revents & POLLIN)) {
            if (!fx_accept(cfg, &fds[free_slot], &slots[free_slot - 1], ts.tv_sec))
                break;
        }
    }
    atomic_store(&cfg->stop, true);
    for (int i = 1; i <= FX_SLOTS; ++i)
        if (fds[i].fd >= 0)
            close(fds[i].fd);
    free(slots);
    return NULL;
}

static int fx_serve(int64_t port, const char *path, const char *body) {
    if (port < 1024 || port > 65535 || !path || path[0] != '/' || strlen(path) > 256 || !body ||
        strlen(body) > 384)
        return -1;
    if (!fx_ascii(path, path + strlen(path), '!'))
        return -1;
    fx_config cfg = {.path = path, .path_len = strlen(path)};
    atomic_init(&cfg.stop, false);
    int n = snprintf(cfg.reply, sizeof(cfg.reply),
                     "HTTP/1.1 200 OK\r\nContent-Length: %zu\r\nContent-Type: text/plain\r\n\r\n%s",
                     strlen(body), body);
    if (n <= 0 || (size_t)n >= sizeof(cfg.reply))
        return -1;
    cfg.size = (size_t)n;
    struct sockaddr_in addr = {.sin_family = AF_INET,
                               .sin_port = htons((uint16_t)port),
                               .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    cfg.listener = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (cfg.listener < 0)
        return -1;
    int one = 1;
    setsockopt(cfg.listener, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    pthread_t peer;
    if (!bind(cfg.listener, (struct sockaddr *)&addr, sizeof(addr)) && !listen(cfg.listener, 32) &&
        !pthread_create(&peer, NULL, fx_worker, &cfg)) {
        fx_worker(&cfg);
        pthread_join(peer, NULL);
    }
    close(cfg.listener);
    return -1;
}
#endif
