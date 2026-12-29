/* Async-first std/net (TCP, UDP, DNS) runtime wired into prpl_async_wait_fd. */

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/un.h>
#ifndef EPOLLIN
#define EPOLLIN POLLIN
#endif
#ifndef EPOLLOUT
#define EPOLLOUT POLLOUT
#endif

#define PRPL_NET_SLOTS 128

typedef struct {
    int fd;
    int kind; /* 0=free, 1=tcp_listen, 2=tcp_conn, 3=udp, 4=unix_listen, 5=unix_conn, 6=tls_conn */
    void *tls_ssl;
    void *tls_ctx;
} prpl_net_slot;

static prpl_net_slot g_prpl_net_slots[PRPL_NET_SLOTS];

static int prpl_net_alloc_slot(int fd, int kind) {
    for (int i = 1; i < PRPL_NET_SLOTS; ++i) {
        if (g_prpl_net_slots[i].kind == 0) {
            g_prpl_net_slots[i].fd = fd;
            g_prpl_net_slots[i].kind = kind;
            g_prpl_net_slots[i].tls_ssl = NULL;
            g_prpl_net_slots[i].tls_ctx = NULL;
            return i;
        }
    }
    close(fd);
    return -1;
}

static int prpl_net_get_fd(int64_t handle, int expected_kind) {
    if (handle <= 0 || handle >= PRPL_NET_SLOTS)
        return -1;
    prpl_net_slot *s = &g_prpl_net_slots[handle];
    if (expected_kind != 0 && s->kind != expected_kind)
        return -1;
    return s->kind != 0 ? s->fd : -1;
}

static bool prpl_net_is_stream_kind(int kind) { return kind == 2 || kind == 5 || kind == 6; }

static void prpl_net_close_slot(int64_t handle) {
    if (handle <= 0 || handle >= PRPL_NET_SLOTS)
        return;
    prpl_net_slot *s = &g_prpl_net_slots[handle];
    if (s->kind != 0) {
#if defined(PRPL_ENABLE_HTTP) && (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__))
        if (s->tls_ssl && g_prpl_tls.ok) {
            g_prpl_tls.ssl_shutdown(s->tls_ssl);
            g_prpl_tls.ssl_free(s->tls_ssl);
        }
        if (s->tls_ctx && g_prpl_tls.ok)
            g_prpl_tls.ctx_free(s->tls_ctx);
#endif
        s->tls_ssl = NULL;
        s->tls_ctx = NULL;
        close(s->fd);
        s->fd = -1;
        s->kind = 0;
    }
}

static bool prpl_net_split_addr(const char *addr, char *host, size_t hcap, char *port,
                                size_t pcap) {
    if (!addr || !addr[0])
        return false;
    if (addr[0] == '[') {
        const char *close_b = strchr(addr + 1, ']');
        if (!close_b || close_b[1] != ':')
            return false;
        size_t hl = (size_t)(close_b - (addr + 1));
        if (!hl || hl >= hcap)
            return false;
        memcpy(host, addr + 1, hl);
        host[hl] = '\0';
        size_t pl = strlen(close_b + 2);
        if (!pl || pl >= pcap)
            return false;
        memcpy(port, close_b + 2, pl + 1u);
        return true;
    }
    const char *colon = strrchr(addr, ':');
    if (!colon || colon == addr || !colon[1])
        return false;
    size_t hl = (size_t)(colon - addr);
    if (hl >= hcap)
        return false;
    memcpy(host, addr, hl);
    host[hl] = '\0';
    size_t pl = strlen(colon + 1);
    if (pl >= pcap)
        return false;
    memcpy(port, colon + 1, pl + 1u);
    return true;
}

static int prpl_net_wait_io(int fd, uint32_t events, int64_t timeout_ms) {
#if PRPL_ASYNC_FIBERS
    return prpl_async_wait_fd(fd, events, timeout_ms);
#else
    struct pollfd pfd = {.fd = fd, .events = (short)((events & EPOLLOUT) ? POLLOUT : POLLIN)};
    return poll(&pfd, 1, (int)(timeout_ms > 0 ? timeout_ms : 5000)) > 0 ? 1 : 0;
#endif
}

static void prpl_net_set_nonblock(int fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags >= 0)
        (void)fcntl(fd, F_SETFL, flags | O_NONBLOCK);
}

static prpl_val_t prpl_net_err(const char *msg) { return pv_err("NetError", msg); }

static prpl_val_t prpl_net_tcp_listen(const char *addr) {
    char host[256], port[32];
    if (!prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port)))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (s < 0)
            continue;
        int yes = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
        if (bind(s, it->ai_addr, it->ai_addrlen) == 0 && listen(s, 128) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_net_set_nonblock(fd);
    int slot = prpl_net_alloc_slot(fd, 1);
    return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_net_tcp_accept(int64_t handle) {
    int lfd = prpl_net_get_fd(handle, 1);
    if (lfd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    for (;;) {
        int cfd = accept(lfd, NULL, NULL);
        if (cfd >= 0) {
            prpl_net_set_nonblock(cfd);
            int yes = 1;
            setsockopt(cfd, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
            int slot = prpl_net_alloc_slot(cfd, 2);
            return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        }
        if (errno == EINTR)
            continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            if (!prpl_net_wait_io(lfd, EPOLLIN, 5000))
                return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
            continue;
        }
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
}

static prpl_val_t prpl_net_tcp_connect(const char *addr, int64_t timeout_ms) {
    char host[256], port[32];
    if (!prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port)))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int64_t ms = timeout_ms > 0 ? timeout_ms : 5000;
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (s < 0)
            continue;
        prpl_net_set_nonblock(s);
        int rc = connect(s, it->ai_addr, it->ai_addrlen);
        bool ok = (rc == 0);
        if (rc < 0 && errno == EINPROGRESS && prpl_net_wait_io(s, EPOLLOUT, ms)) {
            int err = 0;
            socklen_t elen = sizeof(err);
            ok = getsockopt(s, SOL_SOCKET, SO_ERROR, &err, &elen) == 0 && err == 0;
        }
        if (ok) {
            int yes = 1;
            setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int slot = prpl_net_alloc_slot(fd, 2);
    return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_net_slot *prpl_net_get_stream_slot(int64_t handle) {
    if (handle <= 0 || handle >= PRPL_NET_SLOTS)
        return NULL;
    prpl_net_slot *s = &g_prpl_net_slots[handle];
    return prpl_net_is_stream_kind(s->kind) ? s : NULL;
}

static ssize_t prpl_net_fd_recv(int fd, uint8_t *buf, size_t cap) {
    for (;;) {
        ssize_t n = recv(fd, buf, cap, 0);
        if (n >= 0)
            return n;
        if (errno == EINTR)
            continue;
        if ((errno == EAGAIN || errno == EWOULDBLOCK) && prpl_net_wait_io(fd, EPOLLIN, 5000))
            continue;
        return -1;
    }
}

static ssize_t prpl_net_stream_read_raw(int64_t handle, uint8_t *buf, size_t cap) {
    prpl_net_slot *s = prpl_net_get_stream_slot(handle);
    if (!s)
        return -1;
#if defined(PRPL_ENABLE_HTTP) && (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__))
    if (s->kind == 6 && s->tls_ssl && g_prpl_tls.ok) {
        int n = g_prpl_tls.ssl_read(s->tls_ssl, buf, (int)(cap > 65536u ? 65536u : cap));
        return n >= 0 ? (ssize_t)n : -1;
    }
#endif
    return prpl_net_fd_recv(s->fd, buf, cap);
}

static bool prpl_net_stream_read_exact(int64_t handle, uint8_t *buf, size_t len) {
    size_t got = 0u;
    while (got < len) {
        ssize_t n = prpl_net_stream_read_raw(handle, buf + got, len - got);
        if (n <= 0)
            return false;
        got += (size_t)n;
    }
    return true;
}

static ssize_t prpl_net_fd_send(int fd, const uint8_t *data, size_t len) {
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    for (;;) {
        ssize_t n = send(fd, data, len, flags);
        if (n >= 0)
            return n;
        if (errno == EINTR)
            continue;
        if ((errno == EAGAIN || errno == EWOULDBLOCK) && prpl_net_wait_io(fd, EPOLLOUT, 5000))
            continue;
        return -1;
    }
}

static ssize_t prpl_net_stream_write_raw(int64_t handle, const uint8_t *data, size_t len) {
    prpl_net_slot *s = prpl_net_get_stream_slot(handle);
    if (!s)
        return -1;
    if (!len)
        return 0;
#if defined(PRPL_ENABLE_HTTP) && (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__))
    if (s->kind == 6 && s->tls_ssl && g_prpl_tls.ok) {
        int n = g_prpl_tls.ssl_write(s->tls_ssl, data, (int)(len > 65536u ? 65536u : len));
        return n >= 0 ? (ssize_t)n : -1;
    }
#endif
    return prpl_net_fd_send(s->fd, data, len);
}

static bool prpl_net_stream_write_all(int64_t handle, const uint8_t *data, size_t len) {
    size_t sent = 0u;
    while (sent < len) {
        ssize_t n = prpl_net_stream_write_raw(handle, data + sent, len - sent);
        if (n <= 0)
            return false;
        sent += (size_t)n;
    }
    return true;
}

static prpl_val_t prpl_net_tcp_read(int64_t handle, int64_t max_bytes) {
    size_t cap = (max_bytes > 0 && max_bytes <= 4194304) ? (size_t)max_bytes : 65536u;
    char *buf = (char *)malloc(cap + 1u);
    if (!buf)
        return prpl_net_err(PRPL_MSG_OUT_OF_MEMORY);
    ssize_t n = prpl_net_stream_read_raw(handle, (uint8_t *)buf, cap);
    if (n < 0) {
        free(buf);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    buf[n] = '\0';
    prpl_val_t out = pv_text_n(prpl_rt_strdup(buf), (size_t)n);
    free(buf);
    return out;
}

static prpl_val_t prpl_net_tcp_write(int64_t handle, const char *data) {
    ssize_t n = prpl_net_stream_write_raw(handle, (const uint8_t *)data, strlen(data));
    return n >= 0 ? pv_int((int64_t)n) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_net_tcp_set_nodelay(int64_t handle, bool enabled) {
    int fd = prpl_net_get_fd(handle, 2);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int val = enabled ? 1 : 0;
    return setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &val, sizeof(val)) == 0
               ? pv_null()
               : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_net_unix_listen(const char *path) {
    if (!path || !path[0] || strlen(path) >= sizeof(((struct sockaddr_un *)0)->sun_path))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    snprintf(addr.sun_path, sizeof(addr.sun_path), "%s", path);
    if (bind(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0 || listen(fd, 64) != 0) {
        close(fd);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    prpl_net_set_nonblock(fd);
    int slot = prpl_net_alloc_slot(fd, 4);
    return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_net_unix_accept(int64_t handle) {
    int lfd = prpl_net_get_fd(handle, 4);
    if (lfd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    for (;;) {
        int cfd = accept(lfd, NULL, NULL);
        if (cfd >= 0) {
            prpl_net_set_nonblock(cfd);
            int slot = prpl_net_alloc_slot(cfd, 5);
            return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
        }
        if (errno == EINTR)
            continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            if (!prpl_net_wait_io(lfd, EPOLLIN, 5000))
                return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
            continue;
        }
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
}

static prpl_val_t prpl_net_unix_connect(const char *path) {
    if (!path || !path[0] || strlen(path) >= sizeof(((struct sockaddr_un *)0)->sun_path))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    snprintf(addr.sun_path, sizeof(addr.sun_path), "%s", path);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        close(fd);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    prpl_net_set_nonblock(fd);
    int slot = prpl_net_alloc_slot(fd, 5);
    return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

#if defined(PRPL_ENABLE_HTTP) && (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__))
static int prpl_net_dial_host_port(const char *host, const char *port) {
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return -1;
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (s < 0)
            continue;
        if (connect(s, it->ai_addr, it->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

static prpl_val_t prpl_net_tls_handshake(int fd, const char *sni, const char *ca_path) {
    void *ctx = g_prpl_tls.ctx_new(g_prpl_tls.client_method());
    if (!ctx) {
        close(fd);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    if (ca_path && ca_path[0])
        g_prpl_tls.ctx_load_verify(ctx, ca_path, NULL);
    else
        g_prpl_tls.ctx_default_paths(ctx);
    g_prpl_tls.ctx_set_verify(ctx, 1, NULL);
    void *ssl = g_prpl_tls.ssl_new(ctx);
    if (!ssl) {
        g_prpl_tls.ctx_free(ctx);
        close(fd);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    g_prpl_tls.ssl_set_fd(ssl, fd);
    g_prpl_tls.ssl_ctrl(ssl, 55, 0, (void *)sni);
    if (g_prpl_tls.ssl_set1_host)
        g_prpl_tls.ssl_set1_host(ssl, sni);
    if (g_prpl_tls.ssl_connect(ssl) != 1) {
        g_prpl_tls.ssl_free(ssl);
        g_prpl_tls.ctx_free(ctx);
        close(fd);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    int slot = prpl_net_alloc_slot(fd, 6);
    if (slot <= 0) {
        g_prpl_tls.ssl_free(ssl);
        g_prpl_tls.ctx_free(ctx);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    g_prpl_net_slots[slot].tls_ssl = ssl;
    g_prpl_net_slots[slot].tls_ctx = ctx;
    return pv_int(slot);
}
#endif

static prpl_val_t prpl_net_tls_connect(const char *addr, const char *host_arg,
                                       const char *ca_path) {
#if defined(PRPL_ENABLE_HTTP) && (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__))
    char host[256], port[32];
    if (!prpl_tls_init() || !prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port)))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int fd = prpl_net_dial_host_port(host, port);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    const char *sni = (host_arg && host_arg[0]) ? host_arg : host;
    return prpl_net_tls_handshake(fd, sni, ca_path);
#else
    (void)addr;
    (void)host_arg;
    (void)ca_path;
    return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
#endif
}

static prpl_val_t prpl_net_udp_bind(const char *addr) {
    char host[256], port[32];
    if (!prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port)))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_DGRAM;
    hints.ai_flags = AI_PASSIVE;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        int s = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (s < 0)
            continue;
        if (bind(s, it->ai_addr, it->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_net_set_nonblock(fd);
    int slot = prpl_net_alloc_slot(fd, 3);
    return slot > 0 ? pv_int(slot) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_net_udp_send_to(int64_t handle, const char *addr, const char *data) {
    int fd = prpl_net_get_fd(handle, 3);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    char host[256], port[32];
    if (!prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port)))
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_DGRAM;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    ssize_t n = sendto(fd, data, strlen(data), 0, res->ai_addr, res->ai_addrlen);
    freeaddrinfo(res);
    return n >= 0 ? pv_int((int64_t)n) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static void prpl_net_format_sockaddr(const struct sockaddr_storage *ss, char *out, size_t cap) {
    char ip[INET6_ADDRSTRLEN] = "";
    unsigned short port = 0;
    if (ss->ss_family == AF_INET) {
        const struct sockaddr_in *a = (const struct sockaddr_in *)ss;
        inet_ntop(AF_INET, &a->sin_addr, ip, sizeof(ip));
        port = ntohs(a->sin_port);
        snprintf(out, cap, "%s:%u", ip, (unsigned)port);
    } else if (ss->ss_family == AF_INET6) {
        const struct sockaddr_in6 *a = (const struct sockaddr_in6 *)ss;
        inet_ntop(AF_INET6, &a->sin6_addr, ip, sizeof(ip));
        port = ntohs(a->sin6_port);
        snprintf(out, cap, "[%s]:%u", ip, (unsigned)port);
    } else {
        out[0] = '\0';
    }
}

static prpl_val_t prpl_net_udp_recv_from(int64_t handle, int64_t max_bytes) {
    int fd = prpl_net_get_fd(handle, 3);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t cap = (max_bytes > 0 && max_bytes <= 65536) ? (size_t)max_bytes : 65536u;
    char *buf = (char *)malloc(cap + 1u);
    if (!buf)
        return prpl_net_err(PRPL_MSG_OUT_OF_MEMORY);
    struct sockaddr_storage peer;
    socklen_t plen = sizeof(peer);
    for (;;) {
        ssize_t n = recvfrom(fd, buf, cap, 0, (struct sockaddr *)&peer, &plen);
        if (n >= 0) {
            buf[n] = '\0';
            char addr_buf[128];
            prpl_net_format_sockaddr(&peer, addr_buf, sizeof(addr_buf));
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, "data", pv_text(prpl_rt_strdup(buf)));
            pv_rec_set_mut(rec.as.rec, "addr", pv_text(prpl_rt_strdup(addr_buf)));
            free(buf);
            return rec;
        }
        if (errno == EINTR)
            continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            if (!prpl_net_wait_io(fd, EPOLLIN, 5000)) {
                free(buf);
                return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
            }
            continue;
        }
        free(buf);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
}

static prpl_val_t prpl_net_dns_lookup(const char *host) {
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, NULL, &hints, &res) != 0 || !res)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    prpl_val_t list = pv_list_new();
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        char ip[INET6_ADDRSTRLEN] = "";
        if (it->ai_family == AF_INET)
            inet_ntop(AF_INET, &((struct sockaddr_in *)it->ai_addr)->sin_addr, ip, sizeof(ip));
        else if (it->ai_family == AF_INET6)
            inet_ntop(AF_INET6, &((struct sockaddr_in6 *)it->ai_addr)->sin6_addr, ip, sizeof(ip));
        if (!ip[0])
            continue;
        bool dup = false;
        for (int64_t i = 0; i < list.as.list->len; ++i) {
            if (!strcmp(pv_to_str(pv_at(list.as.list, i)), ip)) {
                dup = true;
                break;
            }
        }
        if (!dup)
            pv_list_push_mut(list.as.list, pv_text(prpl_rt_strdup(ip)));
    }
    freeaddrinfo(res);
    return list;
}

static prpl_val_t prpl_net_local_addr(int64_t handle) {
    int fd = prpl_net_get_fd(handle, 0);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    struct sockaddr_storage ss;
    socklen_t slen = sizeof(ss);
    if (getsockname(fd, (struct sockaddr *)&ss, &slen) != 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    char out[128];
    prpl_net_format_sockaddr(&ss, out, sizeof(out));
    return pv_text(prpl_rt_strdup(out));
}

static prpl_val_t pv_std_net_unix_tls(const char *method, int64_t h, int argc,
                                      const prpl_val_t *argv, bool *handled) {
    *handled = true;
    if (!strcmp(method, "unix_listen") && argc >= 1)
        return prpl_net_unix_listen(pv_to_str(argv[0]));
    if (!strcmp(method, "unix_accept") && argc >= 1)
        return prpl_net_unix_accept(h);
    if (!strcmp(method, "unix_connect") && argc >= 1)
        return prpl_net_unix_connect(pv_to_str(argv[0]));
    if (!strcmp(method, "tls_connect") && argc >= 1)
        return prpl_net_tls_connect(pv_to_str(argv[0]), argc >= 2 ? pv_to_str(argv[1]) : "",
                                    argc >= 3 ? pv_to_str(argv[2]) : "");
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_net_tcp_io(const char *method, int64_t h, int argc, const prpl_val_t *argv,
                                    bool *handled) {
    *handled = true;
    if (!strcmp(method, "tcp_read") && argc >= 1)
        return prpl_net_tcp_read(h, (argc >= 2 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536);
    if (!strcmp(method, "tcp_write") && argc >= 2)
        return prpl_net_tcp_write(h, pv_to_str(argv[1]));
    if (!strcmp(method, "tcp_set_nodelay") && argc >= 2)
        return prpl_net_tcp_set_nodelay(h, argv[1].tag == PV_BOOL && argv[1].as.b);
    return pv_std_net_unix_tls(method, h, argc, argv, handled);
}

static prpl_val_t pv_std_net_tcp(const char *method, int64_t h, int argc, const prpl_val_t *argv,
                                 bool *handled) {
    *handled = true;
    if (!strcmp(method, "tcp_listen") && argc >= 1)
        return prpl_net_tcp_listen(pv_to_str(argv[0]));
    if (!strcmp(method, "tcp_accept") && argc >= 1)
        return prpl_net_tcp_accept(h);
    if (!strcmp(method, "tcp_connect") && argc >= 1)
        return prpl_net_tcp_connect(pv_to_str(argv[0]),
                                    (argc >= 2 && argv[1].tag == PV_INT) ? argv[1].as.i : 5000);
    return pv_std_net_tcp_io(method, h, argc, argv, handled);
}

static prpl_val_t pv_std_net_udp(const char *method, int64_t h, int argc, const prpl_val_t *argv,
                                 bool *handled) {
    *handled = true;
    if (!strcmp(method, "udp_bind") && argc >= 1)
        return prpl_net_udp_bind(pv_to_str(argv[0]));
    if (!strcmp(method, "udp_send_to") && argc >= 3)
        return prpl_net_udp_send_to(h, pv_to_str(argv[1]), pv_to_str(argv[2]));
    if (!strcmp(method, "udp_recv_from") && argc >= 1)
        return prpl_net_udp_recv_from(h,
                                      (argc >= 2 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536);
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_net(const char *method, int argc, const prpl_val_t *argv) {
    int64_t h = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    bool handled = false;
    prpl_val_t tcp = pv_std_net_tcp(method, h, argc, argv, &handled);
    if (handled)
        return tcp;
    prpl_val_t udp = pv_std_net_udp(method, h, argc, argv, &handled);
    if (handled)
        return udp;
    if (!strcmp(method, "tcp_close") || !strcmp(method, "udp_close")) {
        prpl_net_close_slot(h);
        return pv_null();
    }
    if (!strcmp(method, "dns_lookup") && argc >= 1)
        return prpl_net_dns_lookup(pv_to_str(argv[0]));
    if (!strcmp(method, "local_addr") && argc >= 1)
        return prpl_net_local_addr(h);
    return prpl_net_err(PRPL_MSG_UNSUPPORTED_HTTP_METHOD);
}

static int prpl_net_hex_nib(char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F')
        return 10 + (c - 'A');
    return -1;
}

static prpl_val_t prpl_net_to_hex(const uint8_t *data, size_t len) {
    static const char hx[] = "0123456789abcdef";
    char *out = (char *)prpl_rt_alloc(len * 2u + 1u);
    for (size_t i = 0u; i < len; i++) {
        out[2u * i] = hx[data[i] >> 4u];
        out[2u * i + 1u] = hx[data[i] & 0x0fu];
    }
    out[len * 2u] = '\0';
    return pv_text_n(out, len * 2u);
}

static bool prpl_net_hex_decode(const char *hex, uint8_t **out, size_t *out_len) {
    size_t hlen = hex ? strlen(hex) : 0u;
    if ((hlen & 1u) != 0u)
        return false;
    size_t n = hlen / 2u;
    uint8_t *buf = (uint8_t *)malloc(n > 0u ? n : 1u);
    if (!buf)
        return false;
    for (size_t i = 0u; i < n; i++) {
        int hi = prpl_net_hex_nib(hex[2u * i]);
        int lo = prpl_net_hex_nib(hex[2u * i + 1u]);
        if (hi < 0 || lo < 0) {
            free(buf);
            return false;
        }
        buf[i] = (uint8_t)((hi << 4) | lo);
    }
    *out = buf;
    *out_len = n;
    return true;
}

static prpl_val_t prpl_proto_tcp_send_hex(int64_t conn, const char *hex) {
    uint8_t *raw = NULL;
    size_t rlen = 0u;
    if (!prpl_net_hex_decode(hex, &raw, &rlen))
        return prpl_net_err(PRPL_MSG_INVALID_CRYPTO_LEN);
    bool ok = prpl_net_stream_write_all(conn, raw, rlen);
    free(raw);
    return ok ? pv_int((int64_t)rlen) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_proto_tcp_recv_hex(int64_t conn, int64_t max_bytes) {
    size_t cap = (max_bytes > 0 && max_bytes <= 1048576) ? (size_t)max_bytes : 65536u;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (!buf)
        return prpl_net_err(PRPL_MSG_OUT_OF_MEMORY);
    ssize_t n = prpl_net_stream_read_raw(conn, buf, cap);
    if (n < 0) {
        free(buf);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    prpl_val_t out = prpl_net_to_hex(buf, (size_t)n);
    free(buf);
    return out;
}

static prpl_val_t prpl_proto_grpc_send_frame(int64_t conn, const char *payload_hex, bool comp) {
    uint8_t *pay = NULL;
    size_t plen = 0u;
    if (!prpl_net_hex_decode(payload_hex, &pay, &plen))
        return prpl_net_err(PRPL_MSG_INVALID_CRYPTO_LEN);
    uint8_t hdr[5] = {comp ? 1u : 0u, (uint8_t)((plen >> 24) & 0xffu),
                      (uint8_t)((plen >> 16) & 0xffu), (uint8_t)((plen >> 8) & 0xffu),
                      (uint8_t)(plen & 0xffu)};
    bool ok = prpl_net_stream_write_all(conn, hdr, 5u) &&
              (plen == 0u || prpl_net_stream_write_all(conn, pay, plen));
    free(pay);
    return ok ? pv_int((int64_t)(5u + plen)) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_proto_grpc_recv_frame(int64_t conn) {
    uint8_t hdr[5];
    if (!prpl_net_stream_read_exact(conn, hdr, 5u) || hdr[0] > 1u)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    uint32_t plen = ((uint32_t)hdr[1] << 24) | ((uint32_t)hdr[2] << 16) | ((uint32_t)hdr[3] << 8) |
                    (uint32_t)hdr[4];
    if (plen > 4u * 1024u * 1024u)
        return prpl_net_err(PRPL_MSG_HTTP_INVALID_LIMITS);
    uint8_t *pay = (uint8_t *)malloc(plen > 0u ? plen : 1u);
    if (!pay)
        return prpl_net_err(PRPL_MSG_OUT_OF_MEMORY);
    if (plen > 0u && !prpl_net_stream_read_exact(conn, pay, plen)) {
        free(pay);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "compressed", pv_bool(hdr[0] == 1u));
    pv_rec_set_mut(rec.as.rec, "length", pv_int((int64_t)plen));
    pv_rec_set_mut(rec.as.rec, "payload_hex", prpl_net_to_hex(pay, plen));
    free(pay);
    return rec;
}

static prpl_val_t prpl_proto_udp_send_hex(int64_t sock, const char *addr, const char *hex) {
    int fd = prpl_net_get_fd(sock, 3);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    uint8_t *raw = NULL;
    size_t rlen = 0u;
    if (!prpl_net_hex_decode(hex, &raw, &rlen))
        return prpl_net_err(PRPL_MSG_INVALID_CRYPTO_LEN);
    char host[256], port[32];
    if (!prpl_net_split_addr(addr, host, sizeof(host), port, sizeof(port))) {
        free(raw);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_DGRAM;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res) {
        free(raw);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
    ssize_t n = sendto(fd, raw, rlen, 0, res->ai_addr, res->ai_addrlen);
    freeaddrinfo(res);
    free(raw);
    return n >= 0 ? pv_int((int64_t)n) : prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}

static prpl_val_t prpl_proto_udp_recv_hex(int64_t sock, int64_t max_bytes, const char *field_name) {
    int fd = prpl_net_get_fd(sock, 3);
    if (fd < 0)
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    size_t cap = (max_bytes > 0 && max_bytes <= 65536) ? (size_t)max_bytes : 65536u;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (!buf)
        return prpl_net_err(PRPL_MSG_OUT_OF_MEMORY);
    struct sockaddr_storage peer;
    for (;;) {
        socklen_t plen = sizeof(peer);
        ssize_t n = recvfrom(fd, buf, cap, 0, (struct sockaddr *)&peer, &plen);
        if (n >= 0) {
            char addr_buf[128];
            prpl_net_format_sockaddr(&peer, addr_buf, sizeof(addr_buf));
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, field_name, prpl_net_to_hex(buf, (size_t)n));
            pv_rec_set_mut(rec.as.rec, "addr", pv_text(prpl_rt_strdup(addr_buf)));
            free(buf);
            return rec;
        }
        if (errno == EINTR)
            continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            if (!prpl_net_wait_io(fd, EPOLLIN, 5000)) {
                free(buf);
                return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
            }
            continue;
        }
        free(buf);
        return prpl_net_err(PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
    }
}
#else
static prpl_val_t pv_std_net(const char *method, int argc, const prpl_val_t *argv) {
    (void)method;
    (void)argc;
    (void)argv;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_tcp_send_hex(int64_t conn, const char *hex) {
    (void)conn;
    (void)hex;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_tcp_recv_hex(int64_t conn, int64_t max_bytes) {
    (void)conn;
    (void)max_bytes;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_grpc_send_frame(int64_t conn, const char *payload_hex, bool comp) {
    (void)conn;
    (void)payload_hex;
    (void)comp;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_grpc_recv_frame(int64_t conn) {
    (void)conn;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_udp_send_hex(int64_t sock, const char *addr, const char *hex) {
    (void)sock;
    (void)addr;
    (void)hex;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
static prpl_val_t prpl_proto_udp_recv_hex(int64_t sock, int64_t max_bytes, const char *field_name) {
    (void)sock;
    (void)max_bytes;
    (void)field_name;
    return pv_err("NetError", PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
}
#endif
