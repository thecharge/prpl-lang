typedef struct {
    const char *record, *field, *type;
} prpl_wire_field;
typedef struct {
    const char *root;
    const prpl_wire_field *fields;
    size_t count;
} prpl_wire_schema;

// HTTP/1.1 uses unambiguous length framing. Never dispatch a truncated body.
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    size_t body, chunk;
    bool json, resp;
    prpl_wire_schema schema;
    prpl_val_t reads, startup, maintenance, targets, worker, inputs, consumer;
    const char *api_key, *downloads, *uploads;
} prpl_http_limits;

typedef struct {
    char bytes[PRPL_HTTP_HEAD + 1u];
    size_t header, body, size;
    char upload[PRPL_HTTP_TARGET + 1u];
    bool reuse;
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
    limits->reads = pv_rec_get_field(options, "read_routes");
    if (limits->reads.tag != PV_NULL && limits->reads.tag != PV_LIST)
        return false;
    limits->json = json.tag == PV_BOOL && json.as.b;
    return prpl_http_size(options, "max_body_bytes", &limits->body) &&
           prpl_http_size(options, "stream_chunk_bytes", &limits->chunk) &&
           limits->chunk <= PRPL_STREAM_CHUNK;
}

static size_t prpl_http_remaining(void) {
    uint64_t remaining = prpl_credit ? (uint64_t)atomic_load(prpl_credit) : SIZE_MAX;
    if (g_prpl_global_budget >= 0)
        remaining = g_prpl_global_budget > g_prpl_live_bytes
                        ? (uint64_t)(g_prpl_global_budget - g_prpl_live_bytes)
                        : 0;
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

static bool prpl_http_key(const char *p, const char *colon) {
    if (!colon || colon == p)
        return false;
    for (const char *k = p; k < colon; k++)
        if ((unsigned char)*k <= 32u || *k == 127)
            return false;
    return true;
}

static bool prpl_http_start(const char *begin, const char *end) {
    const char *space = memchr(begin, ' ', (size_t)(end - begin));
    if (!space || space == begin || (size_t)(space - begin) > PRPL_HTTP_METHOD)
        return false;
    const char *target = space + 1;
    const char *version = memchr(target, ' ', (size_t)(end - target));
    if (!version || version == target || (size_t)(version - target) > PRPL_HTTP_TARGET)
        return false;
    for (const char *p = begin; p < version; ++p)
        if (p != space && (*p < 33 || (unsigned char)*p > 126u))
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

static int prpl_http_frame(prpl_http_input *in, const char *sep) {
    const char *line = strstr(in->bytes, "\r\n");
    if (!line || !prpl_http_start(in->bytes, line))
        return 400;
    in->reuse = line[-1] == '1';
    bool seen = false;
    while (line < sep) {
        const char *p = line + 2;
        line = strstr(p, "\r\n");
        if (!line)
            return 400;
        const char *colon = memchr(p, ':', (size_t)(line - p));
        if (!prpl_http_header_line_ok(p, colon, line))
            return 400;
        if (colon - p == 10 && !strncasecmp(p, "connection", 10) &&
            prpl_http_close(colon + 1, line))
            in->reuse = false;
        if (colon - p == 17 && !strncasecmp(p, "transfer-encoding", 17))
            return 400;
        if (colon - p == 14 && !strncasecmp(p, "content-length", 14)) {
            if (seen)
                return 400;
            seen = true;
            int error = prpl_http_length(colon + 1, line, &in->body);
            if (error)
                return error;
        }
    }
    return 0;
}

// A signal before the first byte leaves the frame and socket position unchanged.
static ssize_t prpl_http_recv(int fd, void *bytes, size_t count, int flags) {
    ssize_t got;
    do {
        got = recv(fd, bytes, count, flags);
    } while (got < 0 && errno == EINTR);
    return got;
}

// Peek only through the framing boundary. A pipelined successor remains on the socket.
static bool prpl_http_consume(int fd, char *bytes, size_t count) {
    while (count) {
        ssize_t got = prpl_http_recv(fd, bytes, count, 0);
        if (got <= 0)
            return false;
        bytes += got;
        count -= (size_t)got;
    }
    return true;
}

static int prpl_http_validate_head(prpl_http_input *in, const char *sep,
                                   const prpl_http_limits *limits) {
    in->header = in->size;
    in->bytes[in->header] = 0;
    if (memchr(in->bytes, 0, in->header))
        return 400;
    int error = prpl_http_frame(in, sep);
    if (error)
        return error;
    if (!prpl_http_authorized(in->bytes, sep, limits->api_key))
        return 401;
    return in->body > limits->body || in->body > prpl_http_remaining() ? 413 : 0;
}

static int prpl_http_head_step(int fd, prpl_http_input *in, const prpl_http_limits *limits) {
    while (in->size < PRPL_HTTP_HEAD) {
        char *tail = in->bytes + in->size;
        ssize_t got = prpl_http_recv(fd, tail, PRPL_HTTP_HEAD - in->size, MSG_PEEK | MSG_DONTWAIT);
        if (got < 0 && (errno == EAGAIN || errno == EWOULDBLOCK))
            return -2;
        if (got <= 0)
            return in->size ? 400 : -1;
        tail[got] = 0;
        char *sep = strstr(in->size > 3u ? tail - 3 : in->bytes, "\r\n\r\n");
        size_t take = sep ? (size_t)(sep + 4 - tail) : (size_t)got;
        if (!prpl_http_consume(fd, tail, take))
            return 400;
        in->size += take;
        if (sep)
            return prpl_http_validate_head(in, sep, limits);
    }
    return 413;
}

static int prpl_http_head(int fd, prpl_http_input *in, const prpl_http_limits *limits) {
    int64_t deadline_ns = pv_monotonic_now_ns() + INT64_C(5000000000);
    while (in->size < PRPL_HTTP_HEAD) {
        int64_t rem_ns = deadline_ns - pv_monotonic_now_ns();
        if (rem_ns <= 0)
            return 408;
        struct pollfd pfd = {.fd = fd, .events = POLLIN};
        int wait_ms = (int)(rem_ns / INT64_C(1000000));
        if (wait_ms < 1)
            wait_ms = 1;
        int pr = poll(&pfd, 1, wait_ms);
        if (pr == 0)
            return 408;
        if (pr < 0) {
            if (errno == EINTR)
                continue;
            return in->size ? 400 : -1;
        }
        char *tail = in->bytes + in->size;
        ssize_t got = prpl_http_recv(fd, tail, PRPL_HTTP_HEAD - in->size, MSG_PEEK);
        if (got <= 0)
            return in->size ? 400 : -1;
        tail[got] = 0;
        char *sep = strstr(in->size > 3u ? tail - 3 : in->bytes, "\r\n\r\n");
        size_t take = sep ? (size_t)(sep + 4 - tail) : (size_t)got;
        if (!prpl_http_consume(fd, tail, take))
            return 400;
        in->size += take;
        if (sep)
            return prpl_http_validate_head(in, sep, limits);
    }
    return 413;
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
