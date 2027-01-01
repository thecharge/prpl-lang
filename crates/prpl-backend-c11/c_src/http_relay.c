#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
// A callback can select a configured GET destination, never introduce one.
// The listener owns the immutable URL strings for the lifetime of every worker.
typedef struct {
    const char *url;
    int64_t revision;
    bool requested, rejected;
} prpl_relay;

static bool prpl_relay_select(prpl_relay *relay, prpl_val_t urls, prpl_val_t response) {
    if (urls.tag != PV_LIST || !urls.as.list || response.tag != PV_REC)
        return false;
    prpl_val_t index = pv_rec_get_field(response, "relay_index");
    if (index.tag == PV_NULL)
        return false;
    prpl_val_t revision = pv_rec_get_field(response, "route_revision");
    if (index.tag != PV_INT || index.as.i < 0 || index.as.i >= urls.as.list->len ||
        revision.tag != PV_INT || revision.as.i < 1)
        return true;
    prpl_val_t url = pv_at(urls.as.list, index.as.i);
    if (url.tag == PV_TEXT)
        relay->url = url.as.s;
    relay->revision = revision.as.i;
    relay->rejected = pv_truthy(pv_rec_get_field(response, "reload_rejected"));
    return true;
}

static void prpl_relay_pin(void *context) { ((prpl_relay *)context)->requested = true; }

static bool prpl_relay_target(const char *url, prpl_http_target *target, struct sockaddr_in *addr) {
    if (!url || !prpl_http_parse_url(url, target) || target->is_tls)
        return false;
    for (const unsigned char *p = (const unsigned char *)url; *p; ++p)
        if (*p <= 32 || *p > 126 || *p == '#')
            return false;
    memset(addr, 0, sizeof(*addr));
    addr->sin_family = AF_INET;
    if (inet_pton(AF_INET, target->host, &addr->sin_addr) != 1)
        return false;
    size_t port = 0;
    for (const char *p = target->port; *p; ++p) {
        if (*p < '0' || *p > '9' || (port = port * 10u + (size_t)(*p - '0')) > 65535)
            return false;
    }
    if (!port)
        return false;
    addr->sin_port = htons((uint16_t)port);
    return true;
}

static int prpl_relay_connect(const struct sockaddr_in *addr, int64_t timeout_ms) {
#ifdef SOCK_CLOEXEC
    int s = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
#else
    int s = socket(AF_INET, SOCK_STREAM, 0);
#endif
    if (s < 0)
        return -1;
#ifndef SOCK_CLOEXEC
    prpl_http_set_cloexec(s);
#endif
    int yes = 1;
    setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
    int64_t ms = timeout_ms > 0 ? timeout_ms : 2000;
    if (prpl_client_timeout(s, ms) &&
        prpl_connect_nonblock(s, (const struct sockaddr *)addr, sizeof(*addr), (int)ms))
        return s;
    close(s);
    return -1;
}

static bool prpl_relay_wait(int fd, int64_t deadline) {
    int64_t left = deadline - pv_monotonic_now_ns();
    if (left <= 0)
        return false;
    int ms = (int)((left + 999999) / 1000000);
#if PRPL_ASYNC_FIBERS && defined(__linux__)
    return prpl_async_wait_fd(fd, EPOLLOUT, ms) > 0;
#else
    struct pollfd output = {.fd = fd, .events = POLLOUT};
    return poll(&output, 1, ms) > 0;
#endif
}

static bool prpl_relay_write(int fd, const char *data, size_t size) {
    int64_t deadline = pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
    int flags = MSG_DONTWAIT;
#ifdef MSG_NOSIGNAL
    flags |= MSG_NOSIGNAL;
#endif
    while (size) {
        ssize_t sent = send(fd, data, size, flags);
        if (sent > 0) {
            data += sent;
            size -= (size_t)sent;
            continue;
        }
        if (!sent || (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR))
            return false;
        if (!prpl_relay_wait(fd, deadline))
            return false;
    }
    return true;
}

static bool prpl_relay_binary(const char *value, const char *last) {
    while (last > value && (last[-1] == ' ' || last[-1] == '\t'))
        --last;
    return last - value == 24 && !strncasecmp(value, "application/octet-stream", 24);
}

// Require one length and one binary content type. Do not copy upstream headers.
static bool prpl_relay_headers(const char *data, size_t size) {
    if (!prpl_client_status(data, size) || memcmp(data + 9, "200", 3))
        return false;
    const char *line = strstr(data, "\r\n");
    bool binary = false;
    while (line && (line += 2) < data + size - 2) {
        const char *end = strstr(line, "\r\n");
        if (!end)
            return false;
        const char *colon = memchr(line, ':', (size_t)(end - line));
        if (!prpl_http_header_line_ok(line, colon, end))
            return false;
        if (!strncasecmp(line, "transfer-encoding:", 18) ||
            !strncasecmp(line, "content-encoding:", 17))
            return false;
        if (!strncasecmp(line, "content-type:", 13)) {
            const char *value = prpl_http_value(colon + 1, end);
            if (binary || !prpl_relay_binary(value, end))
                return false;
            binary = true;
        }
        line = end;
    }
    return binary;
}

typedef struct {
    char window[PRPL_HTTP_HEAD + 1u];
    size_t start, pending, length;
} prpl_relay_buffer;

static bool prpl_relay_begin(int fd, const prpl_http_target *target, prpl_relay_buffer *buffer) {
    char *bytes = buffer->window;
    int count = snprintf(bytes, PRPL_HTTP_HEAD,
                         "GET %s HTTP/1.1\r\nHost: %s:%s\r\nConnection: close\r\n\r\n",
                         target->path, target->host, target->port);
    if (count < 1 || (size_t)count >= PRPL_HTTP_HEAD || !prpl_relay_write(fd, bytes, (size_t)count))
        return false;
    int64_t deadline = pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
    size_t used = 0;
    while (used < PRPL_HTTP_HEAD) {
        ssize_t n = prpl_http_body_recv(fd, bytes + used, PRPL_HTTP_HEAD - used, deadline);
        if (n <= 0)
            return false;
        size_t scan = used > 3 ? used - 3 : 0;
        used += (size_t)n;
        bytes[used] = 0;
        const char *end = strstr(bytes + scan, "\r\n\r\n");
        if (!end)
            continue;
        size_t head = (size_t)(end - bytes) + 4u;
        if (memchr(bytes, 0, head) || !prpl_relay_headers(bytes, head))
            return false;
        int64_t length = prpl_find_content_length(bytes, head);
        if (length < 0 || (uint64_t)length > SIZE_MAX || used - head > (uint64_t)length)
            return false;
        buffer->start = head;
        buffer->pending = used - head;
        buffer->length = (size_t)length;
        return true;
    }
    return false;
}

static void prpl_relay_copy(int fd, int client, const prpl_relay *relay,
                            prpl_relay_buffer *buffer) {
    PRPL_UNINIT_IO_BUF char response[256];
    int n = snprintf(response, sizeof(response),
                     PRPL_HTTP_RELAY_HEADER "%" PRId64
                                            "\r\nX-Route-Reload: %s\r\nContent-Length: %zu\r\n\r\n",
                     relay->revision, relay->rejected ? "rejected" : "current", buffer->length);
    if (n < 1 || (size_t)n >= sizeof(response) || !prpl_relay_write(client, response, (size_t)n))
        return;
    if (!prpl_relay_write(client, buffer->window + buffer->start, buffer->pending))
        return;
    size_t remaining = buffer->length - buffer->pending;
    while (remaining) {
        size_t cap = remaining < PRPL_HTTP_HEAD ? remaining : PRPL_HTTP_HEAD;
        int64_t deadline = pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
        ssize_t got = prpl_http_body_recv(fd, buffer->window, cap, deadline);
        if (got <= 0 || !prpl_relay_write(client, buffer->window, (size_t)got))
            return;
        remaining -= (size_t)got;
    }
}

// Once a downstream header has been sent, terminate a short response by closing the socket.
static void prpl_relay_send(int client, const prpl_relay *relay) {
    PRPL_UNINIT_IO_BUF prpl_http_target target;
    struct sockaddr_in addr;
    int fd = prpl_relay_target(relay->url, &target, &addr) ? prpl_relay_connect(&addr, 2000) : -1;
    PRPL_UNINIT_IO_BUF prpl_relay_buffer buffer;
    buffer.start = buffer.pending = buffer.length = 0;
    if (fd >= 0 && prpl_relay_begin(fd, &target, &buffer))
        prpl_relay_copy(fd, client, relay, &buffer);
    else
        prpl_relay_write(client, PRPL_HTTP_RELAY_ERROR, strlen(PRPL_HTTP_RELAY_ERROR));
    if (fd >= 0)
        close(fd);
}
#endif
