/* Dynamic TLS 1.2/1.3 client & server support via OpenSSL 3 (libssl.so.3).
 * Loaded lazily via dlopen() so static musl / embedded / WASM builds have
 * zero link-time TLS dependencies and degrade cleanly with HttpError. */

#if (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) &&                          \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/stat.h>

enum {
    PRPL_SSL_VERIFY_PEER = 1,
    PRPL_SSL_FILETYPE_PEM = 1,
    PRPL_SSL_CTRL_SET_TLSEXT_HOSTNAME = 55,
    PRPL_SSL_CTRL_SET_MIN_PROTO_VERSION = 123,
    PRPL_TLS1_2_VERSION = 0x0303,
    PRPL_TLS_TMP_MODE = 0600,
    PRPL_TLS_SHRED_BUF = 4096,
    PRPL_TLS_EXEC_FAIL = 127
};

typedef void *(*prpl_ssl_method_fn)(void);
typedef void *(*prpl_ssl_ctx_new_fn)(const void *);
typedef void (*prpl_ssl_ctx_free_fn)(void *);
typedef int (*prpl_ssl_ctx_int_fn)(void *);
typedef void (*prpl_ssl_ctx_verify_fn)(void *, int, void *);
typedef int (*prpl_ssl_ctx_file_fn)(void *, const char *);
typedef int (*prpl_ssl_ca_fn)(void *, const char *, const char *);
typedef void *(*prpl_ssl_param_fn)(void *);
typedef int (*prpl_ssl_ctx_key_fn)(void *, const char *, int);
typedef void *(*prpl_ssl_new_fn)(void *);
typedef void (*prpl_ssl_free_fn)(void *);
typedef int (*prpl_ssl_set_fd_fn)(void *, int);
typedef int (*prpl_ssl_int_fn)(void *);
typedef int (*prpl_ssl_set1_host_fn)(void *, const char *);
typedef long (*prpl_ssl_ctrl_fn)(void *, int, long, void *);
typedef int (*prpl_ssl_read_fn)(void *, void *, int);
typedef int (*prpl_ssl_write_fn)(void *, const void *, int);
typedef int (*prpl_ssl_err_fn)(const void *, int);
typedef int (*prpl_ssl_get_fd_fn)(const void *);

typedef struct {
    bool tried;
    bool ok;
    prpl_ssl_method_fn client_method;
    prpl_ssl_method_fn server_method;
    prpl_ssl_ctx_new_fn ctx_new;
    prpl_ssl_ctx_free_fn ctx_free;
    prpl_ssl_ctx_int_fn ctx_default_paths;
    prpl_ssl_ca_fn ctx_load_verify;
    prpl_ssl_param_fn ssl_param;
    prpl_ssl_set1_host_fn set_ip;
    prpl_ssl_ctx_verify_fn ctx_set_verify;
    prpl_ssl_ctx_file_fn ctx_use_cert_chain;
    prpl_ssl_ctx_key_fn ctx_use_privkey;
    prpl_ssl_ctx_int_fn ctx_check_key;
    prpl_ssl_new_fn ssl_new;
    prpl_ssl_free_fn ssl_free;
    prpl_ssl_set_fd_fn ssl_set_fd;
    prpl_ssl_int_fn ssl_connect;
    prpl_ssl_int_fn ssl_accept;
    prpl_ssl_int_fn ssl_shutdown;
    prpl_ssl_set1_host_fn ssl_set1_host;
    prpl_ssl_ctrl_fn ctx_ctrl;
    prpl_ssl_ctrl_fn ssl_ctrl;
    prpl_ssl_read_fn ssl_read;
    prpl_ssl_write_fn ssl_write;
    prpl_ssl_err_fn ssl_get_error;
    prpl_ssl_get_fd_fn ssl_get_fd;
} prpl_tls_api;

static prpl_tls_api g_prpl_tls = {0};
static pthread_mutex_t g_prpl_tls_mu = PTHREAD_MUTEX_INITIALIZER;

static void *prpl_tls_sym(void *h, const char *name) { return dlsym(h, name); }

static bool prpl_tls_load_syms(void *h) {
    *(void **)&g_prpl_tls.client_method = prpl_tls_sym(h, "TLS_client_method");
    *(void **)&g_prpl_tls.server_method = prpl_tls_sym(h, "TLS_server_method");
    *(void **)&g_prpl_tls.ctx_new = prpl_tls_sym(h, "SSL_CTX_new");
    *(void **)&g_prpl_tls.ctx_free = prpl_tls_sym(h, "SSL_CTX_free");
    *(void **)&g_prpl_tls.ctx_default_paths = prpl_tls_sym(h, "SSL_CTX_set_default_verify_paths");
    *(void **)&g_prpl_tls.ctx_load_verify = prpl_tls_sym(h, "SSL_CTX_load_verify_locations");
    *(void **)&g_prpl_tls.ssl_param = prpl_tls_sym(h, "SSL_get0_param");
    *(void **)&g_prpl_tls.set_ip = prpl_tls_sym(h, "X509_VERIFY_PARAM_set1_ip_asc");
    *(void **)&g_prpl_tls.ctx_set_verify = prpl_tls_sym(h, "SSL_CTX_set_verify");
    *(void **)&g_prpl_tls.ctx_use_cert_chain =
        prpl_tls_sym(h, "SSL_CTX_use_certificate_chain_file");
    *(void **)&g_prpl_tls.ctx_use_privkey = prpl_tls_sym(h, "SSL_CTX_use_PrivateKey_file");
    *(void **)&g_prpl_tls.ctx_check_key = prpl_tls_sym(h, "SSL_CTX_check_private_key");
    *(void **)&g_prpl_tls.ssl_new = prpl_tls_sym(h, "SSL_new");
    *(void **)&g_prpl_tls.ssl_free = prpl_tls_sym(h, "SSL_free");
    *(void **)&g_prpl_tls.ssl_set_fd = prpl_tls_sym(h, "SSL_set_fd");
    *(void **)&g_prpl_tls.ssl_connect = prpl_tls_sym(h, "SSL_connect");
    *(void **)&g_prpl_tls.ssl_accept = prpl_tls_sym(h, "SSL_accept");
    *(void **)&g_prpl_tls.ssl_shutdown = prpl_tls_sym(h, "SSL_shutdown");
    *(void **)&g_prpl_tls.ssl_set1_host = prpl_tls_sym(h, "SSL_set1_host");
    *(void **)&g_prpl_tls.ctx_ctrl = prpl_tls_sym(h, "SSL_CTX_ctrl");
    *(void **)&g_prpl_tls.ssl_ctrl = prpl_tls_sym(h, "SSL_ctrl");
    *(void **)&g_prpl_tls.ssl_read = prpl_tls_sym(h, "SSL_read");
    *(void **)&g_prpl_tls.ssl_write = prpl_tls_sym(h, "SSL_write");
    *(void **)&g_prpl_tls.ssl_get_error = prpl_tls_sym(h, "SSL_get_error");
    *(void **)&g_prpl_tls.ssl_get_fd = prpl_tls_sym(h, "SSL_get_fd");
    return g_prpl_tls.client_method && g_prpl_tls.server_method && g_prpl_tls.ctx_new &&
           g_prpl_tls.ctx_free && g_prpl_tls.ctx_default_paths && g_prpl_tls.ctx_set_verify &&
           g_prpl_tls.ssl_new && g_prpl_tls.ssl_free && g_prpl_tls.ssl_set_fd &&
           g_prpl_tls.ssl_connect && g_prpl_tls.ssl_accept && g_prpl_tls.ssl_set1_host &&
           g_prpl_tls.ssl_read && g_prpl_tls.ssl_write;
}

static bool prpl_tls_init(void) {
    pthread_mutex_lock(&g_prpl_tls_mu);
    if (!g_prpl_tls.tried) {
        g_prpl_tls.tried = true;
        void *h = dlopen("libssl.so.3", RTLD_LAZY | RTLD_LOCAL);
        if (!h)
            h = dlopen("libssl.so", RTLD_LAZY | RTLD_LOCAL);
#if defined(__APPLE__)
        if (!h)
            h = dlopen("libssl.3.dylib", RTLD_LAZY | RTLD_LOCAL);
        if (!h)
            h = dlopen("/opt/homebrew/opt/openssl@3/lib/libssl.3.dylib", RTLD_LAZY | RTLD_LOCAL);
        if (!h)
            h = dlopen("/usr/local/opt/openssl@3/lib/libssl.3.dylib", RTLD_LAZY | RTLD_LOCAL);
#endif
        if (h)
            g_prpl_tls.ok = prpl_tls_load_syms(h);
    }
    bool ok = g_prpl_tls.ok;
    pthread_mutex_unlock(&g_prpl_tls_mu);
    return ok;
}

static bool prpl_tls_peer(void *ssl, const char *host) {
    struct in_addr ip4;
    struct in6_addr ip6;
    if (inet_pton(AF_INET, host, &ip4) == 1 || inet_pton(AF_INET6, host, &ip6) == 1) {
        void *param = g_prpl_tls.ssl_param ? g_prpl_tls.ssl_param(ssl) : NULL;
        return param && g_prpl_tls.set_ip && g_prpl_tls.set_ip(param, host) == 1;
    }
    return *host && *host != '.' && g_prpl_tls.ssl_ctrl &&
           g_prpl_tls.ssl_ctrl(ssl, PRPL_SSL_CTRL_SET_TLSEXT_HOSTNAME, 0, (void *)host) == 1 &&
           g_prpl_tls.ssl_set1_host(ssl, host) == 1;
}

static bool prpl_tls_enforce_min_proto(void *ctx) {
    if (!g_prpl_tls.ctx_ctrl)
        return false;
    return g_prpl_tls.ctx_ctrl(ctx, PRPL_SSL_CTRL_SET_MIN_PROTO_VERSION, PRPL_TLS1_2_VERSION,
                               NULL) == 1;
}

static bool prpl_tls_client_open(int fd, const char *host, const char *bundle, void **ssl_out,
                                 void **ctx_out) {
    if (!prpl_tls_init())
        return false;
    void *ctx = g_prpl_tls.ctx_new(g_prpl_tls.client_method());
    if (!ctx)
        return false;
    if (!prpl_tls_enforce_min_proto(ctx)) {
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    bool loaded =
        bundle ? g_prpl_tls.ctx_load_verify && g_prpl_tls.ctx_load_verify(ctx, bundle, NULL) == 1
               : g_prpl_tls.ctx_default_paths(ctx) == 1;
    if (!loaded) {
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    g_prpl_tls.ctx_set_verify(ctx, PRPL_SSL_VERIFY_PEER, NULL);
    void *ssl = g_prpl_tls.ssl_new(ctx);
    if (!ssl) {
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    if (!prpl_tls_peer(ssl, host) || g_prpl_tls.ssl_set_fd(ssl, fd) != 1 ||
        g_prpl_tls.ssl_connect(ssl) != 1) {
        g_prpl_tls.ssl_free(ssl);
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    *ssl_out = ssl;
    *ctx_out = ctx;
    return true;
}

static bool prpl_tls_write_all(void *ssl, const char *buf, size_t len) {
    size_t sent = 0;
    while (sent < len) {
        size_t rem = len - sent;
        int chunk = rem > 16384u ? 16384 : (int)rem;
        int n = g_prpl_tls.ssl_write(ssl, buf + sent, chunk);
        if (n <= 0) {
#if PRPL_ASYNC_FIBERS
            int err = g_prpl_tls.ssl_get_error ? g_prpl_tls.ssl_get_error(ssl, n) : 0;
            int fd = g_prpl_tls.ssl_get_fd ? g_prpl_tls.ssl_get_fd(ssl) : -1;
            if (fd >= 0 && err == 2 && prpl_async_wait_fd(fd, EPOLLIN, 5000))
                continue;
            if (fd >= 0 && err == 3 && prpl_async_wait_fd(fd, EPOLLOUT, 5000))
                continue;
#endif
            return false;
        }
        sent += (size_t)n;
    }
    return true;
}

static void prpl_tls_close(void *ssl, void *ctx) {
    if (ssl) {
        if (g_prpl_tls.ssl_shutdown)
            g_prpl_tls.ssl_shutdown(ssl);
        g_prpl_tls.ssl_free(ssl);
    }
    if (ctx)
        g_prpl_tls.ctx_free(ctx);
}

static void prpl_tls_shred_unlink(const char *path) {
    if (!path || !path[0])
        return;
    int fd = open(path, O_WRONLY | O_NOFOLLOW);
    if (fd >= 0) {
        struct stat st;
        if (fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > 0) {
            uint8_t zeros[PRPL_TLS_SHRED_BUF] = {0};
            off_t rem = st.st_size;
            while (rem > 0) {
                size_t chunk = (size_t)rem > sizeof(zeros) ? sizeof(zeros) : (size_t)rem;
                ssize_t w = write(fd, zeros, chunk);
                if (w <= 0)
                    break;
                rem -= (off_t)w;
            }
        }
        close(fd);
    }
    unlink(path);
}

static bool prpl_tls_write_pem_tmp(const char *pem, char *path_out, size_t cap) {
    if (!pem || !pem[0] || cap < 32u)
        return false;
    const char *dir = getenv(PRPL_ENV_TMPDIR);
    if (!dir || !dir[0])
        dir = P_tmpdir;
    if (snprintf(path_out, cap, "%s/prpl_tls_XXXXXX", dir) >= (int)cap)
        return false;
    int fd = mkstemp(path_out);
    if (fd < 0)
        return false;
    if (fchmod(fd, PRPL_TLS_TMP_MODE) != 0) {
        close(fd);
        unlink(path_out);
        return false;
    }
    size_t len = strlen(pem);
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, pem + off, len - off);
        if (n <= 0) {
            close(fd);
            prpl_tls_shred_unlink(path_out);
            return false;
        }
        off += (size_t)n;
    }
    close(fd);
    return true;
}

static const char *prpl_tls_resolve_pem(prpl_val_t opts, const char *path_key, const char *pem_key,
                                        char *tmp_out, size_t cap) {
    prpl_val_t pv = pv_rec_get_field(opts, path_key);
    if (pv.tag == PV_TEXT && pv.as.s && pv.as.s[0])
        return pv.as.s;
    prpl_val_t pem = pv_rec_get_field(opts, pem_key);
    if (pem.tag == PV_TEXT && prpl_tls_write_pem_tmp(pem.as.s, tmp_out, cap))
        return tmp_out;
    return NULL;
}

static bool prpl_tls_load_ctx_files(void *ctx, const char *cert_file, const char *key_file) {
    if (!ctx || !prpl_tls_enforce_min_proto(ctx) ||
        g_prpl_tls.ctx_use_cert_chain(ctx, cert_file) != 1)
        return false;
    if (g_prpl_tls.ctx_use_privkey(ctx, key_file, PRPL_SSL_FILETYPE_PEM) != 1)
        return false;
    return !g_prpl_tls.ctx_check_key || g_prpl_tls.ctx_check_key(ctx) == 1;
}

static void *prpl_tls_make_server_ctx(prpl_val_t opts) {
    if (!prpl_tls_init() || opts.tag != PV_REC || !opts.as.rec)
        return NULL;
    char tmp_cert[64] = {0};
    char tmp_key[64] = {0};
    const char *cert_file =
        prpl_tls_resolve_pem(opts, "cert_path", "cert_pem", tmp_cert, sizeof(tmp_cert));
    const char *key_file =
        prpl_tls_resolve_pem(opts, "key_path", "key_pem", tmp_key, sizeof(tmp_key));
    void *ctx = (cert_file && key_file) ? g_prpl_tls.ctx_new(g_prpl_tls.server_method()) : NULL;
    bool ok = ctx && prpl_tls_load_ctx_files(ctx, cert_file, key_file);
    prpl_tls_shred_unlink(tmp_cert);
    prpl_tls_shred_unlink(tmp_key);
    if (!ok && ctx) {
        g_prpl_tls.ctx_free(ctx);
        return NULL;
    }
    return ctx;
}

static bool prpl_tls_arg_safe(const char *s) {
    if (!s || !s[0] || s[0] == '-')
        return false;
    for (const unsigned char *p = (const unsigned char *)s; *p; ++p) {
        if (*p <= 0x20u || *p >= 0x7Fu)
            return false;
    }
    return true;
}

static bool prpl_tls_read_request(void *ssl, char *buf, size_t cap, size_t *out_len) {
    size_t len = 0;
    int64_t deadline = pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000);
    while (len + 1u < cap) {
        if (pv_monotonic_now_ns() >= deadline)
            return false;
        int n = g_prpl_tls.ssl_read(ssl, buf + len, (int)(cap - len - 1u));
        if (n <= 0)
            break;
        len += (size_t)n;
        buf[len] = '\0';
        const char *sep = strstr(buf, "\r\n\r\n");
        if (sep) {
            *out_len = len;
            return true;
        }
    }
    return false;
}

static int prpl_tls_prepare_input(prpl_http_input *in, const char *buf, size_t len,
                                  const char **sep_out) {
    const char *sep = strstr(buf, "\r\n\r\n");
    if (!sep)
        return 400;
    size_t hlen = (size_t)(sep - buf) + 4u;
    if (hlen >= sizeof(in->bytes))
        return 413;
    memcpy(in->bytes, buf, hlen);
    in->bytes[hlen] = '\0';
    in->size = hlen;
    prpl_http_limits limits = {.body = PRPL_HTTP_BODY, .chunk = PRPL_STREAM_CHUNK};
    int status = prpl_http_validate_head(in, in->bytes + (size_t)(sep - buf), &limits);
    if (status)
        return status;
    in->bytes[in->header - 1u] = '\0';
    *sep_out = sep;
    (void)len;
    return 0;
}

static bool prpl_tls_dispatch_buf(void *ssl, int cfd, prpl_val_t handler, const char *buf,
                                  size_t len) {
    prpl_http_input in = {0};
    const char *sep = NULL;
    int status = prpl_tls_prepare_input(&in, buf, len, &sep);
    if (status) {
        const char *err = status == 413 ? PRPL_HTTP_TOO_LARGE : PRPL_HTTP_BAD_REQUEST;
        prpl_tls_write_all(ssl, err, strlen(err));
        return false;
    }
    prpl_val_t req = prpl_http_request(&in, pv_text(sep + 4u));
    if (req.tag != PV_REC) {
        prpl_tls_write_all(ssl, PRPL_HTTP_BAD_REQUEST, strlen(PRPL_HTTP_BAD_REQUEST));
        return false;
    }
    prpl_val_t resp = pv_call_val(handler, 1, &req);
    prpl_http_output out = {.fd = cfd};
    prpl_http_prepare(&out, resp, false);
    if (out.length > 0) {
        prpl_tls_write_all(ssl, out.head, (size_t)out.length);
        if (out.size > 0)
            prpl_tls_write_all(ssl, out.body, out.size);
    }
    return true;
}

static bool prpl_tls_handle_conn(void *ctx, int cfd, prpl_val_t handler) {
    struct timeval tv = {.tv_sec = 5, .tv_usec = 0};
    setsockopt(cfd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(cfd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    void *ssl = g_prpl_tls.ssl_new(ctx);
    if (!ssl || !g_prpl_tls.ssl_set_fd(ssl, cfd) || g_prpl_tls.ssl_accept(ssl) != 1) {
        prpl_tls_close(ssl, NULL);
        close(cfd);
        return false;
    }
    bool dispatched = false;
    char *buf = malloc(65536u);
    size_t len = 0;
    if (buf && prpl_tls_read_request(ssl, buf, 65536u, &len)) {
        prpl_scope scope;
        prpl_scope_begin(&scope);
        dispatched = prpl_tls_dispatch_buf(ssl, cfd, handler, buf, len);
        prpl_scope_end(&scope, pv_null(), true);
    }
    free(buf);
    prpl_tls_close(ssl, NULL);
    close(cfd);
    return dispatched;
}

static const char *prpl_tls_resolve_openssl(void) {
    static const char *const k_trusted[] = {
        "/usr/bin/openssl",
        "/usr/local/bin/openssl",
    };
    for (size_t i = 0u; i < sizeof(k_trusted) / sizeof(k_trusted[0]); i++) {
        if (access(k_trusted[i], X_OK) == 0)
            return k_trusted[i];
    }
    return NULL;
}

#ifdef __linux__
#include <sys/syscall.h>

static bool prpl_tls_helper_prep(const char *host, const char *port, const char *bundle,
                                 char *target, size_t cap) {
    if (!prpl_tls_arg_safe(host) || !prpl_tls_arg_safe(port))
        return false;
    if (bundle && !prpl_tls_arg_safe(bundle))
        return false;
    int tlen = snprintf(target, cap, "%s:%s", host, port);
    return tlen > 0 && (size_t)tlen < cap;
}

static void prpl_tls_child_close_fds(void) {
#ifdef SYS_close_range
    if (syscall(SYS_close_range, 3u, ~0u, 0u) == 0)
        return;
#endif
    long cap = sysconf(_SC_OPEN_MAX);
    if (cap < 0)
        _exit(PRPL_TLS_EXEC_FAIL);
    for (long i = 3; i < cap; ++i)
        close((int)i);
}

static bool prpl_tls_is_ip_literal(const char *host) {
    struct in_addr ip4;
    struct in6_addr ip6;
    return inet_pton(AF_INET, host, &ip4) == 1 || inet_pton(AF_INET6, host, &ip6) == 1;
}

// Static Linux binaries cannot load libssl. Keep a single verified OpenSSL stream
// behind a socket, so both clients use the same framing, timeouts and idle limits.
static int prpl_tls_helper(const char *host, const char *port, const char *bundle, pid_t *child) {
    const char *openssl_bin = prpl_tls_resolve_openssl();
    char target[280];
    if (!openssl_bin || !prpl_tls_helper_prep(host, port, bundle, target, sizeof(target)))
        return -1;
    const char *verify = prpl_tls_is_ip_literal(host) ? "-verify_ip" : "-verify_hostname";
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair))
        return -1;
    pid_t pid = fork();
    if (pid == 0) {
        if (dup2(pair[1], STDIN_FILENO) < 0 || dup2(pair[1], STDOUT_FILENO) < 0)
            _exit(PRPL_TLS_EXEC_FAIL);
        int silence = open("/dev/null", O_WRONLY);
        if (silence < 0 || dup2(silence, STDERR_FILENO) < 0)
            _exit(PRPL_TLS_EXEC_FAIL);
        prpl_tls_child_close_fds();
        char *argv[] = {(char *)openssl_bin,
                        (char *)"s_client",
                        (char *)"-quiet",
                        (char *)"-no_ign_eof",
                        (char *)"-nocommands",
                        (char *)"-min_protocol",
                        (char *)"TLSv1.2",
                        (char *)"-verify_return_error",
                        (char *)verify,
                        (char *)host,
                        (char *)"-connect",
                        target,
                        bundle ? (char *)"-verifyCAfile" : NULL,
                        (char *)bundle,
                        NULL};
        execv(openssl_bin, argv);
        _exit(PRPL_TLS_EXEC_FAIL);
    }
    close(pair[1]);
    if (pid < 0) {
        close(pair[0]);
        return -1;
    }
    *child = pid;
    return pair[0];
}

static void prpl_tls_reap(pid_t child) {
    int status;
    pid_t rc;
    do {
        rc = waitpid(child, &status, WNOHANG);
    } while (rc < 0 && errno == EINTR);
    if (rc == 0) {
        kill(child, SIGKILL);
        while (waitpid(child, &status, 0) < 0 && errno == EINTR) {
        }
    }
}
#endif

static void prpl_tls_dispatch_pipe(int write_fd, prpl_val_t handler, const char *buf, size_t len) {
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_http_input in = {0};
    const char *sep = NULL;
    int status = prpl_tls_prepare_input(&in, buf, len, &sep);
    if (status) {
        const char *err = status == 413 ? PRPL_HTTP_TOO_LARGE : PRPL_HTTP_BAD_REQUEST;
        ssize_t w = write(write_fd, err, strlen(err));
        (void)w;
        prpl_scope_end(&scope, pv_null(), true);
        return;
    }
    prpl_val_t req = prpl_http_request(&in, pv_text(sep + 4u));
    if (req.tag != PV_REC) {
        ssize_t w = write(write_fd, PRPL_HTTP_BAD_REQUEST, strlen(PRPL_HTTP_BAD_REQUEST));
        (void)w;
        prpl_scope_end(&scope, pv_null(), true);
        return;
    }
    prpl_val_t resp = pv_call_val(handler, 1, &req);
    prpl_http_output out = {.fd = -1};
    prpl_http_prepare(&out, resp, false);
    if (out.length > 0) {
        ssize_t w1 = write(write_fd, out.head, (size_t)out.length);
        (void)w1;
        if (out.size > 0) {
            ssize_t w2 = write(write_fd, out.body, out.size);
            (void)w2;
        }
    }
    prpl_scope_end(&scope, pv_null(), true);
}

static size_t prpl_pipe_read_head(int fd, char *buf, size_t cap) {
    size_t len = 0;
    while (buf && len + 1u < cap) {
        ssize_t n = read(fd, buf + len, cap - len - 1u);
        if (n <= 0)
            break;
        len += (size_t)n;
        buf[len] = '\0';
        if (strstr(buf, "\r\n\r\n"))
            break;
    }
    return len;
}

static bool prpl_tls_pipe_pair(int in_p[2], int out_p[2]) {
    if (pipe(in_p) < 0)
        return false;
    if (pipe(out_p) < 0) {
        close(in_p[0]);
        close(in_p[1]);
        return false;
    }
    prpl_http_set_cloexec(in_p[0]);
    prpl_http_set_cloexec(in_p[1]);
    prpl_http_set_cloexec(out_p[0]);
    prpl_http_set_cloexec(out_p[1]);
    return true;
}

static int prpl_tls_wait_child(pid_t pid) {
    int st = 0;
    pid_t waited;
    do {
        waited = waitpid(pid, &st, 0);
    } while (waited < 0 && errno == EINTR);
    return (waited == pid && WIFEXITED(st) && WEXITSTATUS(st) == 0) ? 0 : -1;
}

static int prpl_tls_sserver_once(const char *addr, const char *cert, const char *key,
                                 prpl_val_t handler) {
    const char *openssl_bin = prpl_tls_resolve_openssl();
    if (!openssl_bin || !prpl_tls_arg_safe(addr) || !prpl_tls_arg_safe(cert) ||
        !prpl_tls_arg_safe(key))
        return -1;
    int in_p[2], out_p[2];
    if (!prpl_tls_pipe_pair(in_p, out_p))
        return -1;
    pid_t pid = fork();
    if (pid == 0) {
        dup2(in_p[0], STDIN_FILENO);
        dup2(out_p[1], STDOUT_FILENO);
        int devnull = open("/dev/null", O_WRONLY);
        if (devnull >= 0) {
            dup2(devnull, STDERR_FILENO);
            close(devnull);
        }
        close(in_p[0]);
        close(in_p[1]);
        close(out_p[0]);
        close(out_p[1]);
        char *argv[] = {(char *)openssl_bin,
                        (char *)"s_server",
                        (char *)"-accept",
                        (char *)addr,
                        (char *)"-cert",
                        (char *)cert,
                        (char *)"-key",
                        (char *)key,
                        (char *)"-min_protocol",
                        (char *)"TLSv1.2",
                        (char *)"-quiet",
                        (char *)"-naccept",
                        (char *)"1",
                        NULL};
        execv(openssl_bin, argv);
        _exit(PRPL_TLS_EXEC_FAIL);
    }
    close(in_p[0]);
    close(out_p[1]);
    if (pid < 0) {
        close(in_p[1]);
        close(out_p[0]);
        return -1;
    }
    char *buf = malloc(65536u);
    size_t len = prpl_pipe_read_head(out_p[0], buf, 65536u);
    if (buf && len > 0)
        prpl_tls_dispatch_pipe(in_p[1], handler, buf, len);
    free(buf);
    close(in_p[1]);
    close(out_p[0]);
    if (prpl_tls_wait_child(pid) != 0)
        return -1;
    return len > 0 ? 1 : 0;
}

static prpl_val_t pv_std_http_serve_tls_cli(const char *addr, prpl_val_t tls_opts,
                                            prpl_val_t handler, int64_t maximum) {
    char tmp_cert[64] = {0};
    char tmp_key[64] = {0};
    const char *cert =
        prpl_tls_resolve_pem(tls_opts, "cert_path", "cert_pem", tmp_cert, sizeof(tmp_cert));
    const char *key =
        prpl_tls_resolve_pem(tls_opts, "key_path", "key_pem", tmp_key, sizeof(tmp_key));
    if (!cert || !key) {
        prpl_tls_shred_unlink(tmp_cert);
        prpl_tls_shred_unlink(tmp_key);
        return pv_err("HttpError", PRPL_MSG_HTTP_TLS_LISTENER);
    }
    int64_t served = 0;
    while (maximum <= 0 || served < maximum) {
        int rc = prpl_tls_sserver_once(addr, cert, key, handler);
        if (rc < 0) {
            served = -1;
            break;
        }
        served += rc;
    }
    prpl_tls_shred_unlink(tmp_cert);
    prpl_tls_shred_unlink(tmp_key);
    if (served < 0)
        return pv_err("HttpError", PRPL_MSG_HTTP_TLS_LISTENER);
    return pv_int(served);
}

static prpl_val_t pv_std_http_serve_tls(const char *addr, prpl_val_t tls_opts, prpl_val_t handler,
                                        int64_t maximum) {
    if (handler.tag != PV_FN || !handler.as.cl.fn)
        return pv_err("HttpError", PRPL_MSG_HTTP_SERVE_REQUIRES_A_HANDLER_FUNCTION);
    if (!prpl_tls_init())
        return pv_std_http_serve_tls_cli(addr, tls_opts, handler, maximum);
    void *ctx = prpl_tls_make_server_ctx(tls_opts);
    if (!ctx)
        return pv_err("HttpError", PRPL_MSG_HTTP_TLS_LISTENER);
    int srv = -1;
    const char *err = prpl_http_listen(addr, &srv);
    if (err) {
        g_prpl_tls.ctx_free(ctx);
        return pv_err("HttpError", err);
    }
    int64_t served = 0;
    while (maximum <= 0 || served < maximum) {
        int cfd = accept(srv, NULL, NULL);
        if (cfd < 0) {
            if (errno == EINTR)
                continue;
            break;
        }
        prpl_http_set_cloexec(cfd);
        if (prpl_tls_handle_conn(ctx, cfd, handler))
            served++;
    }
    close(srv);
    g_prpl_tls.ctx_free(ctx);
    return pv_int(served);
}
#endif
