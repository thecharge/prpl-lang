/* Complete std/os operations with async reactor pipe waits (fail-closed on WASM/no_std). */

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <sys/resource.h>
#ifdef __linux__
#include <sys/syscall.h>
#endif
#include <time.h>
extern char **environ;

static bool prpl_os_wait_readable(int fd, int64_t deadline_ns) {
    int64_t rem_ms = 2000;
    if (deadline_ns > 0) {
        int64_t now = pv_monotonic_now_ns();
        if (now >= deadline_ns)
            return false;
        rem_ms = (deadline_ns - now) / INT64_C(1000000) + 1;
        if (rem_ms > INT_MAX)
            rem_ms = INT_MAX;
    }
#if PRPL_ASYNC_FIBERS
    return prpl_async_wait_fd(fd, EPOLLIN, rem_ms) || deadline_ns == 0;
#else
    struct pollfd pfd = {.fd = fd, .events = POLLIN};
    int pr = poll(&pfd, 1, (int)rem_ms);
    if (pr < 0 && errno != EINTR)
        return false;
    return pr > 0 || deadline_ns == 0;
#endif
}

static void prpl_os_drain_fd_deadline(int fd, prpl_sbuf_t *sb, int64_t deadline_ns,
                                      bool *timed_out) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags >= 0)
        (void)fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    char buf[4096];
    for (;;) {
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n > 0) {
            sb_append_n(sb, buf, (size_t)n);
            continue;
        }
        if (n == 0)
            break;
        if (errno == EINTR)
            continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            if (prpl_os_wait_readable(fd, deadline_ns))
                continue;
            if (deadline_ns > 0 && timed_out)
                *timed_out = true;
        }
        break;
    }
}

static void prpl_os_drain_fd(int fd, prpl_sbuf_t *sb, int64_t deadline_ns) {
    prpl_os_drain_fd_deadline(fd, sb, deadline_ns, NULL);
}

static void prpl_os_apply_child_opts(prpl_val_t opts) {
    if (opts.tag != PV_REC || !opts.as.rec)
        return;
    prpl_val_t cwd = pv_rec_get_field(opts, "cwd");
    if (cwd.tag == PV_TEXT && cwd.as.s && cwd.as.s[0])
        (void)chdir(cwd.as.s);
    prpl_val_t env = pv_rec_get_field(opts, "env");
    if (env.tag == PV_REC && env.as.rec) {
        for (int64_t i = 0; i < env.as.rec->len; ++i) {
            const char *k = env.as.rec->entries[i].key;
            if (k && k[0])
                (void)setenv(k, pv_to_str(env.as.rec->entries[i].val), 1);
        }
    }
}

static void prpl_os_close_pair(int p[2]) {
    if (p[0] >= 0)
        close(p[0]);
    if (p[1] >= 0)
        close(p[1]);
}

static void prpl_os_write_stdin(int fd, prpl_val_t in_val) {
    const char *s = pv_to_str(in_val);
    size_t slen = strlen(s), w = 0u;
    while (w < slen) {
        ssize_t r = write(fd, s + w, slen - w);
        if (r <= 0)
            break;
        w += (size_t)r;
    }
    close(fd);
}

static prpl_val_t prpl_os_make_run_rec(int exit_code, const char *out_s, const char *err_s) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "exit", pv_int((int64_t)exit_code));
    pv_rec_set_mut(rec.as.rec, "stdout", pv_text(out_s ? out_s : ""));
    pv_rec_set_mut(rec.as.rec, "stderr", pv_text(err_s ? err_s : ""));
    return rec;
}

static char **prpl_os_build_argv(int argc, const prpl_val_t *argv) {
    const char *cmd = argc >= 1 ? pv_to_str(argv[0]) : "";
    int64_t n = (argc >= 2 && argv[1].tag == PV_LIST && argv[1].as.list) ? argv[1].as.list->len : 0;
    if (n < 0)
        n = 0;
    size_t count = (size_t)n;
    if (count > (SIZE_MAX / sizeof(char *)) - 2u)
        return NULL;
    char **exec_argv = (char **)prpl_rt_alloc_raw((count + 2u) * sizeof(char *));
    if (!exec_argv)
        return NULL;
    exec_argv[0] = (char *)cmd;
    for (int64_t i = 0; i < n; ++i)
        exec_argv[i + 1] = (char *)pv_to_str(pv_at(argv[1].as.list, i));
    exec_argv[n + 1] = NULL;
    return exec_argv;
}

static int prpl_os_wait_child(pid_t pid) {
    if (pid <= 0)
        return -1;
    int status = 0;
    pid_t wr;
    do {
        wr = waitpid(pid, &status, 0);
    } while (wr < 0 && errno == EINTR);
    return (wr > 0 && WIFEXITED(status)) ? WEXITSTATUS(status) : -1;
}

static int prpl_os_wait_with_deadline(pid_t pid, bool timed_out, int64_t deadline) {
    if (pid <= 0)
        return -1;
    if (deadline <= 0)
        return prpl_os_wait_child(pid);
    for (;;) {
        int status = 0;
        pid_t wr = waitpid(pid, &status, WNOHANG);
        if (wr > 0)
            return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
        if (wr < 0 && errno != EINTR)
            return -1;
        if (timed_out || pv_monotonic_now_ns() >= deadline) {
            (void)kill(pid, SIGKILL);
            return prpl_os_wait_child(pid);
        }
        struct timespec ts = {.tv_sec = 0, .tv_nsec = 5000000};
        (void)nanosleep(&ts, NULL);
    }
}

static void prpl_os_child_close_fds(void) {
#if defined(__linux__) && defined(SYS_close_range)
    if (syscall(SYS_close_range, 3u, ~0u, 0u) == 0)
        return;
#endif
    long max_fd = 1024;
    struct rlimit rl;
    if (getrlimit(RLIMIT_NOFILE, &rl) == 0 && rl.rlim_cur != RLIM_INFINITY && rl.rlim_cur > 0) {
        max_fd = (rl.rlim_cur > 65536u) ? 65536L : (long)rl.rlim_cur;
    } else {
        long sc = sysconf(_SC_OPEN_MAX);
        if (sc > 0)
            max_fd = (sc > 65536L) ? 65536L : sc;
    }
    for (long fd = 3; fd < max_fd; ++fd)
        close((int)fd);
}

static void prpl_os_exec_child(int out_p[2], int err_p[2], int in_p[2], bool has_in,
                               prpl_val_t opts, char **exec_argv) {
    close(out_p[0]);
    close(err_p[0]);
    (void)dup2(out_p[1], STDOUT_FILENO);
    (void)dup2(err_p[1], STDERR_FILENO);
    close(out_p[1]);
    close(err_p[1]);
    if (has_in) {
        close(in_p[1]);
        (void)dup2(in_p[0], STDIN_FILENO);
        close(in_p[0]);
    }
    prpl_os_child_close_fds();
    prpl_os_apply_child_opts(opts);
    execvp(exec_argv[0], exec_argv);
    _exit(127);
}

static int64_t prpl_os_deadline_ns(prpl_val_t opts) {
    prpl_val_t tv = (opts.tag == PV_REC) ? pv_rec_get_field(opts, "timeout_ms") : pv_null();
    if (tv.tag != PV_INT || tv.as.i <= 0)
        return 0;
    int64_t now = pv_monotonic_now_ns();
    int64_t max_ms = (INT64_MAX - now) / INT64_C(1000000);
    int64_t ms = tv.as.i > max_ms ? max_ms : tv.as.i;
    return now + ms * INT64_C(1000000);
}

static prpl_val_t prpl_os_run_opts_host(int argc, const prpl_val_t *argv) {
    prpl_val_t opts = argc >= 3 ? argv[2] : pv_null();
    char **exec_argv = prpl_os_build_argv(argc, argv);
    if (!exec_argv)
        return prpl_os_make_run_rec(-1, "", "argv allocation failed");
    int out_p[2] = {-1, -1}, err_p[2] = {-1, -1}, in_p[2] = {-1, -1};
    prpl_val_t in_val = (opts.tag == PV_REC) ? pv_rec_get_field(opts, "stdin") : pv_null();
    bool has_in = (in_val.tag != PV_NULL);
    if (pipe(out_p) != 0 || pipe(err_p) != 0 || (has_in && pipe(in_p) != 0)) {
        prpl_os_close_pair(out_p);
        prpl_os_close_pair(err_p);
        prpl_os_close_pair(in_p);
        return prpl_os_make_run_rec(-1, "", "pipe failed");
    }
    pid_t pid = fork();
    if (pid == 0)
        prpl_os_exec_child(out_p, err_p, in_p, has_in, opts, exec_argv);
    if (pid < 0) {
        prpl_os_close_pair(out_p);
        prpl_os_close_pair(err_p);
        prpl_os_close_pair(in_p);
        return prpl_os_make_run_rec(-1, "", "fork failed");
    }
    close(out_p[1]);
    close(err_p[1]);
    if (has_in) {
        close(in_p[0]);
        prpl_os_write_stdin(in_p[1], in_val);
    }
    int64_t deadline = prpl_os_deadline_ns(opts);
    bool timed_out = false;
    prpl_sbuf_t out_sb = {0}, err_sb = {0};
    prpl_os_drain_fd_deadline(out_p[0], &out_sb, deadline, &timed_out);
    prpl_os_drain_fd_deadline(err_p[0], &err_sb, deadline, &timed_out);
    close(out_p[0]);
    close(err_p[0]);
    int code = prpl_os_wait_with_deadline(pid, timed_out, deadline);
    return prpl_os_make_run_rec(code, out_sb.data, err_sb.data);
}

static prpl_val_t prpl_os_env_all_host(void) {
    prpl_val_t rec = pv_rec_new();
    if (!environ)
        return rec;
    for (char **ep = environ; *ep; ++ep) {
        const char *eq = strchr(*ep, '=');
        if (!eq || eq == *ep)
            continue;
        size_t klen = (size_t)(eq - *ep);
        char *key = (char *)prpl_rt_alloc(klen + 1u);
        memcpy(key, *ep, klen);
        key[klen] = '\0';
        pv_rec_set_mut(rec.as.rec, key, pv_text(prpl_rt_strdup(eq + 1)));
    }
    return rec;
}

static const char *prpl_os_platform_str(void) {
#if defined(__APPLE__)
    return "macos";
#elif defined(__linux__)
    return "linux";
#elif defined(_WIN32)
    return "windows";
#else
    return "unix";
#endif
}

static const char *prpl_os_arch_str(void) {
#if defined(__x86_64__) || defined(_M_X64)
    return "x86_64";
#elif defined(__aarch64__) || defined(_M_ARM64)
    return "aarch64";
#elif defined(__riscv) && __riscv_xlen == 64
    return "riscv64";
#elif defined(__arm__)
    return "arm";
#else
    return "unknown";
#endif
}

static prpl_val_t pv_std_os_args_host(void) {
    prpl_val_t list = pv_list_new();
#if defined(__linux__)
    FILE *fp = fopen("/proc/self/cmdline", "rb");
    if (fp) {
        prpl_sbuf_t cur = {0};
        int ch, idx = 0;
        while ((ch = fgetc(fp)) != EOF) {
            if (ch == '\0') {
                if (idx > 0)
                    pv_list_push_mut(list.as.list, pv_text(cur.data ? cur.data : ""));
                cur = (prpl_sbuf_t){0};
                idx++;
            } else {
                char c = (char)ch;
                sb_append_n(&cur, &c, 1u);
            }
        }
        fclose(fp);
    }
#endif
    return list;
}

static prpl_val_t pv_std_os_info_host(const char *method, bool *handled) {
    *handled = true;
    if (!strcmp(method, "pid"))
        return pv_int((int64_t)getpid());
    if (!strcmp(method, "ppid"))
        return pv_int((int64_t)getppid());
    if (!strcmp(method, "uid"))
        return pv_int((int64_t)getuid());
    if (!strcmp(method, "gid"))
        return pv_int((int64_t)getgid());
    if (!strcmp(method, "platform"))
        return pv_text(prpl_os_platform_str());
    if (!strcmp(method, "arch"))
        return pv_text(prpl_os_arch_str());
    if (!strcmp(method, "cpu_count")) {
        long n = sysconf(_SC_NPROCESSORS_ONLN);
        return pv_int(n > 0 ? (int64_t)n : 1);
    }
    if (!strcmp(method, "hostname")) {
        char buf[256];
        if (gethostname(buf, sizeof(buf) - 1u) == 0) {
            buf[sizeof(buf) - 1u] = '\0';
            return pv_text(prpl_rt_strdup(buf));
        }
        return pv_text("localhost");
    }
    if (!strcmp(method, "cwd")) {
        char buf[4096];
        return getcwd(buf, sizeof(buf)) ? pv_text(prpl_rt_strdup(buf))
                                        : pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    }
    if (!strcmp(method, "args"))
        return pv_std_os_args_host();
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_os_stdin_read_bytes(int64_t want) {
    prpl_val_t list = pv_list_new();
    uint8_t buf[4096];
    while (want > 0) {
        size_t chunk = (uint64_t)want > sizeof(buf) ? sizeof(buf) : (size_t)want;
        size_t n = fread(buf, 1u, chunk, stdin);
        for (size_t i = 0u; i < n; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)buf[i]));
        if (n < chunk)
            break;
        want -= (int64_t)n;
    }
    return list;
}

static prpl_val_t pv_std_os_stdio_host(const char *method, int argc, const prpl_val_t *argv,
                                       bool *handled) {
    *handled = true;
    if (!strcmp(method, "stdout_write") && argc >= 1) {
        const char *s = pv_to_str(argv[0]);
        (void)fwrite(s, 1u, strlen(s), stdout);
        fflush(stdout);
        return pv_null();
    }
    if (!strcmp(method, "stderr_write") && argc >= 1) {
        const char *s = pv_to_str(argv[0]);
        (void)fwrite(s, 1u, strlen(s), stderr);
        fflush(stderr);
        return pv_null();
    }
    if (!strcmp(method, "stdin_read_all")) {
        prpl_sbuf_t sb = {0};
        char buf[4096];
        size_t n;
        while ((n = fread(buf, 1u, sizeof(buf), stdin)) > 0u)
            sb_append_n(&sb, buf, n);
        return pv_text(sb.data ? sb.data : "");
    }
    if (!strcmp(method, "stdin_read_bytes")) {
        int64_t want = (argc >= 1 && argv[0].tag == PV_INT && argv[0].as.i > 0) ? argv[0].as.i : 0;
        return pv_os_stdin_read_bytes(want);
    }
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_os_env_host(const char *method, int argc, const prpl_val_t *argv,
                                     bool *handled) {
    *handled = true;
    if (!strcmp(method, "env")) {
        const char *ev = argc >= 1 ? getenv(pv_to_str(argv[0])) : NULL;
        return ev ? pv_text(prpl_rt_strdup(ev)) : pv_null();
    }
    if (!strcmp(method, "env_all"))
        return prpl_os_env_all_host();
    if (!strcmp(method, "set_env") && argc >= 2) {
        (void)setenv(pv_to_str(argv[0]), pv_to_str(argv[1]), 1);
        return pv_null();
    }
    if (!strcmp(method, "unset_env") && argc >= 1) {
        (void)unsetenv(pv_to_str(argv[0]));
        return pv_null();
    }
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_os_ext_host(const char *method, int argc,
                                                     const prpl_val_t *argv) {
    bool handled = false;
    prpl_val_t info = pv_std_os_info_host(method, &handled);
    if (handled)
        return info;
    prpl_val_t io = pv_std_os_stdio_host(method, argc, argv, &handled);
    if (handled)
        return io;
    prpl_val_t ev = pv_std_os_env_host(method, argc, argv, &handled);
    if (handled)
        return ev;
    if (!strcmp(method, "chdir") && argc >= 1)
        return chdir(pv_to_str(argv[0])) == 0 ? pv_bool(true)
                                              : pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    if (!strcmp(method, "exit"))
        exit((argc >= 1 && argv[0].tag == PV_INT) ? (int)argv[0].as.i : 0);
    if (!strcmp(method, "run_opts") && argc >= 1)
        return prpl_os_run_opts_host(argc, argv);
    return pv_null();
}
#endif
