

#ifdef PRPL_ENABLE_HTTP
static prpl_val_t prpl_http_get(prpl_val_t address, int line) {
    (void)line;
    const char *url = pv_to_str(address);
    const prpl_val_t *mock = pv_record_lookup(g_prpl_http_mocks, url);
    if (mock)
        return pv_clone(*mock);
#ifdef PRPL_UNIT_TEST
    const char *test = getenv(PRPL_ENV_TEST_NAME);
    int size = snprintf(NULL, 0, PRPL_MSG_UNIT_HTTP_GET, test ? test : "", url);
    if (size >= 0) {
        char *message = prpl_rt_alloc((size_t)size + 1);
        snprintf(message, (size_t)size + 1, PRPL_MSG_UNIT_HTTP_GET, test ? test : "", url);
        prpl_fault(PRPL_CODE_F007, message, line);
    } else {
        prpl_fault(PRPL_CODE_F007, PRPL_MSG_UNIT_HTTP, line);
    }
    return pv_null();
#endif
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    return prpl_http_get_live(url);
#else
    return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
#endif
}

static prpl_val_t prpl_serve_args(int argc, const prpl_val_t *argv, prpl_wire_schema schema) {
    (void)schema;
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    int64_t max_req = (argc >= 3 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
    prpl_http_limits limits = {
        .body = PRPL_HTTP_BODY, .chunk = PRPL_STREAM_CHUNK, .schema = schema};
    if (argc > 4 || (argc == 4 && !prpl_http_options(&limits, argv[3])))
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    if (limits.resp)
        return pv_std_resp_serve(pv_to_str(argv[0]), argv[1], max_req);
    return pv_std_http_serve(pv_to_str(argv[0]), argv[1], max_req, limits);
#else
    (void)argc;
    (void)argv;
    return pv_err("HttpError", PRPL_MSG_HTTP_SERVE_IS_UNAVAILABLE_ON_THIS_TARGET);
#endif
}

static prpl_val_t pv_std_http_builder(const char *method, int argc, const prpl_val_t *argv,
                                      bool *handled) {
    *handled = true;
    if (strcmp(method, "json") == 0)
        return prpl_http_json(argc, argv);
    if (strcmp(method, "text") == 0)
        return prpl_http_text(argc, argv);
    if (strcmp(method, "sse") == 0)
        return prpl_http_sse(argc, argv);
    if (strcmp(method, "stream") == 0)
        return prpl_http_stream(argc, argv);
    if (strcmp(method, "params") == 0)
        return prpl_http_params_extract(argc >= 1 ? pv_to_str(argv[0]) : "",
                                        argc >= 2 ? pv_to_str(argv[1]) : "");
    if (strcmp(method, "with_params") == 0)
        return prpl_http_with_params(argc, argv);
    if (strcmp(method, "app") == 0 || strcmp(method, "openapi") == 0)
        return pv_null();
    *handled = false;
    return pv_null();
}

static prpl_val_t prpl_http_send_method(const char *verb, int argc, const prpl_val_t *argv) {
    const char *url = argc >= 1 ? pv_to_str(argv[0]) : "";
    const prpl_val_t *mock = pv_record_lookup(g_prpl_http_mocks, url);
    if (mock)
        return pv_clone(*mock);
#ifdef PRPL_UNIT_TEST
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_UNIT_HTTP, g_prpl_allocation_line);
    return pv_null();
#endif
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    const char *body = argc >= 2 ? pv_to_str(argv[1]) : NULL;
    return prpl_http_request_live(verb, url, pv_null(), body, 5000);
#else
    (void)verb;
    (void)argc;
    (void)argv;
    return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
#endif
}

static prpl_val_t prpl_http_custom_request(prpl_val_t opts) {
    if (opts.tag != PV_REC || !opts.as.rec)
        return pv_err("HttpError", PRPL_MSG_HTTP_INVALID_LIMITS);
    prpl_val_t uv = pv_rec_get_field(opts, "url");
    const char *url = uv.tag == PV_TEXT && uv.as.s ? uv.as.s : "";
    const prpl_val_t *mock = pv_record_lookup(g_prpl_http_mocks, url);
    if (mock)
        return pv_clone(*mock);
#ifdef PRPL_UNIT_TEST
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_UNIT_HTTP, g_prpl_allocation_line);
    return pv_null();
#endif
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    prpl_val_t mv = pv_rec_get_field(opts, "method");
    const char *verb = (mv.tag == PV_TEXT && mv.as.s && mv.as.s[0]) ? mv.as.s : "GET";
    prpl_val_t bv = pv_rec_get_field(opts, "body");
    const char *body = bv.tag != PV_NULL ? pv_to_str(bv) : NULL;
    prpl_val_t hv = pv_rec_get_field(opts, "headers");
    prpl_val_t tv = pv_rec_get_field(opts, "timeout_ms");
    int64_t timeout = (tv.tag == PV_INT && tv.as.i > 0) ? tv.as.i : 5000;
    return prpl_http_request_live(verb, url, hv, body, timeout);
#else
    return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
#endif
}

static prpl_val_t prpl_http_fetch_dispatch(int argc, const prpl_val_t *argv, bool stream) {
    const char *url = argc >= 1 ? pv_to_str(argv[0]) : "";
    const prpl_val_t *mock = pv_record_lookup(g_prpl_http_mocks, url);
    if (mock)
        return pv_clone(*mock);
#ifdef PRPL_UNIT_TEST
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_UNIT_HTTP, g_prpl_allocation_line);
    return pv_null();
#endif
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    prpl_val_t init = argc >= 2 ? argv[1] : pv_null();
    return stream ? prpl_http_fetch_stream_live(url, init) : prpl_http_fetch_live(url, init);
#else
    (void)stream;
    return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_HTTP_CLIENT_UNAVAILABLE);
#endif
}

static const char *prpl_http_verb_for(const char *method) {
    if (!strcmp(method, "post"))
        return "POST";
    if (!strcmp(method, "put"))
        return "PUT";
    if (!strcmp(method, "patch"))
        return "PATCH";
    if (!strcmp(method, "head"))
        return "HEAD";
    if (!strcmp(method, "options"))
        return "OPTIONS";
    if (!strcmp(method, "delete"))
        return "DELETE";
    return NULL;
}

static prpl_val_t pv_std_http_client(const char *method, int argc, const prpl_val_t *argv,
                                     bool *handled) {
    *handled = true;
    const char *verb = prpl_http_verb_for(method);
    if (verb && argc >= 1)
        return prpl_http_send_method(verb, argc, argv);
    if (strcmp(method, "request") == 0 && argc >= 1)
        return prpl_http_custom_request(argv[0]);
    if (strcmp(method, "fetch") == 0 && argc >= 1)
        return prpl_http_fetch_dispatch(argc, argv, false);
    if (strcmp(method, "fetch_stream") == 0 && argc >= 1)
        return prpl_http_fetch_dispatch(argc, argv, true);
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_http_server(const char *method, int argc, const prpl_val_t *argv,
                                     bool *handled) {
    *handled = true;
    if (strcmp(method, "serve") == 0 && argc >= 2)
        return prpl_serve_args(argc, argv, (prpl_wire_schema){0});
    if (strcmp(method, "serve_tls") == 0 && argc >= 3) {
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
        int64_t max_req = (argc >= 4 && argv[3].tag == PV_INT) ? argv[3].as.i : 0;
        return pv_std_http_serve_tls(pv_to_str(argv[0]), argv[1], argv[2], max_req);
#else
        return pv_err("HttpError", PRPL_MSG_HTTP_SERVE_IS_UNAVAILABLE_ON_THIS_TARGET);
#endif
    }
    if (strcmp(method, "serve_fixed") == 0) {
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
        if (argc != 3 || argv[0].tag != PV_INT || argv[1].tag != PV_TEXT || argv[2].tag != PV_TEXT)
            return pv_err("HttpError", PRPL_MSG_SERVE_FIXED_ARGUMENTS);
        fx_serve(argv[0].as.i, argv[1].as.s, argv[2].as.s);
        return pv_err("HttpError", PRPL_MSG_FIXED_LISTENER_FAILED);
#else
        return pv_err("HttpError", PRPL_MSG_SERVE_FIXED_REQUIRES_NATIVE_LINUX);
#endif
    }
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_http(const char *method, int argc, const prpl_val_t *argv, int line) {
    (void)line;
    if (strcmp(method, "get") == 0 && argc >= 1)
        return prpl_http_get(argv[0], line);
    bool handled = false;
    prpl_val_t built = pv_std_http_builder(method, argc, argv, &handled);
    if (handled)
        return built;
    prpl_val_t url_ws = pv_std_http_url_ws(method, argc, argv, &handled);
    if (handled)
        return url_ws;
    prpl_val_t client = pv_std_http_client(method, argc, argv, &handled);
    if (handled)
        return client;
    prpl_val_t server = pv_std_http_server(method, argc, argv, &handled);
    if (handled)
        return server;
    prpl_val_t ext = pv_std_http_ext(method, argc, argv, &handled);
    if (handled)
        return ext;
    return pv_err("IoError", PRPL_MSG_UNSUPPORTED_HTTP_METHOD);
}
#else
static prpl_val_t pv_std_http(const char *method, int argc, const prpl_val_t *argv, int line) {
    (void)line;
    (void)method;
    (void)argc;
    (void)argv;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    (void)prpl_run_lanes;
    (void)prpl_dispatch_depth;
    (void)prpl_request_readers;
    (void)prpl_in_maintenance;
#endif
    return pv_err("IoError", PRPL_MSG_UNSUPPORTED_HTTP_METHOD);
}
#endif

#if defined(PRPL_ENABLE_DB)
static prpl_val_t pv_std_db_ext(const char *method, int argc, const prpl_val_t *argv, bool *done) {
    *done = true;
    if (strcmp(method, "redis") == 0 && argc >= 2 && argv[1].tag == PV_LIST)
        return prpl_redis_run(pv_to_str(argv[0]), argv[1].as.list);
    if (strcmp(method, "copy_in") == 0 && argc >= 3)
        return prpl_pg_copy_in(pv_to_str(argv[0]), pv_to_str(argv[1]), pv_to_str(argv[2]));
    if (strcmp(method, "listen") == 0 && argc >= 2) {
        int64_t tms = (argc >= 3 && argv[2].tag == PV_INT) ? argv[2].as.i : 500;
        return prpl_pg_listen(pv_to_str(argv[0]), pv_to_str(argv[1]), tms);
    }
    if (strcmp(method, "notify") == 0 && argc >= 3) {
        prpl_val_t plist = pv_list_new();
        pv_list_push_mut(plist.as.list, pv_text(prpl_rt_strdup(pv_to_str(argv[1]))));
        pv_list_push_mut(plist.as.list, pv_text(prpl_rt_strdup(pv_to_str(argv[2]))));
        return prpl_pg_run(pv_to_str(argv[0]), "SELECT pg_notify($1, $2)", plist.as.list, false);
    }
    *done = false;
    return pv_null();
}
#endif

static prpl_val_t pv_std_db(const char *method, int argc, const prpl_val_t *argv) {
#if defined(PRPL_ENABLE_DB)
    bool done = false;
    prpl_val_t ext = pv_std_db_ext(method, argc, argv, &done);
    if (done)
        return ext;
    if ((strcmp(method, "query") == 0 || strcmp(method, "query_with") == 0 ||
         strcmp(method, "exec") == 0) &&
        argc >= 2) {
        const prpl_vlist_t *params = (argc >= 3 && argv[2].tag == PV_LIST) ? argv[2].as.list : NULL;
        return prpl_pg_run(pv_to_str(argv[0]), pv_to_str(argv[1]), params,
                           strcmp(method, "exec") != 0);
    }
#else
    (void)method;
    (void)argc;
    (void)argv;
#endif
    return pv_err(PRPL_MSG_UNIMPLEMENTED_ERROR, PRPL_MSG_DB_DRIVER_UNAVAILABLE);
}

static prpl_val_t prpl_test_tempdir(void) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) ||              \
    (!defined(__unix__) && !defined(__APPLE__))
    return pv_err("IoError", PRPL_MSG_CANNOT_CREATE_TEMP_DIRECTORY);
#else
    const char *root = getenv(PRPL_ENV_TMPDIR);
#ifdef P_tmpdir
    if (!root || !*root)
        root = P_tmpdir;
#endif
    if (!root || !*root)
        root = ".";
    const char suffix[] = "/prpl_td_XXXXXX";
    size_t len = strlen(root);
    prpl_temp_dir_t *dir = malloc(sizeof(*dir) + len + sizeof suffix);
    if (!dir)
        return pv_err("IoError", PRPL_MSG_CANNOT_CREATE_TEMP_DIRECTORY);
    char *tmpl = dir->path;
    memcpy(tmpl, root, len);
    memcpy(tmpl + len, suffix, sizeof suffix);
#if defined(__APPLE__)
    extern char *mkdtemp(char *);
#endif
    char *made = mkdtemp(tmpl);
    if (!made) {
        free(dir);
        return pv_err("IoError", PRPL_MSG_CANNOT_CREATE_TEMP_DIRECTORY);
    }
    dir->next = prpl_temp_dirs;
    prpl_temp_dirs = dir;
    return pv_text(prpl_rt_strdup(made));
#endif
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    (defined(__unix__) || defined(__APPLE__))
static int prpl_open_cloexec_pipe(int pfd[2]) {
#if defined(__linux__)
    if (pipe(pfd) != 0)
        return -1;
    (void)fcntl(pfd[0], F_SETFD, FD_CLOEXEC);
    (void)fcntl(pfd[1], F_SETFD, FD_CLOEXEC);
    return 0;
#else
    if (pipe(pfd) != 0)
        return -1;
    (void)fcntl(pfd[0], F_SETFD, FD_CLOEXEC);
    (void)fcntl(pfd[1], F_SETFD, FD_CLOEXEC);
    return 0;
#endif
}

static int prpl_test_capture(char **exec_argv, prpl_sbuf_t *out_sb) {
    int pfd[2] = {-1, -1};
    int exit_code = 1;

    if (prpl_open_cloexec_pipe(pfd) == 0) {
        pid_t pid = fork();
        if (pid == 0) {
            close(pfd[0]);
            (void)dup2(pfd[1], STDOUT_FILENO);
            close(pfd[1]);
            execvp(exec_argv[0], exec_argv);
            _exit(127);
        } else if (pid > 0) {
            close(pfd[1]);
            prpl_os_drain_fd(pfd[0], out_sb, 0);
            close(pfd[0]);
            int wstatus = 0;
            pid_t wr;
            do {
                wr = waitpid(pid, &wstatus, 0);
            } while (wr < 0 && errno == EINTR);
            if (wr > 0 && WIFEXITED(wstatus))
                exit_code = WEXITSTATUS(wstatus);
        } else {
            close(pfd[0]);
            close(pfd[1]);
        }
    }
    return exit_code;
}
#endif

/* A trial sends a complete request to the parent. Only the parent can
 * approve a snapshot or launch another PRPL program for an e2e test. */
#ifdef PRPL_TEST_RUNNER
static bool prpl_test_publish(const char *label, uint64_t len, const char *got, size_t size) {
    const char *path = getenv(PRPL_ENV_TEST_REQUEST);
    const char *staging = getenv(PRPL_ENV_TEST_STAGING);
    if (!path || !staging)
        return false;
    FILE *fp = fopen(staging, "wb");
    if (!fp)
        return false;
    bool complete = fwrite(&len, sizeof(len), 1, fp) == 1 &&
                    (!label || fwrite(label, 1, (size_t)len, fp) == (size_t)len) &&
                    fwrite(got, 1, size, fp) == size;
    return fclose(fp) == 0 && complete && rename(staging, path) == 0;
}

static bool prpl_test_request(int argc, const prpl_val_t *argv) {
    const char *got = pv_to_str(argv[0]);
    const char *label = argc > 1 ? pv_to_str(argv[1]) : NULL;
    uint64_t len =
        label ? (argv[1].tag == PV_TEXT ? pv_text_bytes(argv[1]) : strlen(label)) : UINT64_MAX;
    size_t size = argv[0].tag == PV_TEXT ? pv_text_bytes(argv[0]) : strlen(got);
    return prpl_test_publish(label, len, got, size);
}

static prpl_val_t prpl_test_reply(void) {
    const char *staging = getenv(PRPL_ENV_TEST_STAGING);
    FILE *fp = staging ? fopen(staging, "rb") : NULL;
    if (fp) {
        prpl_sbuf_t data = {0};
        char block[4096];
        size_t count;
        while ((count = fread(block, 1, sizeof(block), fp)) != 0)
            sb_append_n(&data, block, count);
        bool failed = ferror(fp) != 0;
        if (fclose(fp) == 0 && !failed && data.data) {
            const char *cursor = data.data;
            prpl_val_t response = pv_json_parse_val_depth(&cursor, 0);
            if (response.tag == PV_REC && !*cursor)
                return response;
        }
    }
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_TEST_PROGRAM_IO, g_prpl_allocation_line);
    return pv_null();
}
#endif

static prpl_val_t prpl_test_run(int argc, const prpl_val_t *argv) {
#ifdef PRPL_TEST_RUNNER
    prpl_sbuf_t request = {0};
    sb_append(&request, "[");
    pv_json_fmt_into(&request, argv[0]);
    if (argc > 1) {
        sb_append(&request, ",");
        pv_json_fmt_into(&request, argv[1]);
    }
    sb_append(&request, "]");
    if (prpl_test_publish(NULL, UINT64_MAX - 1, request.data, request.len) && fgetc(stdin) == '1')
        return prpl_test_reply();
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_TEST_PROGRAM_IO, g_prpl_allocation_line);
#else
    (void)argc;
    (void)argv;
    prpl_fault(PRPL_CODE_F007, PRPL_MSG_TEST_PROGRAM_OUTSIDE, g_prpl_allocation_line);
#endif
    return pv_null();
}

static void prpl_test_snapshot(int argc, const prpl_val_t *argv, int line) {
#ifdef PRPL_TEST_RUNNER
    if (prpl_test_request(argc, argv)) {
        int verdict = fgetc(stdin);
        if (verdict == '1')
            return;
        if (verdict == '0') {
            prpl_fault(PRPL_CODE_F001, PRPL_MSG_SNAPSHOT_MISMATCH, line);
            return;
        }
    }
    prpl_fault(PRPL_CODE_F001, PRPL_MSG_SNAPSHOT_IO, line);
#else
    (void)argc;
    (void)argv;
    (void)line;
#endif
}

static prpl_val_t pv_std_testing(const char *method, int argc, const prpl_val_t *argv, int line) {
    bool down = !strcmp(method, "mock_down") && argc >= 1;
    if (down || (!strcmp(method, "mock") && argc >= 2)) {
        if (!g_prpl_http_mocks)
            g_prpl_http_mocks = pv_rec_alloc(4);
        prpl_val_t response;
        if (down) {
            response = pv_err("HttpError", PRPL_MSG_MOCK_DOWN);
        } else {
            response = pv_rec_new();
            pv_rec_set_mut(response.as.rec, "status", argc > 2 ? argv[2] : pv_int(200));
            pv_rec_set_mut(response.as.rec, "body", pv_text(pv_to_str(argv[1])));
            pv_rec_set_mut(response.as.rec, "url", argv[0]);
        }
        pv_rec_set_mut(g_prpl_http_mocks, pv_to_str(argv[0]), response);
        return pv_null();
    }
    if (!strcmp(method, "tempdir"))
        return prpl_test_tempdir();
    if (!strcmp(method, "run") && argc)
        return prpl_test_run(argc, argv);
    if (!strcmp(method, "snapshot") && argc)
        prpl_test_snapshot(argc, argv, line);
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_os(const char *method, int argc, const prpl_val_t *argv) {
    if (!strcmp(method, "run") && argc >= 1) {
#if defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) || defined(_WIN32) ||                \
    defined(__wasm__)
        (void)argv;
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int(-1));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(""));
        return rec;
#else
        const char *cmd = pv_to_str(argv[0]);
        int64_t n =
            (argc >= 2 && argv[1].tag == PV_LIST && argv[1].as.list) ? argv[1].as.list->len : 0;
        if (n < 0)
            n = 0;
        char **exec_argv = (char **)prpl_rt_alloc_raw(((size_t)n + 2u) * sizeof(char *));
        if (!exec_argv) {
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, "exit", pv_int(-1));
            pv_rec_set_mut(rec.as.rec, "stdout", pv_text(""));
            return rec;
        }
        size_t pos = 0;
        exec_argv[pos++] = (char *)cmd;
        for (int64_t i = 0; i < n; i++)
            exec_argv[pos++] = (char *)pv_to_str(pv_at(argv[1].as.list, i));
        exec_argv[pos] = NULL;
        prpl_sbuf_t out_sb = {0};
        int exit_code = prpl_test_capture(exec_argv, &out_sb);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int((int64_t)exit_code));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(out_sb.data ? out_sb.data : ""));
        return rec;
#endif
    }
#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32) &&             \
    !defined(__wasm__)
    return pv_std_os_ext_host(method, argc, argv);
#else
    return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
#endif
}

static int64_t pv_process_rss_bytes(void) {
#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    FILE *fp = fopen("/proc/self/statm", "rb");
    if (fp) {
        long long total_pg = 0, rss_pg = 0;
        int got = fscanf(fp, "%lld %lld", &total_pg, &rss_pg);
        fclose(fp);
        if (got == 2 && rss_pg >= 0) {
            long psz = sysconf(_SC_PAGESIZE);
            return (int64_t)rss_pg * (int64_t)(psz > 0 ? psz : 4096L);
        }
    }
#endif
    return g_prpl_mem ? g_prpl_mem->used : 0;
}

static int64_t pv_process_peak_rss_bytes(void) {
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    FILE *fp = fopen("/proc/self/status", "r");
    if (fp) {
        char line[256];
        int64_t kb = -1;
        while (fgets(line, sizeof(line), fp)) {
            if (strncmp(line, "VmHWM:", 6) == 0) {
                long long v = 0;
                if (sscanf(line + 6, "%lld", &v) == 1 && v >= 0)
                    kb = (int64_t)v;
                break;
            }
        }
        fclose(fp);
        if (kb >= 0)
            return kb * 1024LL;
    }
#endif
    return pv_process_rss_bytes();
}

static prpl_val_t pv_std_mem(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "rss_bytes") == 0)
        return pv_int(pv_process_rss_bytes());
    if (strcmp(method, "used") == 0)
        return pv_int(g_prpl_mem ? g_prpl_mem->used : 0);
    if (strcmp(method, "peak") == 0)
        return pv_int(pv_process_peak_rss_bytes());
    return pv_null();
}

static prpl_val_t pv_std_meta(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "version") == 0)
        return pv_text(PRPL_META_VERSION);
    if (strcmp(method, "author") == 0)
        return pv_text(PRPL_META_AUTHOR);
    if (strcmp(method, "about") == 0)
        return pv_text(PRPL_META_ABOUT);
    if (strcmp(method, "license") == 0)
        return pv_text(PRPL_META_LICENSE);
    if (strcmp(method, "git_rev") == 0)
        return pv_text(PRPL_META_GIT_REV);
    if (strcmp(method, "lock_sha256") == 0)
        return pv_text(PRPL_META_LOCK_SHA256);
    return pv_null();
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static uint64_t g_prpl_otel_trace_hi = 0u;
static uint64_t g_prpl_otel_trace_lo = 0u;
static uint64_t g_prpl_otel_node_salt = 0u;
static uint64_t g_prpl_otel_root_parent = 0u;
#include <stdatomic.h>
static _Atomic uint64_t g_prpl_otel_span_seq = 1u;
#if defined(__unix__) || defined(__APPLE__)
static pthread_mutex_t g_prpl_otel_writer = PTHREAD_MUTEX_INITIALIZER;
#endif
static int64_t g_prpl_otel_rss_peak = 0;
static const char *g_prpl_otel_out_path = "spans.jsonl";
static const char *g_prpl_otel_node_id = "local";
static const char *g_prpl_otel_transport = "local";
static char *g_prpl_otel_buf = NULL;
static size_t g_prpl_otel_buf_len = 0u;
static bool g_prpl_otel_file_opened = false;
static FILE *g_prpl_otel_fp = NULL;
#endif

static uint64_t prpl_otel_wall_unix_ns(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) == 0) {
        return (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
    }
#endif
    return 0u;
}

static uint64_t prpl_otel_mix64(uint64_t x) {
    x ^= x >> 30u;
    x *= UINT64_C(0xbf58476d1ce4e5b9);
    x ^= x >> 27u;
    x *= UINT64_C(0x94d049bb133111eb);
    x ^= x >> 31u;
    return x ? x : UINT64_C(1);
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static prpl_trace_context prpl_otel_parse_parent(const char *tp) {
    prpl_trace_context empty = {0};
    if (!tp || strlen(tp) != 55u || strncmp(tp, "00-", 3) || tp[35] != '-' || tp[52] != '-')
        return empty;
    const char *hex = "0123456789abcdef";
    if (strspn(tp + 3, hex) != 32 || strspn(tp + 36, hex) != 16 || strspn(tp + 53, hex) != 2)
        return empty;
    unsigned flags;
    unsigned long long hi, lo, pid;
    if (sscanf(tp + 3, "%16llx%16llx-%16llx-%2x", &hi, &lo, &pid, &flags) != 4 || !(hi | lo) ||
        !pid)
        return empty;
    return (prpl_trace_context){hi, lo, pid, flags};
}

static prpl_trace_context prpl_otel_new_request(void) {
    static _Atomic uint64_t requests;
    uint64_t n = atomic_fetch_add(&requests, 1);
    return (prpl_trace_context){prpl_otel_mix64(g_prpl_otel_node_salt + n),
                                prpl_otel_mix64(g_prpl_otel_trace_lo + n), 0, 1};
}

static prpl_trace_context prpl_otel_context(void) {
    if (prpl_request_trace.hi || prpl_request_trace.lo)
        return prpl_request_trace;
    return (prpl_trace_context){g_prpl_otel_trace_hi, g_prpl_otel_trace_lo, g_prpl_otel_root_parent,
                                1};
}
#endif

static void prpl_otel_flush_locked(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_mode == PRPL_OTEL_RT_OFF || !g_prpl_otel_buf || g_prpl_otel_buf_len == 0u)
        return;
    if (g_prpl_otel_mode == PRPL_OTEL_RT_STREAM) {
        (void)fwrite(g_prpl_otel_buf, 1u, g_prpl_otel_buf_len, stderr);
        fflush(stderr);
    } else if (g_prpl_otel_mode == PRPL_OTEL_RT_FILE) {
        if (g_prpl_otel_fp) {
            (void)fwrite(g_prpl_otel_buf, 1u, g_prpl_otel_buf_len, g_prpl_otel_fp);
            fflush(g_prpl_otel_fp);
        } else {
            FILE *fp = fopen(g_prpl_otel_out_path, "ab");
            if (fp) {
                (void)fwrite(g_prpl_otel_buf, 1u, g_prpl_otel_buf_len, fp);
                fclose(fp);
                g_prpl_otel_file_opened = true;
            }
        }
    }
    g_prpl_otel_buf_len = 0u;
#endif
}

static void prpl_otel_lock(void) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    pthread_mutex_lock(&g_prpl_otel_writer);
#endif
}

static void prpl_otel_unlock(void) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    pthread_mutex_unlock(&g_prpl_otel_writer);
#endif
}

static void prpl_otel_rt_flush(void) {
    if (g_prpl_otel_mode == PRPL_OTEL_RT_OFF)
        return;
    prpl_otel_lock();
    prpl_otel_flush_locked();
    prpl_otel_unlock();
}

static void prpl_otel_rt_shutdown(void) {
    prpl_otel_unwind_to(0, g_prpl_in_fault);
    prpl_otel_rt_flush();
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#ifdef PRPL_PROFILE_SLOTS
    if (g_prpl_otel_mode == PRPL_OTEL_RT_STREAM)
        prpl_slots_report(stderr);
#endif
    if (g_prpl_otel_fp) {
        fclose(g_prpl_otel_fp);
        g_prpl_otel_fp = NULL;
    }
    if (g_prpl_otel_buf) {
        free(g_prpl_otel_buf);
        g_prpl_otel_buf = NULL;
    }
#endif
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static const char *prpl_otel_setting(const char *key, const char *fallback) {
    const char *setting = getenv(key);
    return setting && *setting ? setting : fallback;
}
#endif

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static bool prpl_otel_parse_mode(const char *mode) {
    if (!mode || strcmp(mode, "off") == 0 || mode[0] == '\0')
        return false;
    if (strcmp(mode, "stream") == 0) {
        g_prpl_otel_mode = PRPL_OTEL_RT_STREAM;
        return true;
    }
    if (strcmp(mode, "file") == 0) {
        g_prpl_otel_mode = PRPL_OTEL_RT_FILE;
        return true;
    }
    fprintf(stderr, PRPL_MSG_INVALID_OTEL_MODE, mode);
    return false;
}

static bool prpl_otel_open_file(void) {
    if (g_prpl_otel_mode != PRPL_OTEL_RT_FILE)
        return true;
    g_prpl_otel_fp = fopen(g_prpl_otel_out_path, "ab");
    if (g_prpl_otel_fp) {
        g_prpl_otel_file_opened = true;
        return true;
    }
    fprintf(stderr, PRPL_MSG_UNWRITABLE_OTEL_FILE, g_prpl_otel_out_path);
    g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
    return false;
}
static void prpl_otel_init_trace_id(void) {
    uint64_t seed = prpl_otel_wall_unix_ns() ^ ((uint64_t)(uintptr_t)&g_prpl_otel_mode << 12u);
#ifndef _WIN32
    seed ^= (uint64_t)getpid();
#endif
    g_prpl_otel_trace_hi = prpl_otel_mix64(seed);
    g_prpl_otel_trace_lo = prpl_otel_mix64(seed ^ UINT64_C(0x9e3779b97f4a7c15));
    if (g_prpl_otel_trace_hi == 0u && g_prpl_otel_trace_lo == 0u)
        g_prpl_otel_trace_lo = UINT64_C(1);
    g_prpl_otel_node_salt = prpl_otel_mix64(seed ^ UINT64_C(0x243f6a8885a308d3));
    g_prpl_otel_root_parent = 0u;
    const char *tp = getenv(PRPL_ENV_HOST_TRACEPARENT);
    if (!tp || !tp[0])
        tp = getenv(PRPL_ENV_TRACEPARENT);
    prpl_trace_context initial = prpl_otel_parse_parent(tp);
    if (initial.parent) {
        g_prpl_otel_trace_hi = initial.hi;
        g_prpl_otel_trace_lo = initial.lo;
        g_prpl_otel_root_parent = initial.parent;
    }
}
#endif

static void prpl_otel_rt_init(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    prpl_otel_init_trace_id();
    const char *mode = getenv(PRPL_ENV_OTEL_MODE);
#ifdef PRPL_DEFAULT_OTEL_MODE
    if (!mode || mode[0] == '\0')
        mode = PRPL_DEFAULT_OTEL_MODE;
#endif
    g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
    if (!prpl_otel_parse_mode(mode))
        return;
    prpl_trace_storage = true;
#ifdef PRPL_DEFAULT_OTEL_OUT
    g_prpl_otel_out_path = prpl_otel_setting(PRPL_ENV_OTEL_OUT, PRPL_DEFAULT_OTEL_OUT);
#else
    g_prpl_otel_out_path = prpl_otel_setting(PRPL_ENV_OTEL_OUT, g_prpl_otel_out_path);
#endif
    if (!prpl_otel_open_file())
        return;
    g_prpl_otel_node_id = prpl_otel_setting(PRPL_ENV_NODE_ID, g_prpl_otel_node_id);
    g_prpl_otel_transport = prpl_otel_setting(PRPL_ENV_TRANSPORT, g_prpl_otel_transport);
    g_prpl_otel_buf = (char *)malloc(PRPL_OTEL_FLUSH_BUF_BYTES);
    g_prpl_otel_buf_len = 0u;
    atexit(prpl_otel_rt_shutdown);
#endif
}

static void prpl_otel_format_active_traceparent(char *out, size_t cap) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!out || cap < 56u)
        return;
    prpl_trace_context trace = prpl_otel_context();
    uint64_t cur_sp =
        (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1] : trace.parent;
    if (cur_sp == 0u)
        cur_sp = prpl_otel_mix64(trace.lo ^ 1u);
    snprintf(out, cap, "00-%016" PRIx64 "%016" PRIx64 "-%016" PRIx64 "-%02x", trace.hi, trace.lo,
             cur_sp, trace.flags & 255u);
#else
    (void)out;
    (void)cap;
#endif
}

static prpl_otel_span_t prpl_otel_span_enter(const char *name) {
    prpl_otel_span_t sp;
    memset(&sp, 0, sizeof(sp));
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (__builtin_expect(g_prpl_otel_mode == PRPL_OTEL_RT_OFF, 1)) {
        return sp;
    }
    sp.active = true;
    sp.name = name ? name : "span";
    sp.parent_span_id = (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1]
                                                : prpl_otel_context().parent;
    sp.span_id = prpl_otel_mix64(g_prpl_otel_node_salt ^ g_prpl_otel_trace_lo ^
                                 (g_prpl_otel_span_seq++ * UINT64_C(0x517cc1b727220a95)));
    sp.start_mono_ns = (uint64_t)pv_monotonic_now_ns();
    sp.start_unix_ns = prpl_otel_wall_unix_ns();
    if (g_prpl_otel_depth < 64) {
        g_prpl_otel_stack[g_prpl_otel_depth] = sp.span_id;
        g_prpl_otel_open[g_prpl_otel_depth] = sp;
        g_prpl_otel_depth++;
    }
#else
    (void)name;
#endif
    return sp;
}

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static void prpl_otel_json_esc(const char *src, char *dst, size_t cap) {
    if (!dst || cap == 0u)
        return;
    size_t w = 0u;
    if (src) {
        for (const unsigned char *p = (const unsigned char *)src; *p && w + 2u < cap; ++p) {
            if (*p == '"' || *p == '\\') {
                dst[w++] = '\\';
                dst[w++] = (char)*p;
            } else if (*p < 0x20u) {
                dst[w++] = ' ';
            } else {
                dst[w++] = (char)*p;
            }
        }
    }
    dst[w] = '\0';
}
#endif

#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static void prpl_otel_append_line_locked(const char *line, int n) {
    if (n <= 0 || !g_prpl_otel_buf)
        return;
    if (g_prpl_otel_buf_len + (size_t)n > PRPL_OTEL_FLUSH_BUF_BYTES)
        prpl_otel_flush_locked();
    memcpy(g_prpl_otel_buf + g_prpl_otel_buf_len, line, (size_t)n);
    g_prpl_otel_buf_len += (size_t)n;
}
#endif

static void prpl_otel_span_exit(prpl_otel_span_t *sp) {
    if (__builtin_expect(!sp || !sp->active || g_prpl_otel_mode == PRPL_OTEL_RT_OFF, 1)) {
        return;
    }
    sp->active = false;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_depth > 0 && g_prpl_otel_stack[g_prpl_otel_depth - 1] == sp->span_id) {
        g_prpl_otel_depth--;
    } else if (g_prpl_otel_depth == 0) {
        return;
    }
    uint64_t end_mono = (uint64_t)pv_monotonic_now_ns();
    uint64_t end_unix = prpl_otel_wall_unix_ns();
    uint64_t dur_ns = (end_mono >= sp->start_mono_ns) ? (end_mono - sp->start_mono_ns) : 0u;
    int64_t rss = pv_process_rss_bytes();
    char esc_name[192], esc_node[128], esc_tr[64];
    prpl_otel_json_esc(sp->name, esc_name, sizeof(esc_name));
    prpl_otel_json_esc(g_prpl_otel_node_id, esc_node, sizeof(esc_node));
    prpl_otel_json_esc(g_prpl_otel_transport, esc_tr, sizeof(esc_tr));
    prpl_otel_lock();
    if (rss > g_prpl_otel_rss_peak)
        g_prpl_otel_rss_peak = rss;
    prpl_trace_context trace = prpl_otel_context();
    char line[1024];
    int n = snprintf(
        line, sizeof(line),
#ifdef PRPL_PROFILE_STREAM
        "\036"
#endif
        "{\"trace_id\":\"%016" PRIx64 "%016" PRIx64 "\",\"span_id\":\"%016" PRIx64
        "\",\"parent_span_id\":\"%016" PRIx64
        "\",\"name\":\"%s\",\"status\":\"%s\",\"node_id\":\"%s\","
        "\"transport\":\"%s\",\"start_time_unix_nano\":%" PRIu64 ",\"end_time_unix_nano\":%" PRIu64
        ",\"duration_ns\":%" PRIu64 ",\"attributes\":{\"bytes_in\":%" PRId64 ",\"matches\":%" PRId64
        ",\"socket_read_ns\":%" PRIu64 ",\"rss_bytes\":%" PRId64 ",\"rss_peak_bytes\":%" PRId64
        ",\"arena_resets\":%" PRIu64 ",\"cow_writes\":%" PRIu64 ",\"intern_writes\":%" PRIu64
        ",\"intern_hits\":%" PRIu64 "}}\n",
        trace.hi, trace.lo, sp->span_id, sp->parent_span_id, esc_name, sp->error ? "error" : "ok",
        esc_node, esc_tr, sp->start_unix_ns, end_unix, dur_ns, sp->bytes_in, sp->matches,
        sp->socket_read_ns, rss, g_prpl_otel_rss_peak, g_prpl_arena_resets, prpl_cow_writes,
        prpl_intern_writes, prpl_intern_hits);
    if ((size_t)n < sizeof(line))
        prpl_otel_append_line_locked(line, n);
    if (!g_prpl_otel_depth)
        prpl_otel_flush_locked();
    prpl_otel_unlock();
#endif
}

static void prpl_otel_unwind_to(int target_depth, bool is_error) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_mode == PRPL_OTEL_RT_OFF)
        return;
    if (target_depth < 0)
        target_depth = 0;
    while (g_prpl_otel_depth > target_depth) {
        prpl_otel_span_t sp = g_prpl_otel_open[g_prpl_otel_depth - 1];
        sp.error = is_error;
        prpl_otel_span_exit(&sp);
    }
#else
    (void)target_depth;
    (void)is_error;
#endif
}

static void prpl_val_rt_reset_all(void) {
#ifdef PRPL_EMBEDDED_NO_STD
    // Nothing from the previous invocation survives a fixed slab reset.
    prpl_owners = NULL;
    prpl_owned_bytes = 0;
#ifdef PRPL_HAS_ARENA_SCOPE
    prpl_current_scope = NULL;
    prpl_depth = prpl_read_depth = 0;
    prpl_read_conflict = false;
    prpl_isolated_board = NULL;
#endif
    g_prpl_live_bytes = 0;
#endif
    g_prpl_unwind = NULL;
    g_prpl_mem = NULL;
    g_prpl_in_fault = false;
    g_prpl_arena_resets = 0u;
    g_prpl_otel_depth = 0;
    g_prpl_http_mocks = NULL;
    g_prpl_snap_seq = 0;
#ifndef PRPL_EMBEDDED_NO_STD
#if defined(PRPL_PACKAGE_COUNT)
    memset(prpl_cursors, 0, sizeof(prpl_cursors));
    prpl_package_id = 0;
#elif defined(PRPL_MEM_ENGINE_SLAB)
    g_prpl_slab_buf = NULL;
    g_prpl_slab_cap = 0u;
    g_prpl_slab_used = 0u;
#elif defined(PRPL_MEM_ENGINE_HEAP)
    g_prpl_heap_head = NULL;
#else
    g_prpl_tree_head = NULL;
    g_prpl_tree_cache = NULL;
    g_prpl_tree_cache_len = 0u;
#endif
    g_prpl_cleanup_registered = false;
#endif
}
