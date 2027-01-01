typedef struct {
    const char *record, *field, *type;
    size_t ordinal;
} prpl_wire_field;
typedef struct {
    const char *root;
    const prpl_wire_field *fields;
    size_t count;
} prpl_wire_schema;

// HTTP/1.1 uses unambiguous length framing. Never dispatch a truncated body.
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    size_t body, chunk, notice_ms;
    bool json, resp;
    prpl_wire_schema schema;
    prpl_val_t reads, startup, maintenance, targets, worker, inputs, consumer, relays;
    const char *api_key, *downloads, *uploads;
} prpl_http_limits;

typedef struct {
    char *bytes;
    size_t size, offset, limit;
    bool failed, keep;
} prpl_http_tail;

typedef struct {
    prpl_http_tail tail;
    char bytes[PRPL_HTTP_HEAD + 1u];
    size_t header, body, size, scan, extra, consumed;
    int64_t deadline;
    char upload[PRPL_HTTP_TARGET + 1u];
    prpl_trace_context trace;
    bool reuse, has_ctype;
} prpl_http_input;

static bool prpl_http_size(prpl_val_t options, const char *name, size_t *dest) {
    prpl_val_t value = pv_rec_get_field(options, name);
    if (value.tag == PV_NULL)
        return true;
    if (value.tag != PV_INT)
        return false;
    if (value.as.i <= 0)
        return false;
    int64_t n = pv_parse_mem_bytes(value);
    if (n <= 0 || (uint64_t)n > SIZE_MAX - 1u)
        return false;
    *dest = (size_t)n;
    return true;
}

static bool prpl_http_key_option(prpl_http_limits *limits, prpl_val_t key) {
    if (key.tag == PV_NULL)
        return true;
    if (key.tag != PV_TEXT || !key.as.s || !*key.as.s)
        return false;
    for (const unsigned char *p = (const unsigned char *)key.as.s; *p; ++p)
        if (*p < 33 || *p > 126)
            return false;
    limits->api_key = key.as.s;
    return true;
}

static bool prpl_http_directory(prpl_val_t options, const char *name, const char **path) {
    prpl_val_t root = pv_rec_get_field(options, name);
    if (root.tag != PV_NULL && root.tag != PV_TEXT)
        return false;
    *path = root.tag == PV_TEXT && root.as.s[0] ? root.as.s : NULL;
    return true;
}

static bool prpl_http_jobs(prpl_http_limits *limits, prpl_val_t options) {
    limits->startup = pv_rec_get_field(options, "startup");
    if (limits->startup.tag != PV_NULL && limits->startup.tag != PV_FN)
        return false;
    limits->maintenance = pv_rec_get_field(options, "maintenance");
    limits->targets = pv_rec_get_field(options, "maintenance_targets");
    limits->worker = pv_rec_get_field(options, "maintenance_worker");
    limits->inputs = pv_rec_get_field(options, "maintenance_inputs");
    limits->consumer = pv_rec_get_field(options, "maintenance_consumer");
    if (limits->inputs.tag != PV_NULL || limits->consumer.tag != PV_NULL) {
        if (limits->inputs.tag != PV_FN || limits->consumer.tag != PV_FN ||
            limits->targets.tag != PV_FN)
            return false;
    }
    if (limits->targets.tag == PV_NULL && limits->worker.tag == PV_NULL)
        return limits->maintenance.tag == PV_NULL || limits->maintenance.tag == PV_FN;
    return limits->maintenance.tag == PV_FN && limits->targets.tag == PV_FN &&
           limits->worker.tag == PV_FN;
}

static bool prpl_http_protocol(prpl_http_limits *limits, prpl_val_t options) {
    prpl_val_t proto = pv_rec_get_field(options, "protocol");
    if (proto.tag == PV_NULL)
        return true;
    if (proto.tag != PV_TEXT || !proto.as.s || strcmp(proto.as.s, "resp") != 0)
        return false;
    limits->resp = true;
    return true;
}

static bool prpl_http_notice(prpl_http_limits *limits, prpl_val_t notice) {
    if (notice.tag == PV_NULL)
        return true;
    if (notice.tag != PV_INT || notice.as.i < 0 || notice.as.i > 1000)
        return false;
    limits->notice_ms = (size_t)notice.as.i;
    return true;
}

static bool prpl_http_list_option(prpl_val_t options, const char *name, prpl_val_t *result) {
    *result = pv_rec_get_field(options, name);
    return result->tag == PV_NULL || result->tag == PV_LIST;
}

static bool prpl_http_options(prpl_http_limits *limits, prpl_val_t options) {
    if (options.tag != PV_REC)
        return false;
    prpl_val_t json = pv_rec_get_field(options, "stream_json");
    if (json.tag != PV_BOOL && json.tag != PV_NULL)
        return false;
    if (!prpl_http_key_option(limits, pv_rec_get_field(options, "api_key")))
        return false;
    if (!prpl_http_directory(options, "download_dir", &limits->downloads) ||
        !prpl_http_directory(options, "upload_dir", &limits->uploads))
        return false;
    if (!prpl_http_jobs(limits, options) || !prpl_http_protocol(limits, options))
        return false;
    if (!prpl_http_list_option(options, "read_routes", &limits->reads) ||
        !prpl_http_list_option(options, "relay_urls", &limits->relays))
        return false;
    limits->json = json.tag == PV_BOOL && json.as.b;
    return prpl_http_notice(limits, pv_rec_get_field(options, "drain_notice_ms")) &&
           prpl_http_size(options, "max_body_bytes", &limits->body) &&
           prpl_http_size(options, "stream_chunk_bytes", &limits->chunk) &&
           limits->chunk <= PRPL_STREAM_CHUNK;
}

static size_t prpl_http_remaining(void) {
    uint64_t remaining = prpl_credit ? (uint64_t)atomic_load(prpl_credit) : SIZE_MAX;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    if (prpl_credit && prpl_reserve > 0 && remaining <= SIZE_MAX - (uint64_t)prpl_reserve)
        remaining += (uint64_t)prpl_reserve;
#endif
    if (g_prpl_global_budget >= 0) {
        uint64_t global = g_prpl_global_budget > g_prpl_live_bytes
                              ? (uint64_t)(g_prpl_global_budget - g_prpl_live_bytes)
                              : 0;
        if (global < remaining)
            remaining = global;
    }
    for (prpl_mem_budget_t *frame = g_prpl_mem; frame; frame = frame->prev) {
        uint64_t available =
            frame->used < frame->limit ? (uint64_t)(frame->limit - frame->used) : 0;
        if (available < remaining)
            remaining = available;
    }
    return (size_t)remaining;
}

static int prpl_http_length(const char *p, const char *end, size_t *length) {
    while (p < end && (*p == ' ' || *p == '\t'))
        ++p;
    if (p == end || *p < '0' || *p > '9')
        return 400;
    while (p < end && *p >= '0' && *p <= '9') {
        size_t digit = (size_t)(*p++ - '0');
        if (*length > (SIZE_MAX - digit) / 10u)
            return 413;
        *length = *length * 10u + digit;
    }
    while (p < end && (*p == ' ' || *p == '\t'))
        ++p;
    return p == end ? 0 : 400;
}

static bool prpl_http_is_tchar(unsigned char c) {
    static const uint8_t k_tchar[128] = {
        ['!'] = 1, ['#'] = 1, ['$'] = 1, ['%'] = 1, ['&'] = 1, ['\''] = 1, ['*'] = 1, ['+'] = 1,
        ['-'] = 1, ['.'] = 1, ['0'] = 1, ['1'] = 1, ['2'] = 1, ['3'] = 1,  ['4'] = 1, ['5'] = 1,
        ['6'] = 1, ['7'] = 1, ['8'] = 1, ['9'] = 1, ['A'] = 1, ['B'] = 1,  ['C'] = 1, ['D'] = 1,
        ['E'] = 1, ['F'] = 1, ['G'] = 1, ['H'] = 1, ['I'] = 1, ['J'] = 1,  ['K'] = 1, ['L'] = 1,
        ['M'] = 1, ['N'] = 1, ['O'] = 1, ['P'] = 1, ['Q'] = 1, ['R'] = 1,  ['S'] = 1, ['T'] = 1,
        ['U'] = 1, ['V'] = 1, ['W'] = 1, ['X'] = 1, ['Y'] = 1, ['Z'] = 1,  ['^'] = 1, ['_'] = 1,
        ['`'] = 1, ['a'] = 1, ['b'] = 1, ['c'] = 1, ['d'] = 1, ['e'] = 1,  ['f'] = 1, ['g'] = 1,
        ['h'] = 1, ['i'] = 1, ['j'] = 1, ['k'] = 1, ['l'] = 1, ['m'] = 1,  ['n'] = 1, ['o'] = 1,
        ['p'] = 1, ['q'] = 1, ['r'] = 1, ['s'] = 1, ['t'] = 1, ['u'] = 1,  ['v'] = 1, ['w'] = 1,
        ['x'] = 1, ['y'] = 1, ['z'] = 1, ['|'] = 1, ['~'] = 1,
    };
    return c < 128u && k_tchar[c] != 0u;
}

static bool prpl_http_key(const char *p, const char *colon) {
    if (!colon || colon == p)
        return false;
    for (const char *k = p; k < colon; k++)
        if (!prpl_http_is_tchar((unsigned char)*k))
            return false;
    return true;
}

static bool prpl_http_start(const char *begin, const char *end) {
    const char *space = memchr(begin, ' ', (size_t)(end - begin));
    if (!space || space == begin || (size_t)(space - begin) > PRPL_HTTP_METHOD)
        return false;
    for (const char *m = begin; m < space; ++m)
        if (!prpl_http_is_tchar((unsigned char)*m))
            return false;
    const char *target = space + 1;
    const char *version = memchr(target, ' ', (size_t)(end - target));
    if (!version || version == target || (size_t)(version - target) > PRPL_HTTP_TARGET)
        return false;
    for (const char *p = target; p < version; ++p)
        if (*p < 33 || (unsigned char)*p > 126u)
            return false;
    return end - version == 9 &&
           (!memcmp(version, " HTTP/1.0", 9) || !memcmp(version, " HTTP/1.1", 9));
}

static bool prpl_http_close(const char *p, const char *end) {
    while (p < end) {
        while (p < end && (*p == ' ' || *p == '\t' || *p == ','))
            ++p;
        const char *start = p;
        while (p < end && *p != ',' && *p != ' ' && *p != '\t')
            ++p;
        if (p - start == 5 && !strncasecmp(start, "close", 5))
            return true;
    }
    return false;
}

// Only inspect already validated framing. Never pass the credential into a callback.
static bool prpl_http_secret(const char *begin, const char *end, const char *key) {
    while (begin < end && (*begin == ' ' || *begin == '\t'))
        ++begin;
    while (end > begin && (end[-1] == ' ' || end[-1] == '\t'))
        --end;
    size_t n = strlen(key);
    if ((size_t)(end - begin) != n)
        return false;
    volatile unsigned diff = 0;
    for (size_t i = 0; i < n; ++i)
        diff |= (unsigned char)begin[i] ^ (unsigned char)key[i];
    return diff == 0;
}

static bool prpl_http_authorized(char *head, const char *sep, const char *key) {
    if (!key)
        return true;
    char *line = strstr(head, "\r\n");
    bool found = false;
    while (line < sep) {
        char *p = line + 2;
        line = strstr(p, "\r\n");
        if (line - p < 8 || strncasecmp(p, "api-key:", 8))
            continue;
        bool valid = prpl_http_secret(p + 8, line, key);
        prpl_volatile_zero_rt(p, (size_t)(line - p));
        memset(p, ' ', (size_t)(line - p));
        if (found || !valid)
            return false;
        found = true;
    }
    return found;
}

static bool prpl_http_header_val_ok(const char *start, const char *end) {
    for (const char *p = start; p < end; ++p) {
        unsigned char c = (unsigned char)*p;
        if (c == '\r' || c == '\n' || (c < 0x20u && c != '\t') || c == 0x7Fu)
            return false;
    }
    return true;
}

static bool prpl_http_header_line_ok(const char *p, const char *colon, const char *line) {
    if (!prpl_http_key(p, colon))
        return false;
    return prpl_http_header_val_ok(colon + 1, line);
}

static prpl_trace_context prpl_http_parent(const char *value, const char *end) {
    while (value < end && (*value == ' ' || *value == '\t'))
        ++value;
    while (value < end && (end[-1] == ' ' || end[-1] == '\t'))
        --end;
    if (end - value != 55)
        return (prpl_trace_context){0};
    char field[56] = {0};
    memcpy(field, value, 55);
    return prpl_otel_parse_parent(field);
}

static void prpl_http_read_parent(prpl_http_input *in, const char *p, const char *colon,
                                  const char *line, bool *parent) {
    if (g_prpl_otel_mode && colon - p == 11 && !strncasecmp(p, "traceparent", 11)) {
        in->trace = *parent ? (prpl_trace_context){0} : prpl_http_parent(colon + 1, line);
        *parent = true;
    }
}

#define PRPL_MAX_HTTP_HEADERS 100u

static uint32_t prpl_http_singleton_bit(const char *p, size_t n) {
    if (n < 4u || n > 19u || n == 9u || n == 10u || n == 11u || n == 15u || n == 18u)
        return 0u;
    static const struct {
        const char *name;
        uint8_t len;
    } k_singletons[] = {
        {"host", 4},
        {"content-length", 14},
        {"transfer-encoding", 17},
        {"content-type", 12},
        {"authorization", 13},
        {"proxy-authorization", 19},
        {"expect", 6},
        {"max-forwards", 12},
        {"range", 5},
        {"if-modified-since", 17},
        {"if-unmodified-since", 19},
        {"if-range", 8},
        {"origin", 6},
        {"content-location", 16},
        {"content-range", 13},
        {"referer", 7},
        {"location", 8},
        {"cookie", 6},
    };
    for (size_t i = 0u; i < sizeof(k_singletons) / sizeof(k_singletons[0]); ++i) {
        if (k_singletons[i].len == n && !strncasecmp(p, k_singletons[i].name, n))
            return 1u << i;
    }
    return 0u;
}

typedef struct {
    uint32_t mask;
    bool parent;
} prpl_http_seen;

static int prpl_http_field(prpl_http_input *in, const char *p, const char *line,
                           prpl_http_seen *seen) {
    const char *colon = memchr(p, ':', (size_t)(line - p));
    if (!prpl_http_header_line_ok(p, colon, line))
        return 400;
    size_t n = (size_t)(colon - p);
    uint32_t bit = prpl_http_singleton_bit(p, n);
    if (bit) {
        if (seen->mask & bit)
            return 400;
        seen->mask |= bit;
    }
    if (bit == 1u) {
        if (!prpl_http_host(colon + 1, line))
            return 400;
    } else if (bit == 2u) {
        return prpl_http_length(colon + 1, line, &in->body);
    } else if (bit == 4u) {
        return 400;
    } else if (n == 10 && !strncasecmp(p, "connection", 10) && prpl_http_close(colon + 1, line)) {
        in->reuse = false;
    } else {
        prpl_http_read_parent(in, p, colon, line, &seen->parent);
    }
    return 0;
}

static int prpl_http_frame(prpl_http_input *in, const char *sep) {
    const char *line = memchr(in->bytes, '\r', (size_t)(sep - in->bytes) + 1u);
    if (!line || line[1] != '\n' || !prpl_http_start(in->bytes, line))
        return 400;
    const bool require_host = line[-1] == '1';
    in->reuse = require_host;
    prpl_http_seen seen = {0};
    in->trace = (prpl_trace_context){0};
    size_t count = 0u;
    while (line < sep) {
        if (++count > PRPL_MAX_HTTP_HEADERS)
            return 400;
        const char *p = line + 2;
        line = memchr(p, '\r', (size_t)(sep - p) + 1u);
        if (!line || line[1] != '\n')
            return 400;
        int error = prpl_http_field(in, p, line, &seen);
        if (error)
            return error;
    }
    in->has_ctype = (seen.mask & 8u) != 0u;
    return require_host && !(seen.mask & 1u) ? 400 : 0;
}

// A signal before the first byte leaves the frame and socket position unchanged.
static ssize_t prpl_http_recv(int fd, void *bytes, size_t count, int flags) {
    ssize_t got;
    do {
        got = recv(fd, bytes, count, flags);
    } while (got < 0 && errno == EINTR);
    return got;
}

#include <poll.h>

// Keep one absolute deadline across all windows, including short reads and interrupts.
static ssize_t prpl_http_body_recv(int fd, void *bytes, size_t count, int64_t deadline) {
    for (;;) {
        int64_t left = deadline - pv_monotonic_now_ns();
        if (left <= 0)
            return -1;
        ssize_t got = recv(fd, bytes, count, MSG_DONTWAIT);
        if (got >= 0)
            return got;
        if (errno == EINTR)
            continue;
        if (errno != EAGAIN && errno != EWOULDBLOCK)
            return -1;
        int ms = (int)((left + 999999) / 1000000);
#if PRPL_ASYNC_FIBERS && defined(__linux__)
        if (!prpl_async_wait_fd(fd, EPOLLIN, ms))
            return -1;
#else
        struct pollfd input = {.fd = fd, .events = POLLIN};
        if (poll(&input, 1, ms) < 0 && errno != EINTR)
            return -1;
#endif
    }
}

static bool prpl_http_consume(int fd, char *bytes, size_t count, int64_t deadline) {
    while (count) {
        ssize_t got = prpl_http_body_recv(fd, bytes, count, deadline);
        if (got <= 0)
            return false;
        bytes += got;
        count -= (size_t)got;
    }
    return true;
}

static int prpl_http_validate_head(prpl_http_input *in, const char *sep,
                                   const prpl_http_limits *limits) {
    in->header = (size_t)(sep - in->bytes) + 4u;
    if (memchr(in->bytes, 0, in->header))
        return 400;
    int error = prpl_http_frame(in, sep);
    if (error)
        return error;
    if (!prpl_http_authorized(in->bytes, sep, limits->api_key))
        return 401;
    return in->body && (in->body > limits->body || in->body > prpl_http_remaining()) ? 413 : 0;
}

// Consume one buffer at a time. Never expose a successor's bytes to a body decoder.
static int prpl_http_buffered(prpl_http_input *in, const prpl_http_limits *limits) {
    if (!in->header) {
        in->bytes[in->size] = 0;
        char *sep = strstr(in->bytes + in->scan, "\r\n\r\n");
        if (!sep) {
            if (memchr(in->bytes + in->scan, 0, in->size - in->scan))
                return 400;
            in->scan = in->size > 3u ? in->size - 3u : 0;
            return in->size == PRPL_HTTP_HEAD ? 413 : -2;
        }
        int status = prpl_http_validate_head(in, sep, limits);
        if (status)
            return status;
        // The last LF belongs to the empty line. Preserve the final field terminator.
        in->bytes[in->header - 1] = 0;
    }
    size_t available = in->size - in->header;
    if (available < in->body)
        return in->body <= PRPL_HTTP_HEAD - in->header ? -2 : 0;
    in->extra = available - in->body;
    in->size -= in->extra;
    return 0;
}

static int prpl_http_head_step(int fd, prpl_http_input *in, const prpl_http_limits *limits) {
    for (;;) {
        if (in->deadline && pv_monotonic_now_ns() >= in->deadline)
            return 408;
        if (in->size) {
            int status = prpl_http_buffered(in, limits);
            if (status != -2)
                return status;
        }
        ssize_t got =
            prpl_http_recv(fd, in->bytes + in->size, PRPL_HTTP_HEAD - in->size, MSG_DONTWAIT);
        if (got < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
            if (in->size && !in->deadline)
                in->deadline = pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
            return -2;
        }
        if (got <= 0)
            return in->size ? 400 : -1;
        in->size += (size_t)got;
    }
}

// A close with unread data can reset the connection before the error reaches the peer.
static void prpl_http_discard(int fd, prpl_http_input *in) {
    shutdown(fd, SHUT_WR);
    size_t left = PRPL_STREAM_CHUNK;
    while (left) {
        size_t want = left < PRPL_HTTP_HEAD ? left : PRPL_HTTP_HEAD;
        ssize_t got = prpl_http_recv(fd, in->bytes, want, MSG_DONTWAIT);
        if (got <= 0)
            break;
        left -= (size_t)got;
    }
}
#endif
