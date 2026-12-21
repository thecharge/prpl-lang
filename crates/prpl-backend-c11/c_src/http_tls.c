/* Dynamic TLS 1.2/1.3 client & server support via OpenSSL 3 (libssl.so.3).
 * Loaded lazily via dlopen() so static musl / embedded / WASM builds have
 * zero link-time TLS dependencies and degrade cleanly with HttpError. */

#if (defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) &&                          \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <dlfcn.h>
#include <fcntl.h>

typedef void *(*prpl_ssl_method_fn)(void);
typedef void *(*prpl_ssl_ctx_new_fn)(const void *);
typedef void (*prpl_ssl_ctx_free_fn)(void *);
typedef int (*prpl_ssl_ctx_int_fn)(void *);
typedef void (*prpl_ssl_ctx_verify_fn)(void *, int, void *);
typedef int (*prpl_ssl_ctx_file_fn)(void *, const char *);
typedef int (*prpl_ssl_ctx_key_fn)(void *, const char *, int);
typedef void *(*prpl_ssl_new_fn)(void *);
typedef void (*prpl_ssl_free_fn)(void *);
typedef int (*prpl_ssl_set_fd_fn)(void *, int);
typedef int (*prpl_ssl_int_fn)(void *);
typedef int (*prpl_ssl_set1_host_fn)(void *, const char *);
typedef long (*prpl_ssl_ctrl_fn)(void *, int, long, void *);
typedef int (*prpl_ssl_read_fn)(void *, void *, int);
typedef int (*prpl_ssl_write_fn)(void *, const void *, int);

typedef struct {
    bool tried;
    bool ok;
    prpl_ssl_method_fn client_method;
    prpl_ssl_method_fn server_method;
    prpl_ssl_ctx_new_fn ctx_new;
    prpl_ssl_ctx_free_fn ctx_free;
    prpl_ssl_ctx_int_fn ctx_default_paths;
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
    prpl_ssl_ctrl_fn ssl_ctrl;
    prpl_ssl_read_fn ssl_read;
    prpl_ssl_write_fn ssl_write;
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
    *(void **)&g_prpl_tls.ssl_ctrl = prpl_tls_sym(h, "SSL_ctrl");
    *(void **)&g_prpl_tls.ssl_read = prpl_tls_sym(h, "SSL_read");
    *(void **)&g_prpl_tls.ssl_write = prpl_tls_sym(h, "SSL_write");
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

static bool prpl_tls_client_open(int fd, const char *host, void **ssl_out, void **ctx_out) {
    if (!prpl_tls_init())
        return false;
    void *ctx = g_prpl_tls.ctx_new(g_prpl_tls.client_method());
    if (!ctx)
        return false;
    if (g_prpl_tls.ctx_default_paths)
        g_prpl_tls.ctx_default_paths(ctx);
    if (g_prpl_tls.ctx_set_verify)
        g_prpl_tls.ctx_set_verify(ctx, 1 /* SSL_VERIFY_PEER */, NULL);
    void *ssl = g_prpl_tls.ssl_new(ctx);
    if (!ssl) {
        g_prpl_tls.ctx_free(ctx);
        return false;
    }
    if (g_prpl_tls.ssl_ctrl)
        g_prpl_tls.ssl_ctrl(ssl, 55 /* SSL_CTRL_SET_TLSEXT_HOSTNAME */, 0, (void *)host);
    if (g_prpl_tls.ssl_set1_host(ssl, host) != 1 || !g_prpl_tls.ssl_set_fd(ssl, fd) ||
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
        if (n <= 0)
            return false;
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
    size_t len = strlen(pem);
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, pem + off, len - off);
        if (n <= 0) {
            close(fd);
            unlink(path_out);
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
    if (!ctx || g_prpl_tls.ctx_use_cert_chain(ctx, cert_file) != 1)
        return false;
    if (g_prpl_tls.ctx_use_privkey(ctx, key_file, 1 /* SSL_FILETYPE_PEM */) != 1)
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
    if (tmp_cert[0])
        unlink(tmp_cert);
    if (tmp_key[0])
        unlink(tmp_key);
    if (!ok && ctx) {
        g_prpl_tls.ctx_free(ctx);
        return NULL;
    }
    return ctx;
}

static bool prpl_tls_read_request(void *ssl, char *buf, size_t cap, size_t *out_len) {
    size_t len = 0;
    while (len + 1u < cap) {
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

static bool prpl_tls_dispatch_buf(void *ssl, int cfd, prpl_val_t handler, const char *buf,
                                  size_t len) {
    prpl_http_input in = {0};
    const char *sep = strstr(buf, "\r\n\r\n");
    size_t hlen = sep ? (size_t)(sep - buf) + 4u : len;
    if (hlen >= sizeof(in.bytes))
        return false;
    memcpy(in.bytes, buf, hlen);
    in.bytes[hlen] = '\0';
    in.header = hlen;
    in.size = hlen;
    prpl_val_t req = prpl_http_request(&in, pv_text(sep ? sep + 4u : ""));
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

static char *prpl_tls_read_pipe(int fd, size_t *out_len) {
    size_t cap = 8192u, len = 0;
    char *buf = malloc(cap);
    while (buf) {
        if (len + 4096u > cap) {
            size_t next = cap * 2u;
            if (next > 4u * 1024u * 1024u)
                break;
            char *grown = realloc(buf, next);
            if (!grown) {
                free(buf);
                return NULL;
            }
            buf = grown;
            cap = next;
        }
        ssize_t n = read(fd, buf + len, cap - len - 1u);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            break;
        len += (size_t)n;
    }
    *out_len = len;
    return buf;
}

static void prpl_tls_write_pipe(int fd, const char *wire, size_t wlen) {
    size_t off = 0;
    while (off < wlen) {
        ssize_t n = write(fd, wire + off, wlen - off);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            break;
        off += (size_t)n;
    }
    close(fd);
}

static char *prpl_tls_sclient_exec(const char *host, const char *port, const char *wire,
                                   size_t wlen, size_t *out_len) {
    int in_p[2], out_p[2];
    if (pipe(in_p) < 0)
        return NULL;
    if (pipe(out_p) < 0) {
        close(in_p[0]);
        close(in_p[1]);
        return NULL;
    }
    char target[280];
    snprintf(target, sizeof(target), "%s:%s", host, port);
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
        execlp("openssl", "openssl", "s_client", "-quiet", "-no_ign_eof", "-verify_return_error",
               "-verify_hostname", host, "-servername", host, "-connect", target, (char *)NULL);
        _exit(127);
    }
    close(in_p[0]);
    close(out_p[1]);
    if (pid < 0) {
        close(in_p[1]);
        close(out_p[0]);
        return NULL;
    }
    prpl_tls_write_pipe(in_p[1], wire, wlen);
    size_t len = 0;
    char *buf = prpl_tls_read_pipe(out_p[0], &len);
    close(out_p[0]);
    int status = 0;
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
    }
    if (!buf || !len || !WIFEXITED(status) || WEXITSTATUS(status) != 0) {
        free(buf);
        return NULL;
    }
    buf[len] = '\0';
    *out_len = len;
    return buf;
}

static void prpl_tls_dispatch_pipe(int write_fd, prpl_val_t handler, const char *buf, size_t len) {
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_http_input in = {0};
    const char *sep = strstr(buf, "\r\n\r\n");
    size_t hlen = sep ? (size_t)(sep - buf) + 4u : len;
    if (hlen < sizeof(in.bytes)) {
        memcpy(in.bytes, buf, hlen);
        in.bytes[hlen] = '\0';
        in.header = hlen;
        in.size = hlen;
        prpl_val_t req = prpl_http_request(&in, pv_text(sep ? sep + 4u : ""));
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

static int prpl_tls_sserver_once(const char *addr, const char *cert, const char *key,
                                 prpl_val_t handler) {
    int in_p[2], out_p[2];
    if (pipe(in_p) < 0)
        return -1;
    if (pipe(out_p) < 0) {
        close(in_p[0]);
        close(in_p[1]);
        return -1;
    }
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
        execlp("openssl", "openssl", "s_server", "-accept", addr, "-cert", cert, "-key", key,
               "-quiet", "-naccept", "1", (char *)NULL);
        _exit(127);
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
    int st = 0;
    waitpid(pid, &st, 0);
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
        if (tmp_cert[0])
            unlink(tmp_cert);
        if (tmp_key[0])
            unlink(tmp_key);
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    }
    int64_t served = 0;
    while (maximum <= 0 || served < maximum) {
        int rc = prpl_tls_sserver_once(addr, cert, key, handler);
        if (rc < 0)
            break;
        served += rc;
    }
    if (tmp_cert[0])
        unlink(tmp_cert);
    if (tmp_key[0])
        unlink(tmp_key);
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
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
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
        if (prpl_tls_handle_conn(ctx, cfd, handler))
            served++;
    }
    close(srv);
    g_prpl_tls.ctx_free(ctx);
    return pv_int(served);
}
#endif
