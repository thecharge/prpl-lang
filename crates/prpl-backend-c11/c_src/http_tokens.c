// Parse a length-delimited document from a sliding socket window.
// Only the current scalar crosses window boundaries. Reuse the scalar JSON decoder.
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
typedef struct {
    int fd, error;
    int64_t deadline;
    uint64_t read_ns;
    prpl_wire_schema schema;
    const unsigned char *data;
    unsigned char *window;
    char *token;
    size_t at, end, unread, chunk, token_cap, budget;
} prpl_json_stream;

static int http_peek(prpl_json_stream *s) {
    if (s->at == s->end && s->unread) {
        size_t want = s->unread < s->chunk ? s->unread : s->chunk;
        bool measure = g_prpl_otel_mode != PRPL_OTEL_RT_OFF;
        int64_t start = measure ? pv_monotonic_now_ns() : 0;
        ssize_t got = prpl_http_body_recv(s->fd, s->window, want, s->deadline);
        if (measure)
            s->read_ns += (uint64_t)(pv_monotonic_now_ns() - start);
        if (got <= 0) {
            s->error = 400;
            return -1;
        }
        s->data = s->window;
        s->at = 0;
        s->end = (size_t)got;
        s->unread -= s->end;
    }
    return s->at == s->end ? -1 : s->data[s->at];
}

static bool http_space(int c) { return c == ' ' || c == '\n' || c == '\r' || c == '\t'; }

static bool http_token_end(int c) { return http_space(c) || c == ',' || c == ']' || c == '}'; }

static int http_next(prpl_json_stream *s) {
    int c;
    while (http_space(c = http_peek(s)))
        ++s->at;
    return c;
}

static bool http_reserve(prpl_json_stream *s, size_t needed) {
    if (needed > s->budget) {
        s->error = 413;
        return false;
    }
    s->budget -= needed;
    return true;
}

static bool http_utf8_range(unsigned c, unsigned next) {
    if ((c == 224u && next < 160u) || (c == 237u && next > 159u))
        return false;
    if ((c == 240u && next < 144u) || (c == 244u && next > 143u))
        return false;
    return true;
}

static bool http_utf8(const unsigned char *p, size_t n) {
    for (size_t i = 0; i < n;) {
        unsigned c = p[i++];
        if (c < 128u)
            continue;
        if (c < 194u || c > 244u)
            return false;
        size_t count = c < 224u ? 1u : c < 240u ? 2u : 3u;
        if (count > n - i)
            return false;
        if (!http_utf8_range(c, p[i]))
            return false;
        while (count--)
            if ((p[i++] & 192u) != 128u)
                return false;
    }
    return true;
}

static size_t http_token(prpl_json_stream *s) {
    bool quoted = http_peek(s) == '"', escaped = false;
    size_t n = 0;
    for (;;) {
        int c = http_peek(s);
        if (c < 0 || (!quoted && http_token_end(c)))
            break;
        if (c == 0)
            return false;
        if (n == s->token_cap) {
            s->error = 413;
            return false;
        }
        s->token[n++] = (char)c;
        ++s->at;
        if (quoted && n > 1u && !escaped && c == '"')
            break;
        escaped = !escaped && c == '\\';
    }
    s->token[n] = 0;
    return n;
}
static bool http_window_decimal(prpl_json_stream *s, double *value);

static bool http_scalar(prpl_json_stream *s, prpl_val_t *out) {
    double number;
    if (http_window_decimal(s, &number)) {
        *out = pv_float(number);
        return true;
    }
    size_t n = http_token(s);
    bool quoted = n && s->token[0] == '"';
    if (!n || !http_utf8((const unsigned char *)s->token, n))
        return false;
    if (quoted && !http_reserve(s, n * 8u + 128u))
        return false;
    const char *cursor = s->token;
    *out = pv_json_parse_val_depth(&cursor, 0);
    return out->tag != PV_ERR && cursor == s->token + n;
}
