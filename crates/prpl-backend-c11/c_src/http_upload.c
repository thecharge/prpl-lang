#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
// Accept one file part. Never use a peer's filename to choose a local path.
static int prpl_upload_boundary(const char *headers, char *out) {
    const char *line = strstr(headers, "\r\n") + 2;
    bool seen = false;
    while (*line != '\r') {
        const char *end = strstr(line, "\r\n");
        if (!end)
            return 400;
        if (!strncasecmp(line, "content-type:", 13)) {
            if (seen)
                return 400;
            seen = true;
            const char *value = prpl_http_value(line + 13, end);
            size_t prefix = strlen(PRPL_UPLOAD_MEDIA);
            if (!strncasecmp(value, PRPL_UPLOAD_MEDIA, prefix)) {
                value += prefix;
                size_t len = (size_t)(end - value);
                if (!len || len > PRPL_UPLOAD_BOUNDARY)
                    return 400;
                memcpy(out, value, len);
                out[len] = 0;
                if (strspn(out, PRPL_UPLOAD_CHARS) != len)
                    return 400;
            }
        }
        line = end + 2;
    }
    return 0;
}

static bool prpl_upload_part(char *head, const char *boundary) {
    char *end = strstr(head, "\r\n");
    if (!end || strncmp(head, "--", 2))
        return false;
    *end = 0;
    if (strcmp(head + 2, boundary))
        return false;
    const char *line = end + 2;
    size_t prefix = strlen(PRPL_UPLOAD_PART);
    if (strncasecmp(line, PRPL_UPLOAD_PART, prefix))
        return false;
    const char *field = line + prefix;
    size_t len = strspn(field, PRPL_UPLOAD_CHARS);
    if (!len || len > PRPL_UPLOAD_BOUNDARY || strncmp(field + len, "\"; filename=\"", 13))
        return false;
    end = strstr(line, "\r\n");
    if (!end || end[-1] != '"')
        return false;
    line = end + 2;
    if (!strncasecmp(line, "content-type:", 13))
        line = strstr(line, "\r\n") + 2;
    return !strcmp(line, "\r\n");
}

static bool prpl_upload_read(int fd, prpl_http_input *in, char *out, size_t count) {
    size_t buffered = in->size - in->header - in->consumed;
    size_t take = buffered < count ? buffered : count;
    memcpy(out, in->bytes + in->header + in->consumed, take);
    in->consumed += take;
    return prpl_http_consume(fd, out + take, count - take, in->deadline);
}

// A storage error can precede the last client write. Consume only this admitted body.
// Bound both time and space, even if the peer stalls after sending the part headers.
static int prpl_upload_failed(int fd, const prpl_http_input *in, size_t remaining) {
    size_t buffered = in->size - in->header - in->consumed;
    remaining = remaining > buffered ? remaining - buffered : 0;
    char chunk[8192];
    while (remaining) {
        size_t n = remaining < sizeof(chunk) ? remaining : sizeof(chunk);
        ssize_t got = prpl_http_body_recv(fd, chunk, n, in->deadline);
        if (got <= 0)
            break;
        remaining -= (size_t)got;
    }
    return 500;
}

static int prpl_upload_copy(int fd, prpl_http_input *in, int file, size_t count,
                            const char *boundary) {
    char chunk[8192];
    char trailer[PRPL_UPLOAD_BOUNDARY + 9];
    size_t tail = (size_t)snprintf(trailer, sizeof(trailer), "\r\n--%s--\r\n", boundary);
    if (count < tail)
        return 400;
    count -= tail;
    while (count) {
        size_t n = count < sizeof(chunk) ? count : sizeof(chunk);
        if (!prpl_upload_read(fd, in, chunk, n))
            return 400;
        size_t at = 0;
        while (at < n) {
            ssize_t wrote = write(file, chunk + at, n - at);
            if (wrote < 0 && errno == EINTR)
                continue;
            if (wrote <= 0)
                return prpl_upload_failed(fd, in, count - n + tail);
            at += (size_t)wrote;
        }
        count -= n;
    }
    return prpl_upload_read(fd, in, chunk, tail) && !memcmp(chunk, trailer, tail) ? 0 : 400;
}

static int prpl_upload_receive(int fd, prpl_http_input *in, const char *root,
                               const char *boundary) {
    char head[PRPL_HTTP_HEAD + 1u];
    size_t n = 0;
    while (n < in->body && n < PRPL_HTTP_HEAD) {
        if (!prpl_upload_read(fd, in, head + n, 1) || !head[n])
            return 400;
        n++;
        if (n >= 4 && !memcmp(head + n - 4, "\r\n\r\n", 4))
            break;
    }
    head[n] = 0;
    if (n < 4 || memcmp(head + n - 4, "\r\n\r\n", 4) || !prpl_upload_part(head, boundary))
        return 400;
    char path[sizeof(in->upload)];
    int len = snprintf(path, sizeof(path), "%s/" PRPL_UPLOAD_PREFIX "XXXXXX", root);
    if (len <= 0 || (size_t)len >= sizeof(path))
        return prpl_upload_failed(fd, in, in->body - n);
    int file = mkstemp(path);
    if (file < 0)
        return prpl_upload_failed(fd, in, in->body - n);
    memcpy(in->upload, path, (size_t)len + 1);
    int status = prpl_upload_copy(fd, in, file, in->body - n, boundary);
    if (close(file))
        return 500;
    return status;
}
#endif
