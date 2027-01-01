/* ===== Multi-Container Streaming TCP `@stage("name")` RPC & `@checkpoint` (`Tasks 16.4 & 16.5`)
 * ===== */
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_STAGE_REQ_MAGIC 0x50525343u /* "PRSC" */
#define PRPL_STAGE_RES_MAGIC 0x50525352u /* "PRSR" */
#define PRPL_STAGE_MAX_WIRE (8u * 1024u * 1024u)

typedef struct {
    uint32_t magic;
    uint32_t flags; /* 1 = single raw text arg, 2 = JSON array of args */
    uint64_t trace_hi;
    uint64_t trace_lo;
    uint64_t parent_span_id;
    uint64_t auth_tag;
    uint32_t payload_len;
    uint32_t reserved;
} prpl_stage_req_hdr_t;

typedef struct {
    uint32_t magic;
    uint32_t status; /* 0 = ok, 1 = error */
    uint32_t resp_len;
    uint32_t auth32;
} prpl_stage_res_hdr_t;

static uint64_t prpl_stage_auth_hash(const uint8_t *payload, size_t len, uint64_t trace_hi,
                                     uint64_t trace_lo) {
    const char *tok = getenv(PRPL_ENV_STAGE_TOKEN);
    const uint8_t *key = (const uint8_t *)(tok ? tok : "");
    size_t klen = tok ? strlen(tok) : 0u;
    size_t total = 16u + len;
    uint8_t stack_buf[272];
    uint8_t *msg = total <= sizeof(stack_buf) ? stack_buf : (uint8_t *)malloc(total);
    if (!msg)
        return 0u;
    memcpy(msg, &trace_hi, 8u);
    memcpy(msg + 8u, &trace_lo, 8u);
    if (len > 0u)
        memcpy(msg + 16u, payload, len);
    uint8_t mac[32];
    pv_hmac_sha256_raw(key, klen, msg, total, mac);
    if (msg != stack_buf)
        free(msg);
    uint64_t tag = 0u;
    memcpy(&tag, mac, sizeof(tag));
    return tag;
}

static bool prpl_sock_send_all(int fd, const void *buf, size_t len) {
    const uint8_t *p = (const uint8_t *)buf;
    size_t sent = 0;
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    while (sent < len) {
        ssize_t n = send(fd, p + sent, len - sent, flags);
        if (n < 0) {
            if (errno == EINTR)
                continue;
            return false;
        }
        if (n == 0)
            return false;
        sent += (size_t)n;
    }
    return true;
}

static bool prpl_sock_recv_all(int fd, void *buf, size_t len) {
    uint8_t *p = (uint8_t *)buf;
    size_t got = 0;
    while (got < len) {
        ssize_t n = recv(fd, p + got, len - got, 0);
        if (n < 0) {
            if (errno == EINTR)
                continue;
            return false;
        }
        if (n == 0)
            return false;
        got += (size_t)n;
    }
    return true;
}

static int prpl_stage_connect_addr(const char *host_port) {
    const char *colon = strrchr(host_port, ':');
    if (!colon || colon == host_port || !colon[1])
        return -1;
    char host[256];
    size_t hlen = (size_t)(colon - host_port);
    if (hlen >= sizeof(host))
        return -1;
    memcpy(host, host_port, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, colon + 1, &hints, &res) != 0 || !res)
        return -1;
    int fd = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0)
            continue;
        struct timeval tv;
        tv.tv_sec = 30;
        tv.tv_usec = 0;
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        int one = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        if (connect(s, ai->ai_addr, ai->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

static int g_prpl_stage_fd = -1;
static char g_prpl_stage_addr_cache[256] = {0};
static bool g_prpl_stage_atexit_set = false;

static void prpl_stage_client_close(void) {
    if (g_prpl_stage_fd >= 0) {
        close(g_prpl_stage_fd);
        g_prpl_stage_fd = -1;
        g_prpl_stage_addr_cache[0] = '\0';
    }
}

static prpl_val_t prpl_stage_make_node_err(const char *variant, const char *msg) {
    prpl_val_t arg = pv_text(msg);
    return pv_enum_new("NodeError", variant, 1, &arg);
}

static bool prpl_stage_client_connect(const char *addr) {
    if (g_prpl_stage_fd < 0 || strcmp(g_prpl_stage_addr_cache, addr) != 0) {
        prpl_stage_client_close();
        for (int attempt = 0; attempt < 20 && g_prpl_stage_fd < 0; ++attempt) {
            g_prpl_stage_fd = prpl_stage_connect_addr(addr);
            if (g_prpl_stage_fd < 0 && attempt + 1 < 20) {
                struct timespec ts = {0, 100000000L};
                nanosleep(&ts, NULL);
            }
        }
        if (g_prpl_stage_fd < 0)
            return false;
        snprintf(g_prpl_stage_addr_cache, sizeof(g_prpl_stage_addr_cache), "%s", addr);
        if (!g_prpl_stage_atexit_set) {
            g_prpl_stage_atexit_set = true;
            atexit(prpl_stage_client_close);
        }
    }
    return true;
}

static void prpl_stage_matches(prpl_otel_span_t *sp, prpl_val_t parsed) {
    if (parsed.tag == PV_REC && parsed.as.rec) {
        prpl_val_t mv = pv_rec_get_field(parsed, "matches");
        if (mv.tag == PV_INT)
            sp->matches = mv.as.i;
    }
}

static prpl_val_t prpl_stage_disconnected(const char *message) {
    prpl_stage_client_close();
    return prpl_stage_make_node_err("Disconnected", message);
}

static prpl_val_t prpl_stage_receive_result(prpl_otel_span_t *sp) {
    prpl_stage_res_hdr_t res;
    if (!prpl_sock_recv_all(g_prpl_stage_fd, &res, sizeof(res)) ||
        res.magic != PRPL_STAGE_RES_MAGIC || res.resp_len > PRPL_STAGE_MAX_WIRE)
        return prpl_stage_disconnected(PRPL_MSG_STAGE_RECV);
    char *buf = prpl_rt_alloc((size_t)res.resp_len + 1);
    if (!buf || !prpl_sock_recv_all(g_prpl_stage_fd, buf, res.resp_len))
        return prpl_stage_disconnected(PRPL_MSG_STAGE_BODY);
    buf[res.resp_len] = 0;
    if (res.status)
        return prpl_stage_make_node_err("Disconnected", buf);
    const char *json = buf;
    prpl_val_t value = pv_json_parse_val_depth(&json, 0);
    prpl_stage_matches(sp, value);
    return value;
}

static prpl_val_t prpl_stage_exchange(prpl_otel_span_t *sp, int argc, const prpl_val_t *argv) {
    prpl_arena_mark_t smark = prpl_arena_save();
    const uint8_t *payload = NULL;
    size_t plen = 0u;
    uint32_t flags = 2u;
    prpl_sbuf_t arg_sb = {NULL, 0, 0};
    if (argc == 1 && argv[0].tag == PV_TEXT && argv[0].as.s) {
        flags = 1u;
        payload = (const uint8_t *)argv[0].as.s;
        plen = strlen(argv[0].as.s);
    } else {
        prpl_val_t lst = pv_list_new();
        for (int i = 0; i < argc; ++i)
            pv_list_push_mut(lst.as.list, argv[i]);
        pv_json_fmt_into(&arg_sb, lst);
        payload = (const uint8_t *)(arg_sb.data ? arg_sb.data : "[]");
        plen = arg_sb.data ? arg_sb.len : 2u;
    }
    sp->bytes_in = (int64_t)plen;
    if (plen > PRPL_STAGE_MAX_WIRE) {
        prpl_arena_rewind(smark);
        return prpl_stage_make_node_err("Disconnected", PRPL_MSG_STAGE_PAYLOAD_LIMIT);
    }
    prpl_stage_req_hdr_t req;
    memset(&req, 0, sizeof(req));
    req.magic = PRPL_STAGE_REQ_MAGIC;
    req.flags = flags;
    prpl_trace_context trace = prpl_otel_context();
    req.trace_hi = trace.hi;
    req.trace_lo = trace.lo;
    req.parent_span_id = sp->active ? sp->span_id : trace.parent;
    req.auth_tag = prpl_stage_auth_hash(payload, plen, req.trace_hi, req.trace_lo);
    req.payload_len = (uint32_t)plen;
    bool sent = prpl_sock_send_all(g_prpl_stage_fd, &req, sizeof(req)) &&
                (plen == 0u || prpl_sock_send_all(g_prpl_stage_fd, payload, plen));
    prpl_arena_rewind(smark);
    if (!sent) {
        return prpl_stage_disconnected(PRPL_MSG_STAGE_SEND);
    }
    return prpl_stage_receive_result(sp);
}

static prpl_val_t prpl_stage_client_call(const char *stage_name, const char *addr, int argc,
                                         const prpl_val_t *argv) {
    if (!addr || !*addr)
        return prpl_stage_make_node_err("Disconnected", PRPL_MSG_STAGE_NO_ADDRESS);
    if (!prpl_stage_client_connect(addr))
        return prpl_stage_make_node_err("Disconnected", PRPL_MSG_STAGE_CONNECT);
    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.rpc", stage_name ? stage_name : "remote");
    prpl_otel_span_t sp = prpl_otel_span_enter(sp_name);
    prpl_val_t value = prpl_stage_exchange(&sp, argc, argv);
    prpl_otel_span_exit(&sp);
    return value;
}

static int prpl_stage_listen(const char *listen_addr) {
    const char *colon = strrchr(listen_addr, ':');
    if (!colon || !colon[1]) {
        fprintf(stderr, PRPL_MSG_INVALID_LISTEN_ADDRESS, listen_addr);
        return -3;
    }
    char host[256];
    size_t hlen = (size_t)(colon - listen_addr);
    if (hlen >= sizeof(host))
        return -3;
    memcpy(host, listen_addr, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    struct addrinfo *res = NULL;
    if (getaddrinfo(hlen > 0u ? host : NULL, colon + 1, &hints, &res) != 0 || !res) {
        fprintf(stderr, PRPL_MSG_UNRESOLVED_LISTEN_ADDRESS, listen_addr);
        return -3;
    }
    int srv = socket(res->ai_family, res->ai_socktype, res->ai_protocol);
    if (srv < 0) {
        freeaddrinfo(res);
        return -2;
    }
    int one = 1;
    setsockopt(srv, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (bind(srv, res->ai_addr, res->ai_addrlen) != 0 || listen(srv, 16) != 0) {
        close(srv);
        freeaddrinfo(res);
        fprintf(stderr, PRPL_MSG_LISTEN_BIND_FAILED, listen_addr);
        return -2;
    }
    freeaddrinfo(res);
    return srv;
}

typedef struct {
    char *data;
    size_t capacity;
} prpl_stage_buffer;

static bool prpl_stage_read_request(int cli, prpl_stage_req_hdr_t *req, prpl_stage_buffer *rx) {
    if (!prpl_sock_recv_all(cli, req, sizeof(*req)))
        return false;
    if (req->magic != PRPL_STAGE_REQ_MAGIC || req->payload_len > PRPL_STAGE_MAX_WIRE ||
        (req->flags != 1u && req->flags != 2u))
        return false;
    if ((size_t)req->payload_len + 1u > rx->capacity) {
        size_t ncap = (size_t)req->payload_len + 1u;
        char *nb = (char *)realloc(rx->data, ncap);
        if (!nb)
            return false;
        rx->data = nb;
        rx->capacity = ncap;
    }
    if (req->payload_len > 0u && !prpl_sock_recv_all(cli, rx->data, req->payload_len))
        return false;
    rx->data[req->payload_len] = '\0';

    return true;
}

static prpl_val_t prpl_stage_invoke(const prpl_stage_req_hdr_t *req, char *rx_buf,
                                    prpl_closure_fn_t handler) {
    prpl_val_t ret_val = pv_null();
    if (req->flags == 1u) {
        prpl_val_t arg0 = pv_text(rx_buf);
        ret_val = handler(NULL, 1, &arg0);
    } else {
        const char *jp = rx_buf;
        prpl_val_t args_v = pv_json_parse_val_depth(&jp, 0);
        if (args_v.tag == PV_LIST && args_v.as.list) {
            int n = (int)args_v.as.list->len;
            const prpl_val_t *items = n > 0 ? pv_list_items(args_v.as.list) : NULL;
            ret_val = handler(NULL, n, items);
        } else {
            ret_val = handler(NULL, 0, NULL);
        }
    }
    return ret_val;
}

static bool prpl_stage_reply(int cli, uint32_t status, const char *text, size_t length) {
    if (length > PRPL_STAGE_MAX_WIRE)
        return false;
    prpl_stage_res_hdr_t res = {PRPL_STAGE_RES_MAGIC, status, (uint32_t)length, 0};
    return prpl_sock_send_all(cli, &res, sizeof(res)) && prpl_sock_send_all(cli, text, length);
}

static bool prpl_stage_handle(int cli, const char *sp_name, prpl_closure_fn_t handler,
                              const prpl_stage_req_hdr_t req, char *rx_buf) {
    uint64_t tag =
        prpl_stage_auth_hash((const uint8_t *)rx_buf, req.payload_len, req.trace_hi, req.trace_lo);
    if (tag != req.auth_tag) {
        const char *message = PRPL_MSG_STAGE_UNAUTHORIZED;
        return prpl_stage_reply(cli, 1, message, strlen(message));
    }
    if (req.trace_hi != 0u || req.trace_lo != 0u) {
        g_prpl_otel_trace_hi = req.trace_hi;
        g_prpl_otel_trace_lo = req.trace_lo;
        g_prpl_otel_root_parent = req.parent_span_id;
    }
    prpl_otel_span_t wsp = prpl_otel_span_enter(sp_name);
    wsp.bytes_in = (int64_t)req.payload_len;
    prpl_val_t ret_val = prpl_stage_invoke(&req, rx_buf, handler);
    prpl_stage_matches(&wsp, ret_val);
    prpl_sbuf_t rsb = {NULL, 0, 0};
    pv_json_fmt_into(&rsb, ret_val);
    const char *rjson = rsb.data ? rsb.data : "null";
    size_t rlen = rsb.data ? rsb.len : 4u;
    prpl_otel_span_exit(&wsp);
    return prpl_stage_reply(cli, 0, rjson, rlen);
}

static int prpl_stage_serve_loop(const char *listen_addr, const char *stage_name,
                                 prpl_closure_fn_t handler) {
    int srv = prpl_stage_listen(listen_addr);
    if (srv < 0)
        return -srv;
    fprintf(stderr, PRPL_MSG_STAGE_LISTENING, stage_name, listen_addr);
    fflush(stderr);

    const char *once_env = getenv(PRPL_ENV_STAGE_ONCE);
    bool serve_once = (once_env && strcmp(once_env, "1") == 0);
    prpl_stage_buffer rx = {NULL, 0};
    int one = 1;

    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.exec", stage_name);

    for (;;) {
        int cli = accept(srv, NULL, NULL);
        if (cli < 0) {
            if (errno == EINTR)
                continue;
            break;
        }
        setsockopt(cli, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        struct timeval tv;
        tv.tv_sec = 30;
        tv.tv_usec = 0;
        setsockopt(cli, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(cli, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        prpl_arena_mark_t smark = prpl_arena_save();
        for (;;) {
            prpl_arena_rewind(smark);
            prpl_stage_req_hdr_t req;
            if (!prpl_stage_read_request(cli, &req, &rx) ||
                !prpl_stage_handle(cli, sp_name, handler, req, rx.data))
                break;
        }
        prpl_arena_rewind(smark);
        close(cli);
        if (rx.data && rx.capacity > 0u) {
            memset(rx.data, 0, rx.capacity);
        }
        if (rx.capacity > 65536u) {
            free(rx.data);
            rx.data = NULL;
            rx.capacity = 0u;
        }
        prpl_otel_rt_flush();
        if (serve_once)
            break;
    }
    free(rx.data);
    close(srv);
    prpl_otel_rt_flush();
    return 0;
}
#endif

static uint32_t prpl_ckpt_fnv1a(const uint8_t *buf, size_t len) {
    uint32_t h = 2166136261u;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint32_t)buf[i];
        h *= 16777619u;
    }
    return h;
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static void prpl_json_write_escaped_fp(FILE *fp, const char *s) {
    fputc('"', fp);
    for (const char *p = s ? s : ""; *p; ++p) {
        if (*p == '"' || *p == '\\') {
            fputc('\\', fp);
            fputc(*p, fp);
        } else if (*p == '\n') {
            fputs("\\n", fp);
        } else if (*p == '\r') {
            fputs("\\r", fp);
        } else if (*p == '\t') {
            fputs("\\t", fp);
        } else {
            fputc(*p, fp);
        }
    }
    fputc('"', fp);
}
#endif

static void prpl_checkpoint_emit_json(const char *fn_name, prpl_val_t state_val) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *out_path = getenv(PRPL_ENV_CHECKPOINT_OUT);
    if (!out_path || !out_path[0])
        return;
#if defined(__unix__) || defined(__APPLE__)
    if (prpl_checkpoint_sensitive(state_val, 0)) {
        prpl_fault(PRPL_MSG_CHECKPOINT_ERROR, PRPL_MSG_CHECKPOINT_UNSAFE, 0);
        return;
    }
    prpl_sbuf_t sb = {NULL, 0, 0};
    pv_json_fmt_into(&sb, state_val);
    const char *sjson = sb.data ? sb.data : "null";
    const char *prog_rel = getenv(PRPL_ENV_CHECKPOINT_PROGRAM);
    const char *parent_sha = getenv(PRPL_ENV_CHECKPOINT_SHA256);
    if (!parent_sha || strlen(parent_sha) != 64u) {
        parent_sha = PRPL_META_LOCK_SHA256;
    }
    uint32_t fn_id = prpl_ckpt_fnv1a((const uint8_t *)fn_name, strlen(fn_name)) & 0xFFFFu;
    uint32_t state_id = 1u;
    uint32_t epoch = 1u;
    uint32_t crc =
        prpl_ckpt_fnv1a((const uint8_t *)sjson, strlen(sjson)) ^ fn_id ^ state_id ^ epoch;
    prpl_checkpoint_file file;
    if (!prpl_checkpoint_open(&file, out_path)) {
        prpl_fault(PRPL_MSG_CHECKPOINT_ERROR, PRPL_MSG_CHECKPOINT_FAILED, 0);
        return;
    }
    FILE *fp = file.stream;
    fprintf(fp, "{\"fn_id\":%u,\"state_id\":%u,\"epoch\":%u,\"parent_sha256\":", fn_id, state_id,
            epoch);
    prpl_json_write_escaped_fp(fp, parent_sha);
    if (prog_rel && prog_rel[0]) {
        fputs(",\"program_path\":", fp);
        prpl_json_write_escaped_fp(fp, prog_rel);
    }
    fputs(",\"resume_fn\":", fp);
    prpl_json_write_escaped_fp(fp, fn_name);
    fprintf(fp, ",\"region_pages\":%s,\"state_json\":%s,\"checksum\":%u}\n", sjson, sjson, crc);
    if (!prpl_finish_atomic(&file, out_path, true))
        prpl_fault(PRPL_MSG_CHECKPOINT_ERROR, PRPL_MSG_CHECKPOINT_FAILED, 0);
#else
    (void)fn_name;
    (void)state_val;
    prpl_fault(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_CHECKPOINT_FAILED, 0);
#endif
#else
    (void)fn_name;
    (void)state_val;
#endif
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
static _Atomic int g_prpl_log_level;
#else
static int g_prpl_log_level = 30;
#endif

static int prpl_log_level_value(const char *s) {
    if (strcmp(s, "debug") == 0 || strcmp(s, "20") == 0)
        return 20;
    if (strcmp(s, "warn") == 0 || strcmp(s, "warning") == 0 || strcmp(s, "40") == 0)
        return 40;
    if (strcmp(s, "error") == 0 || strcmp(s, "50") == 0)
        return 50;
    if (strcmp(s, "silent") == 0 || strcmp(s, "off") == 0 || strcmp(s, "100") == 0)
        return 100;
    return 30;
}

static int prpl_log_parse_level_strict(const char *raw) {
    static const struct {
        const char *name;
        int level;
    } k_levels[] = {
        {"debug", 20},   {"trace", 20}, {"info", 30},    {"warn", 40},
        {"warning", 40}, {"error", 50}, {"silent", 100}, {"off", 100},
    };
    if (!raw)
        return -1;
    raw = pv_skip_ascii_space(raw);
    char s[sizeof("warning")];
    size_t n = 0;
    while (n < sizeof(s) - 1 && raw[n] && pv_skip_ascii_space(raw + n) == raw + n) {
        char ch = raw[n];
        s[n++] = (ch >= 'A' && ch <= 'Z') ? (char)(ch + ('a' - 'A')) : ch;
    }
    if (n == 0 || *pv_skip_ascii_space(raw + n))
        return -1;
    s[n] = '\0';
    for (size_t i = 0; i < sizeof(k_levels) / sizeof(*k_levels); ++i) {
        if (strcmp(s, k_levels[i].name) == 0)
            return k_levels[i].level;
    }
    return -1;
}

static int prpl_log_parse_level(const char *raw) {
    int parsed = prpl_log_parse_level_strict(raw);
    return parsed >= 0 ? parsed : 30;
}

#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <wasi/api.h>
#endif
static int64_t prpl_log_unix_ms(void) {
#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
    __wasi_timestamp_t ts = 0u;
    if (__wasi_clock_time_get(__WASI_CLOCKID_REALTIME, 1000000u, &ts) == __WASI_ERRNO_SUCCESS) {
        return (int64_t)(ts / UINT64_C(1000000));
    }
#elif !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&                                      \
    (defined(__unix__) || defined(__APPLE__))
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) == 0) {
        return (int64_t)ts.tv_sec * INT64_C(1000) + (int64_t)(ts.tv_nsec / 1000000L);
    }
#endif
    return pv_monotonic_now_ns() / INT64_C(1000000);
}

static bool prpl_log_is_reserved_key(const char *k, size_t n) {
    return (n == 5 && memcmp(k, "level", 5) == 0) || (n == 4 && memcmp(k, "time", 4) == 0) ||
           (n == 3 && memcmp(k, "msg", 3) == 0) || (n == 8 && memcmp(k, "trace_id", 8) == 0) ||
           (n == 7 && memcmp(k, "span_id", 7) == 0);
}

static bool prpl_log_key_contains(const char *key, size_t bytes, const char *lower) {
    for (; bytes; ++key, --bytes) {
        size_t i = 0;
        while (i < bytes && lower[i]) {
            unsigned char c = (unsigned char)key[i];
            if (c >= 'A' && c <= 'Z')
                c += 'a' - 'A';
            if (c != (unsigned char)lower[i])
                break;
            ++i;
        }
        if (!lower[i])
            return true;
    }
    return false;
}

static bool prpl_log_is_secret_key(const char *key, size_t bytes) {
    static const char *const keys[] = {PRPL_SECRET_LOG_KEYS};
    if (key) {
        for (size_t i = 0; i < sizeof(keys) / sizeof(*keys); ++i) {
            if (prpl_log_key_contains(key, bytes, keys[i]))
                return true;
        }
    }
    return false;
}

static void prpl_log_configure(void) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    if (!atomic_load(&g_prpl_log_level)) {
        const char *env_lvl = getenv(PRPL_ENV_LOG_LEVEL);
        int parsed = 30;
        if (env_lvl && *env_lvl) {
            int strict = prpl_log_parse_level_strict(env_lvl);
            if (strict < 0) {
                fprintf(stderr, PRPL_MSG_INVALID_LOG_LEVEL_ENV, env_lvl);
            } else {
                parsed = strict;
            }
        }
        int initial = 0;
        atomic_compare_exchange_strong(&g_prpl_log_level, &initial, parsed);
    }
#endif
}

static int prpl_log_method_level(const char *name) {
    int lvl = 30;
    if (strcmp(name, "debug") == 0)
        lvl = 20;
    else if (strcmp(name, "info") == 0)
        lvl = 30;
    else if (strcmp(name, "warn") == 0)
        lvl = 40;
    else if (strcmp(name, "error") == 0)
        lvl = 50;
    else
        return -1;
    return lvl;
}

static void prpl_log_context(prpl_val_t rec, prpl_val_t fields) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#ifdef PRPL_TEST_RUNNER
    prpl_trace_context trace = prpl_otel_parse_parent(getenv(PRPL_ENV_HOST_TRACEPARENT));
#else
    prpl_trace_context trace = prpl_otel_context();
#endif
    if (trace.hi != 0u || trace.lo != 0u) {
        char tid[33];
        snprintf(tid, sizeof(tid), "%016" PRIx64 "%016" PRIx64, trace.hi, trace.lo);
        pv_rec_set_mut(rec.as.rec, "trace_id", pv_text(prpl_rt_strdup(tid)));
    }
    if (g_prpl_otel_depth > 0 && g_prpl_otel_stack[g_prpl_otel_depth - 1] != 0u) {
        char sid[17];
        snprintf(sid, sizeof(sid), "%016" PRIx64, g_prpl_otel_stack[g_prpl_otel_depth - 1]);
        pv_rec_set_mut(rec.as.rec, "span_id", pv_text(prpl_rt_strdup(sid)));
    }
#endif
    if (fields.tag == PV_REC && fields.as.rec) {
        for (int64_t i = 0; i < fields.as.rec->len; ++i) {
            const char *k = fields.as.rec->entries[i].key;
            size_t klen = pv_map_key_size(fields.as.rec, (size_t)i);
            if (prpl_log_is_reserved_key(k, klen)) {
                char buf[32];
                snprintf(buf, sizeof(buf), "field_%.*s", (int)klen, k);
                pv_rec_set_mut(rec.as.rec, prpl_rt_strdup(buf), fields.as.rec->entries[i].val);
            } else {
                pv_rec_set_mut_n(rec.as.rec, k, klen, fields.as.rec->entries[i].val);
            }
        }
    }
}

static prpl_val_t prpl_log_set_level(int argc, const prpl_val_t *argv) {
    const char *lvl = (argc >= 1) ? pv_to_str(argv[0]) : "";
    int parsed = prpl_log_parse_level_strict(lvl);
    if (parsed < 0)
        return pv_err("LogError", PRPL_MSG_INVALID_LOG_LEVEL);
    g_prpl_log_level = parsed;
    return pv_bool(true);
}

static void prpl_log_emit_stderr(prpl_val_t line) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    if (line.tag == PV_TEXT && line.as.s) {
        prpl_otel_lock();
        fputs(line.as.s, stderr);
        fputc('\n', stderr);
        fflush(stderr);
        prpl_otel_unlock();
    }
#else
    (void)line;
#endif
}

static prpl_val_t pv_std_log(const char *name, int argc, const prpl_val_t *argv) {
    prpl_log_configure();
    if (strcmp(name, "set_level") == 0)
        return prpl_log_set_level(argc, argv);
    if (strcmp(name, "child") == 0)
        return (argc >= 1 && argv[0].tag == PV_REC) ? pv_clone(argv[0]) : pv_rec_new();
    int lvl = prpl_log_method_level(name);
    if (lvl < 0)
        return pv_null();
    if (lvl < g_prpl_log_level)
        return pv_text("");

    prpl_val_t msg = argc >= 1 ? pv_as_text_value(argv[0]) : pv_text("");
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "level", pv_int(lvl));
#ifdef PRPL_TEST_RUNNER
    pv_rec_set_mut(rec.as.rec, "time", pv_int(0));
#else
    pv_rec_set_mut(rec.as.rec, "time", pv_int(prpl_log_unix_ms()));
#endif
    pv_rec_set_mut(rec.as.rec, "msg", msg);
    prpl_log_context(rec, argc >= 2 ? argv[1] : pv_null());
    prpl_sbuf_t json = {NULL, 0, 0};
    pv_json_fmt_value(&json, rec, prpl_log_is_secret_key);
    prpl_val_t line = pv_text(json.data ? json.data : "null");
    prpl_log_emit_stderr(line);
    return line;
}
