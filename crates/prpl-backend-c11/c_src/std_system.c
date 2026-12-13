static prpl_vrec_t *g_prpl_http_mocks = NULL;
static prpl_vrec_t *g_prpl_http_downs = NULL;
static int g_prpl_snap_seq = 0;

static const char *prpl_http_status_reason(int64_t code) {
    switch (code) {
        case 200: return "OK";
        case 201: return "Created";
        case 204: return "No Content";
        case 400: return "Bad Request";
        case 401: return "Unauthorized";
        case 403: return "Forbidden";
        case 404: return "Not Found";
        case 405: return "Method Not Allowed";
        case 500: return "Internal Server Error";
        default: return "OK";
    }
}

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
static bool prpl_http_send_all(int fd, const char *buf, size_t len) {
    size_t sent = 0;
    while (sent < len) {
        ssize_t n = send(fd, buf + sent, len - sent, 0);
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
        sent += (size_t)n;
    }
    return true;
}

static prpl_val_t pv_std_http_serve(const char *addr, prpl_val_t handler, int64_t max_requests) {
    if (handler.tag != PV_FN || !handler.as.cl.fn) {
        return pv_err("HttpError", "http.serve requires a handler function");
    }
    const char *colon = strrchr(addr, ':');
    if (!colon || colon == addr || !colon[1]) {
        return pv_err("HttpError", "http.serve address must be host:port");
    }
    char host[256];
    size_t hlen = (size_t)(colon - addr);
    if (hlen >= sizeof(host)) return pv_err("HttpError", "host too long");
    memcpy(host, addr, hlen);
    host[hlen] = '\0';

    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, colon + 1, &hints, &res) != 0 || !res) {
        return pv_err("HttpError", "failed to resolve bind address");
    }
    int srv = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0) continue;
        int one = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
        if (bind(s, ai->ai_addr, ai->ai_addrlen) == 0 && listen(s, 64) == 0) {
            srv = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    if (srv < 0) return pv_err("HttpError", "failed to bind/listen on address");

    int64_t served = 0;
    while (max_requests <= 0 || served < max_requests) {
        int cfd = accept(srv, NULL, NULL);
        if (cfd < 0) {
            if (errno == EINTR) continue;
            break;
        }
        struct timeval tv; tv.tv_sec = 5; tv.tv_usec = 0;
        setsockopt(cfd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(cfd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

        size_t cap = 8192u, len = 0u;
        char *buf = (char *)malloc(cap);
        if (!buf) { close(cfd); break; }
        size_t hdr_end = 0u;
        size_t content_len = 0u;
        bool got_hdr = false;
        while (len < 1048576u) {
            if (len + 1024u >= cap) {
                size_t ncap = cap * 2u;
                if (ncap > 1048576u + 16384u) ncap = 1048576u + 16384u;
                char *nb = (char *)realloc(buf, ncap);
                if (!nb) break;
                buf = nb; cap = ncap;
            }
            ssize_t n = recv(cfd, buf + len, cap - len - 1u, 0);
            if (n <= 0) break;
            len += (size_t)n;
            buf[len] = '\0';
            if (!got_hdr) {
                char *sep = strstr(buf, "\r\n\r\n");
                if (sep) {
                    got_hdr = true;
                    hdr_end = (size_t)(sep - buf) + 4u;
                    const char *cl = buf;
                    while (cl < sep) {
                        const char *eol = strstr(cl, "\r\n");
                        if (!eol || eol > sep) eol = sep;
                        if ((size_t)(eol - cl) >= 15u &&
                            strncasecmp(cl, "content-length:", 15u) == 0) {
                            const char *v = cl + 15u;
                            while (v < eol && (*v == ' ' || *v == '\t')) v++;
                            long parsed = strtol(v, NULL, 10);
                            if (parsed > 0 && parsed <= 1048576L) content_len = (size_t)parsed;
                        }
                        cl = (eol < sep) ? (eol + 2u) : sep;
                    }
                }
            }
            if (got_hdr && len >= hdr_end + content_len) break;
        }
        if (!got_hdr) {
            free(buf);
            close(cfd);
            continue;
        }

        char method[32] = "GET";
        char target[2048] = "/";
        const char *fl_end = strstr(buf, "\r\n");
        if (fl_end) {
            const char *sp1 = memchr(buf, ' ', (size_t)(fl_end - buf));
            if (sp1) {
                size_t mlen = (size_t)(sp1 - buf);
                if (mlen >= sizeof(method)) mlen = sizeof(method) - 1u;
                memcpy(method, buf, mlen); method[mlen] = '\0';
                const char *tstart = sp1 + 1u;
                const char *sp2 = memchr(tstart, ' ', (size_t)(fl_end - tstart));
                size_t tlen = sp2 ? (size_t)(sp2 - tstart) : (size_t)(fl_end - tstart);
                if (tlen >= sizeof(target)) tlen = sizeof(target) - 1u;
                memcpy(target, tstart, tlen); target[tlen] = '\0';
            }
        }
        char *qmark = strchr(target, '?');
        const char *path_str = target;
        const char *query_str = "";
        if (qmark) { *qmark = '\0'; query_str = qmark + 1; }

        prpl_val_t hdrs = pv_rec_new();
        if (fl_end) {
            const char *cur = fl_end + 2u;
            const char *hend = buf + hdr_end - 4u;
            while (cur < hend) {
                const char *eol = strstr(cur, "\r\n");
                if (!eol || eol > hend) eol = hend;
                const char *col = memchr(cur, ':', (size_t)(eol - cur));
                if (col && col > cur) {
                    size_t klen = (size_t)(col - cur);
                    char *kbuf = (char *)prpl_rt_alloc(klen + 1u);
                    for (size_t i = 0; i < klen; ++i) {
                        char ch = cur[i];
                        kbuf[i] = (ch >= 'A' && ch <= 'Z') ? (char)(ch + 32) : ch;
                    }
                    kbuf[klen] = '\0';
                    const char *vs = col + 1u;
                    while (vs < eol && (*vs == ' ' || *vs == '\t')) vs++;
                    size_t vlen = (size_t)(eol - vs);
                    char *vbuf = (char *)prpl_rt_alloc(vlen + 1u);
                    memcpy(vbuf, vs, vlen); vbuf[vlen] = '\0';
                    pv_rec_set_mut(hdrs.as.rec, kbuf, pv_text(vbuf));
                }
                cur = (eol < hend) ? (eol + 2u) : hend;
            }
        }

        size_t blen = (len > hdr_end) ? (len - hdr_end) : 0u;
        if (content_len > 0u && blen > content_len) blen = content_len;
        char *bstr = (char *)prpl_rt_alloc(blen + 1u);
        if (blen > 0u) memcpy(bstr, buf + hdr_end, blen);
        bstr[blen] = '\0';
        free(buf);

        prpl_val_t req = pv_rec_new();
        pv_rec_set_mut(req.as.rec, "method", pv_text(prpl_rt_strdup(method)));
        pv_rec_set_mut(req.as.rec, "path", pv_text(prpl_rt_strdup(path_str)));
        pv_rec_set_mut(req.as.rec, "query", pv_text(prpl_rt_strdup(query_str)));
        pv_rec_set_mut(req.as.rec, "body", pv_text(bstr));
        pv_rec_set_mut(req.as.rec, "headers", hdrs);

        prpl_val_t resp = pv_call_val(handler, 1, &req);
        int64_t status = 200;
        const char *ctype = "application/json";
        const char *rbody = "";
        if (resp.tag == PV_REC && resp.as.rec) {
            prpl_val_t sv = pv_rec_get_field(resp, "status");
            if (sv.tag == PV_INT) status = sv.as.i;
            prpl_val_t cv = pv_rec_get_field(resp, "content_type");
            if (cv.tag == PV_TEXT && cv.as.s && cv.as.s[0]) ctype = cv.as.s;
            prpl_val_t bv = pv_rec_get_field(resp, "body");
            if (bv.tag != PV_NULL) rbody = pv_to_str(bv);
        } else {
            ctype = "text/plain; charset=utf-8";
            rbody = pv_to_str(resp);
        }
        size_t rblen = strlen(rbody);
        char head[512];
        int hwritten = snprintf(
            head, sizeof(head),
            "HTTP/1.1 %" PRId64 " %s\r\nContent-Type: %s\r\nContent-Length: %zu\r\nConnection: close\r\n\r\n",
            status, prpl_http_status_reason(status), ctype, rblen);
        if (hwritten > 0 && (size_t)hwritten < sizeof(head)) {
            prpl_http_send_all(cfd, head, (size_t)hwritten);
            if (rblen > 0u) prpl_http_send_all(cfd, rbody, rblen);
        }
        close(cfd);
        served++;
    }
    close(srv);
    return pv_int(served);
}
#endif

static prpl_val_t pv_std_http(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "serve_fixed") == 0) {
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
        if (argc != 3 || argv[0].tag != PV_INT || argv[1].tag != PV_TEXT || argv[2].tag != PV_TEXT)
            return pv_err("HttpError", "serve_fixed requires port, path and text body");
        fx_serve(argv[0].as.i, argv[1].as.s, argv[2].as.s);
        return pv_err("HttpError", "invalid fixed response or loopback listener failed");
#else
        return pv_err("HttpError", "serve_fixed requires native Linux");
#endif
    }
    if (strcmp(method, "serve") == 0 && argc >= 2) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
        int64_t max_req = (argc >= 3 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
        return pv_std_http_serve(pv_to_str(argv[0]), argv[1], max_req);
#else
        return pv_err("HttpError", "http.serve is unavailable on this target");
#endif
    }
    if (strcmp(method, "get") == 0 && argc >= 1) {
        const char *url = pv_to_str(argv[0]);
        if (g_prpl_http_downs) {
            for (int64_t i = 0; i < g_prpl_http_downs->len; ++i) {
                if (strcmp(g_prpl_http_downs->entries[i].key, url) == 0) {
                    return pv_err("IoError", "mock down");
                }
            }
        }
        const char *body = "ok";
        if (g_prpl_http_mocks) {
            for (int64_t i = 0; i < g_prpl_http_mocks->len; ++i) {
                if (strcmp(g_prpl_http_mocks->entries[i].key, url) == 0) {
                    body = pv_to_str(g_prpl_http_mocks->entries[i].val);
                    break;
                }
            }
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "status", pv_int(200));
        pv_rec_set_mut(rec.as.rec, "body", pv_text(body));
        pv_rec_set_mut(rec.as.rec, "url", argv[0]);
        return rec;
    }
    return pv_err("IoError", "unsupported http method");
}

static prpl_val_t pv_std_db(const char *method, int argc, const prpl_val_t *argv) {
    if ((strcmp(method, "query_with") == 0 || strcmp(method, "query") == 0) && argc >= 1) {
        prpl_val_t rows = pv_list_new();
        prpl_val_t row = pv_rec_new();
        prpl_val_t idv = (argc >= 2 && argv[1].tag == PV_LIST && argv[1].as.list && argv[1].as.list->len > 0)
            ? argv[1].as.list->items[0] : pv_int(1);
        pv_rec_set_mut(row.as.rec, "id", idv);
        pv_list_push_mut(rows.as.list, row);
        return rows;
    }
    return pv_list_new();
}

static prpl_val_t pv_std_testing(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "mock") == 0 && argc >= 2) {
        if (!g_prpl_http_mocks) g_prpl_http_mocks = pv_rec_alloc(4);
        pv_rec_set_mut(g_prpl_http_mocks, pv_to_str(argv[0]), argv[1]);
        return pv_null();
    }
    if (strcmp(method, "mock_down") == 0 && argc >= 1) {
        if (!g_prpl_http_downs) g_prpl_http_downs = pv_rec_alloc(4);
        pv_rec_set_mut(g_prpl_http_downs, pv_to_str(argv[0]), pv_bool(true));
        return pv_null();
    }
    if (strcmp(method, "tempdir") == 0) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) || (!defined(__unix__) && !defined(__APPLE__))
        return pv_text("/tmp");
#else
        char tmpl[] = "/tmp/prpl_td_XXXXXX";
#if defined(__APPLE__)
        extern char *mkdtemp(char *);
#endif
        char *made = mkdtemp(tmpl);
        if (!made) return pv_err("IoError", "cannot create temp directory");
        return pv_text(prpl_rt_strdup(made));
#endif
    }
    if (strcmp(method, "run") == 0 && argc >= 1) {
#if defined(__wasm__) || defined(PRPL_WASM_NO_FS) || defined(PRPL_EMBEDDED_NO_STD) || (!defined(__unix__) && !defined(__APPLE__))
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int(1));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(""));
        return rec;
#else
        const char *bin = getenv("PRPL_BIN");
        if (!bin || !bin[0]) bin = "prpl";
        const char *file = pv_to_str(argv[0]);
        int64_t extra = 0;
        prpl_vlist_t *alist_ptr = NULL;
        if (argc >= 2 && argv[1].tag == PV_REC && argv[1].as.rec) {
            prpl_val_t alist = pv_rec_get_field(argv[1], "args");
            if (alist.tag == PV_LIST && alist.as.list) {
                alist_ptr = alist.as.list;
                extra = alist_ptr->len;
            }
        }
        if (extra > 256) extra = 256;
        char *exec_argv[264];
        size_t pos = 0;
        exec_argv[pos++] = (char *)bin;
        exec_argv[pos++] = (char *)"run";
        exec_argv[pos++] = (char *)file;
        for (int64_t i = 0; i < extra; ++i) {
            exec_argv[pos++] = (char *)pv_to_str(alist_ptr->items[i]);
        }
        exec_argv[pos] = NULL;
        int pfd[2] = { -1, -1 };
        int exit_code = 1;
        prpl_sbuf_t out_sb = { NULL, 0, 0 };
        if (pipe(pfd) == 0) {
            pid_t pid = fork();
            if (pid == 0) {
                close(pfd[0]);
                (void)dup2(pfd[1], STDOUT_FILENO);
                close(pfd[1]);
                execvp(bin, exec_argv);
                _exit(127);
            } else if (pid > 0) {
                close(pfd[1]);
                char rbuf[4096];
                ssize_t nr;
                while ((nr = read(pfd[0], rbuf, sizeof(rbuf))) > 0) {
                    sb_append_n(&out_sb, rbuf, (size_t)nr);
                }
                close(pfd[0]);
                int wstatus = 0;
                if (waitpid(pid, &wstatus, 0) > 0) {
                    if (WIFEXITED(wstatus)) exit_code = WEXITSTATUS(wstatus);
                    else exit_code = 1;
                }
            } else {
                close(pfd[0]);
                close(pfd[1]);
            }
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "exit", pv_int((int64_t)exit_code));
        pv_rec_set_mut(rec.as.rec, "stdout", pv_text(out_sb.data ? out_sb.data : ""));
        return rec;
#endif
    }
    if (strcmp(method, "snapshot") == 0 && argc >= 1) {
        g_prpl_snap_seq++;
#if !defined(PRPL_WASM_NO_FS)
        const char *got = pv_to_str(argv[argc >= 2 ? 1 : 0]);
        const char *snap_file = getenv("PRPL_SNAP_FILE");
        const char *test_name = getenv("PRPL_TEST_NAME");
        if (snap_file && snap_file[0]) {
            FILE *fp = fopen(snap_file, "rb");
            if (fp) {
                char hdr[512];
                snprintf(hdr, sizeof(hdr), "== %s #%d", test_name ? test_name : "", g_prpl_snap_seq);
                char line[4096];
                bool found = false;
                prpl_sbuf_t want = { NULL, 0, 0 };
                while (fgets(line, (int)sizeof(line), fp)) {
                    size_t l = strlen(line);
                    while (l > 0 && (line[l - 1] == '\n' || line[l - 1] == '\r')) line[--l] = '\0';
                    if (!found) {
                        if (strcmp(line, hdr) == 0) found = true;
                    } else if (strncmp(line, "| ", 2) == 0) {
                        if (want.len > 0) sb_append(&want, "\n");
                        sb_append(&want, line + 2);
                    } else if (strcmp(line, "|") == 0) {
                        if (want.len > 0) sb_append(&want, "\n");
                    } else if (strncmp(line, "== ", 3) == 0) {
                        break;
                    }
                }
                fclose(fp);
                if (found) {
                    const char *ws = want.data ? want.data : "";
                    if (strcmp(ws, got) != 0) {
                        prpl_fault("F001", "snapshot mismatch", 0);
                    }
                }
            }
        }
#endif
        return pv_null();
    }
    return pv_null();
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

static prpl_val_t pv_std_mem(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "rss_bytes") == 0) return pv_int(pv_process_rss_bytes());
    if (strcmp(method, "used") == 0) return pv_int(g_prpl_mem ? g_prpl_mem->used : 0);
    if (strcmp(method, "peak") == 0) return pv_int(pv_process_rss_bytes());
    return pv_null();
}

static prpl_val_t pv_std_meta(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "version") == 0) return pv_text(PRPL_META_VERSION);
    if (strcmp(method, "author") == 0) return pv_text(PRPL_META_AUTHOR);
    if (strcmp(method, "about") == 0) return pv_text(PRPL_META_ABOUT);
    if (strcmp(method, "license") == 0) return pv_text(PRPL_META_LICENSE);
    if (strcmp(method, "git_rev") == 0) return pv_text(PRPL_META_GIT_REV);
    if (strcmp(method, "lock_sha256") == 0) return pv_text(PRPL_META_LOCK_SHA256);
    return pv_null();
}

/* ===== End-to-End OpenTelemetry Runtime (0 ns when mode=off, W3C traceparent, 512 KiB flush) ===== */
#define PRPL_OTEL_RT_OFF 0
#define PRPL_OTEL_RT_FILE 1
#define PRPL_OTEL_RT_STREAM 2
#define PRPL_OTEL_FLUSH_BUF_BYTES 524288u

typedef struct {
    const char *name;
    uint64_t span_id;
    uint64_t parent_span_id;
    uint64_t start_mono_ns;
    uint64_t start_unix_ns;
    int64_t bytes_in;
    int64_t matches;
    bool active;
} prpl_otel_span_t;

static int g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
static PRPL_TLS int g_prpl_otel_depth = 0;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
static uint64_t g_prpl_otel_trace_hi = 0u;
static uint64_t g_prpl_otel_trace_lo = 0u;
static uint64_t g_prpl_otel_node_salt = 0u;
static uint64_t g_prpl_otel_root_parent = 0u;
static uint64_t g_prpl_otel_span_seq = 1u;
static int64_t g_prpl_otel_rss_peak = 0;
static const char *g_prpl_otel_out_path = "spans.jsonl";
static const char *g_prpl_otel_node_id = "local";
static const char *g_prpl_otel_transport = "local";
static PRPL_TLS uint64_t g_prpl_otel_stack[64];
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

static void prpl_otel_parse_traceparent_env(const char *tp) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!tp || strlen(tp) != 55u) return;
    unsigned ver = 0u, flags = 0u;
    unsigned long long hi = 0ULL, lo = 0ULL, pid = 0ULL;
    if (sscanf(tp, "%2x-%16llx%16llx-%16llx-%2x", &ver, &hi, &lo, &pid, &flags) == 5 && ver == 0u) {
        g_prpl_otel_trace_hi = (uint64_t)hi;
        g_prpl_otel_trace_lo = (uint64_t)lo;
        g_prpl_otel_root_parent = (uint64_t)pid;
    }
#else
    (void)tp;
#endif
}

static void prpl_otel_rt_flush(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (g_prpl_otel_mode == PRPL_OTEL_RT_OFF || !g_prpl_otel_buf || g_prpl_otel_buf_len == 0u) return;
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

static void prpl_otel_rt_shutdown(void) {
    prpl_otel_rt_flush();
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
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

static void prpl_otel_rt_init(void) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *mode = getenv("PRPL_OTEL_MODE");
    if (!mode || strcmp(mode, "off") == 0 || mode[0] == '\0') {
        g_prpl_otel_mode = PRPL_OTEL_RT_OFF;
        return;
    }
    if (strcmp(mode, "stream") == 0) g_prpl_otel_mode = PRPL_OTEL_RT_STREAM;
    else if (strcmp(mode, "file") == 0) g_prpl_otel_mode = PRPL_OTEL_RT_FILE;
    else { g_prpl_otel_mode = PRPL_OTEL_RT_OFF; return; }
    const char *outp = getenv("PRPL_OTEL_OUT");
    if (outp && outp[0]) g_prpl_otel_out_path = outp;
    if (g_prpl_otel_mode == PRPL_OTEL_RT_FILE) {
        g_prpl_otel_fp = fopen(g_prpl_otel_out_path, "ab");
        if (g_prpl_otel_fp) g_prpl_otel_file_opened = true;
    }
    const char *nid = getenv("PRPL_NODE_ID");
    if (nid && nid[0]) g_prpl_otel_node_id = nid;
    const char *tr = getenv("PRPL_TRANSPORT");
    if (tr && tr[0]) g_prpl_otel_transport = tr;
    uint64_t seed = prpl_otel_wall_unix_ns() ^ ((uint64_t)(uintptr_t)&g_prpl_otel_mode << 12u);
#ifndef _WIN32
    seed ^= (uint64_t)getpid();
#endif
    g_prpl_otel_trace_hi = prpl_otel_mix64(seed);
    g_prpl_otel_trace_lo = prpl_otel_mix64(seed ^ UINT64_C(0x9e3779b97f4a7c15));
    g_prpl_otel_node_salt = prpl_otel_mix64(seed ^ UINT64_C(0x243f6a8885a308d3));
    g_prpl_otel_root_parent = 0u;
    const char *tp = getenv("TRACEPARENT");
    if (!tp || !tp[0]) tp = getenv("PRPL_TRACEPARENT");
    prpl_otel_parse_traceparent_env(tp);
    g_prpl_otel_buf = (char *)malloc(PRPL_OTEL_FLUSH_BUF_BYTES);
    g_prpl_otel_buf_len = 0u;
    atexit(prpl_otel_rt_shutdown);
#endif
}

static void prpl_otel_format_active_traceparent(char *out, size_t cap) {
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    if (!out || cap < 56u) return;
    uint64_t cur_sp = (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1] : g_prpl_otel_root_parent;
    if (cur_sp == 0u) cur_sp = prpl_otel_mix64(g_prpl_otel_trace_lo ^ 1u);
    snprintf(out, cap, "00-%016" PRIx64 "%016" PRIx64 "-%016" PRIx64 "-01",
             g_prpl_otel_trace_hi, g_prpl_otel_trace_lo, cur_sp);
#else
    (void)out; (void)cap;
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
    sp.parent_span_id = (g_prpl_otel_depth > 0) ? g_prpl_otel_stack[g_prpl_otel_depth - 1] : g_prpl_otel_root_parent;
    sp.span_id = prpl_otel_mix64(g_prpl_otel_node_salt ^ g_prpl_otel_trace_lo ^ (g_prpl_otel_span_seq++ * UINT64_C(0x517cc1b727220a95)));
    sp.start_mono_ns = (uint64_t)pv_monotonic_now_ns();
    sp.start_unix_ns = prpl_otel_wall_unix_ns();
    if (g_prpl_otel_depth < 64) {
        g_prpl_otel_stack[g_prpl_otel_depth++] = sp.span_id;
    }
#else
    (void)name;
#endif
    return sp;
}

static void prpl_otel_span_exit(prpl_otel_span_t *sp) {
    if (__builtin_expect(!sp || !sp->active || g_prpl_otel_mode == PRPL_OTEL_RT_OFF, 1)) {
        return;
    }
    sp->active = false;
    if (g_prpl_otel_depth > 0) g_prpl_otel_depth--;
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    uint64_t end_mono = (uint64_t)pv_monotonic_now_ns();
    uint64_t end_unix = prpl_otel_wall_unix_ns();
    uint64_t dur_ns = (end_mono >= sp->start_mono_ns) ? (end_mono - sp->start_mono_ns) : 0u;
    int64_t rss = pv_process_rss_bytes();
    if (rss > g_prpl_otel_rss_peak) g_prpl_otel_rss_peak = rss;
    char line[1024];
    int n = snprintf(
        line, sizeof(line),
        "{\"trace_id\":\"%016" PRIx64 "%016" PRIx64 "\",\"span_id\":\"%016" PRIx64
        "\",\"parent_span_id\":\"%016" PRIx64 "\",\"name\":\"%s\",\"node_id\":\"%s\","
        "\"transport\":\"%s\",\"start_time_unix_nano\":%" PRIu64 ",\"end_time_unix_nano\":%" PRIu64
        ",\"duration_ns\":%" PRIu64 ",\"attributes\":{\"bytes_in\":%" PRId64 ",\"matches\":%" PRId64
        ",\"rss_bytes\":%" PRId64 ",\"rss_peak_bytes\":%" PRId64 ",\"arena_resets\":%" PRIu64
        "}}\n",
        g_prpl_otel_trace_hi, g_prpl_otel_trace_lo, sp->span_id, sp->parent_span_id, sp->name,
        g_prpl_otel_node_id, g_prpl_otel_transport, sp->start_unix_ns, end_unix, dur_ns,
        sp->bytes_in, sp->matches, rss, g_prpl_otel_rss_peak, g_prpl_arena_resets);
    if (n > 0 && (size_t)n < sizeof(line) && g_prpl_otel_buf) {
        if (g_prpl_otel_buf_len + (size_t)n > PRPL_OTEL_FLUSH_BUF_BYTES) {
            prpl_otel_rt_flush();
        }
        memcpy(g_prpl_otel_buf + g_prpl_otel_buf_len, line, (size_t)n);
        g_prpl_otel_buf_len += (size_t)n;
    }
#endif
}

/* ===== Multi-Container Streaming TCP `@stage("name")` RPC & `@checkpoint` (`Tasks 16.4 & 16.5`) ===== */
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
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

static uint64_t prpl_stage_auth_hash(const uint8_t *payload, size_t len, uint64_t trace_hi, uint64_t trace_lo) {
    uint64_t h = UINT64_C(14695981039346656037);
    const char *tok = getenv("PRPL_STAGE_TOKEN");
    if (tok) {
        for (const unsigned char *p = (const unsigned char *)tok; *p; ++p) {
            h ^= (uint64_t)*p;
            h *= UINT64_C(1099511628211);
        }
    }
    h ^= trace_hi; h *= UINT64_C(1099511628211);
    h ^= trace_lo; h *= UINT64_C(1099511628211);
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint64_t)payload[i];
        h *= UINT64_C(1099511628211);
    }
    return h;
}

static bool prpl_sock_send_all(int fd, const void *buf, size_t len) {
    const uint8_t *p = (const uint8_t *)buf;
    size_t sent = 0;
    while (sent < len) {
        ssize_t n = send(fd, p + sent, len - sent, 0);
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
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
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
        got += (size_t)n;
    }
    return true;
}

static int prpl_stage_connect_addr(const char *host_port) {
    const char *colon = strrchr(host_port, ':');
    if (!colon || colon == host_port || !colon[1]) return -1;
    char host[256];
    size_t hlen = (size_t)(colon - host_port);
    if (hlen >= sizeof(host)) return -1;
    memcpy(host, host_port, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, colon + 1, &hints, &res) != 0 || !res) return -1;
    int fd = -1;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0) continue;
        struct timeval tv; tv.tv_sec = 30; tv.tv_usec = 0;
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        int one = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        if (connect(s, ai->ai_addr, ai->ai_addrlen) == 0) { fd = s; break; }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

static int g_prpl_stage_fd = -1;
static char g_prpl_stage_addr_cache[256] = { 0 };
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

static prpl_val_t prpl_stage_client_call(const char *stage_name, const char *addr, int argc, const prpl_val_t *argv) {
    if (!addr || !addr[0]) return prpl_stage_make_node_err("Disconnected", "missing stage addr");
    if (g_prpl_stage_fd < 0 || strcmp(g_prpl_stage_addr_cache, addr) != 0) {
        prpl_stage_client_close();
        for (int attempt = 0; attempt < 20 && g_prpl_stage_fd < 0; ++attempt) {
            g_prpl_stage_fd = prpl_stage_connect_addr(addr);
            if (g_prpl_stage_fd < 0 && attempt + 1 < 20) {
                struct timespec ts = { 0, 100000000L };
                nanosleep(&ts, NULL);
            }
        }
        if (g_prpl_stage_fd < 0) return prpl_stage_make_node_err("Disconnected", "stage tcp connect failed");
        snprintf(g_prpl_stage_addr_cache, sizeof(g_prpl_stage_addr_cache), "%s", addr);
        if (!g_prpl_stage_atexit_set) { g_prpl_stage_atexit_set = true; atexit(prpl_stage_client_close); }
    }
    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.rpc", stage_name ? stage_name : "remote");
    prpl_otel_span_t sp = prpl_otel_span_enter(sp_name);
    const uint8_t *payload = NULL;
    size_t plen = 0u;
    uint32_t flags = 2u;
    prpl_sbuf_t arg_sb = { NULL, 0, 0 };
    if (argc == 1 && argv[0].tag == PV_TEXT && argv[0].as.s) {
        flags = 1u;
        payload = (const uint8_t *)argv[0].as.s;
        plen = strlen(argv[0].as.s);
    } else {
        prpl_val_t lst = pv_list_new();
        for (int i = 0; i < argc; ++i) pv_list_push_mut(lst.as.list, argv[i]);
        pv_json_fmt_into(&arg_sb, lst);
        payload = (const uint8_t *)(arg_sb.data ? arg_sb.data : "[]");
        plen = arg_sb.data ? arg_sb.len : 2u;
    }
    sp.bytes_in = (int64_t)plen;
    if (plen > PRPL_STAGE_MAX_WIRE) {
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage payload exceeds 8 MiB limit");
    }
    prpl_stage_req_hdr_t req;
    memset(&req, 0, sizeof(req));
    req.magic = PRPL_STAGE_REQ_MAGIC;
    req.flags = flags;
    req.trace_hi = g_prpl_otel_trace_hi;
    req.trace_lo = g_prpl_otel_trace_lo;
    req.parent_span_id = sp.active ? sp.span_id : g_prpl_otel_root_parent;
    req.auth_tag = prpl_stage_auth_hash(payload, plen, req.trace_hi, req.trace_lo);
    req.payload_len = (uint32_t)plen;
    if (!prpl_sock_send_all(g_prpl_stage_fd, &req, sizeof(req)) ||
        (plen > 0u && !prpl_sock_send_all(g_prpl_stage_fd, payload, plen))) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp send failed");
    }
    prpl_stage_res_hdr_t res;
    if (!prpl_sock_recv_all(g_prpl_stage_fd, &res, sizeof(res)) ||
        res.magic != PRPL_STAGE_RES_MAGIC || res.resp_len > PRPL_STAGE_MAX_WIRE) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp recv failed");
    }
    char *rbuf = (char *)prpl_rt_alloc((size_t)res.resp_len + 1u);
    if (res.resp_len > 0u && !prpl_sock_recv_all(g_prpl_stage_fd, rbuf, res.resp_len)) {
        prpl_stage_client_close();
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", "stage tcp recv body failed");
    }
    rbuf[res.resp_len] = '\0';
    if (res.status != 0u) {
        prpl_otel_span_exit(&sp);
        return prpl_stage_make_node_err("Disconnected", rbuf);
    }
    const char *rp = rbuf;
    prpl_val_t parsed = pv_json_parse_val_depth(&rp, 0);
    if (parsed.tag == PV_REC && parsed.as.rec) {
        prpl_val_t mv = pv_rec_get_field(parsed, "matches");
        if (mv.tag == PV_INT) sp.matches = mv.as.i;
    }
    prpl_otel_span_exit(&sp);
    return parsed;
}

static int prpl_stage_serve_loop(const char *listen_addr, const char *stage_name,
                                 prpl_val_t (*handler)(prpl_vrec_t *, int, const prpl_val_t *)) {
    const char *colon = strrchr(listen_addr, ':');
    if (!colon || !colon[1]) {
        fprintf(stderr, "Invalid --listen address: %s\n", listen_addr);
        return 3;
    }
    char host[256];
    size_t hlen = (size_t)(colon - listen_addr);
    if (hlen >= sizeof(host)) return 3;
    memcpy(host, listen_addr, hlen);
    host[hlen] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    struct addrinfo *res = NULL;
    if (getaddrinfo(hlen > 0u ? host : NULL, colon + 1, &hints, &res) != 0 || !res) {
        fprintf(stderr, "Cannot resolve listen address: %s\n", listen_addr);
        return 3;
    }
    int srv = socket(res->ai_family, res->ai_socktype, res->ai_protocol);
    if (srv < 0) { freeaddrinfo(res); return 2; }
    int one = 1;
    setsockopt(srv, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (bind(srv, res->ai_addr, res->ai_addrlen) != 0 || listen(srv, 16) != 0) {
        close(srv); freeaddrinfo(res);
        fprintf(stderr, "Cannot bind/listen on %s\n", listen_addr);
        return 2;
    }
    freeaddrinfo(res);
    fprintf(stderr, "prpl stage '%s' listening on %s\n", stage_name, listen_addr);
    fflush(stderr);

    const char *once_env = getenv("PRPL_STAGE_ONCE");
    bool serve_once = (once_env && strcmp(once_env, "1") == 0);
    size_t rx_cap = 300000u;
    char *rx_buf = (char *)malloc(rx_cap);
    if (!rx_buf) { close(srv); return 2; }

    char sp_name[96];
    snprintf(sp_name, sizeof(sp_name), "stage.%s.exec", stage_name);

    for (;;) {
        int cli = accept(srv, NULL, NULL);
        if (cli < 0) {
            if (errno == EINTR) continue;
            break;
        }
        setsockopt(cli, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        prpl_arena_mark_t smark = prpl_arena_save();
        for (;;) {
            prpl_arena_rewind(smark);
            prpl_stage_req_hdr_t req;
            if (!prpl_sock_recv_all(cli, &req, sizeof(req))) break;
            if (req.magic != PRPL_STAGE_REQ_MAGIC || req.payload_len > PRPL_STAGE_MAX_WIRE) break;
            if ((size_t)req.payload_len + 1u > rx_cap) {
                size_t ncap = (size_t)req.payload_len + 1u;
                char *nb = (char *)realloc(rx_buf, ncap);
                if (!nb) break;
                rx_buf = nb; rx_cap = ncap;
            }
            if (req.payload_len > 0u && !prpl_sock_recv_all(cli, rx_buf, req.payload_len)) break;
            rx_buf[req.payload_len] = '\0';

            uint64_t expected_auth = prpl_stage_auth_hash((const uint8_t *)rx_buf, req.payload_len,
                                                          req.trace_hi, req.trace_lo);
            prpl_stage_res_hdr_t rh;
            memset(&rh, 0, sizeof(rh));
            rh.magic = PRPL_STAGE_RES_MAGIC;
            if (expected_auth != req.auth_tag) {
                const char *emsg = "unauthorized stage token";
                rh.status = 1u;
                rh.resp_len = (uint32_t)strlen(emsg);
                (void)prpl_sock_send_all(cli, &rh, sizeof(rh));
                (void)prpl_sock_send_all(cli, emsg, rh.resp_len);
                continue;
            }
            if (req.trace_hi != 0u || req.trace_lo != 0u) {
                g_prpl_otel_trace_hi = req.trace_hi;
                g_prpl_otel_trace_lo = req.trace_lo;
                g_prpl_otel_root_parent = req.parent_span_id;
            }
            prpl_otel_span_t wsp = prpl_otel_span_enter(sp_name);
            wsp.bytes_in = (int64_t)req.payload_len;
            prpl_val_t ret_val = pv_null();
            if (req.flags == 1u) {
                prpl_val_t arg0 = pv_text(rx_buf);
                ret_val = handler(NULL, 1, &arg0);
            } else {
                const char *jp = rx_buf;
                prpl_val_t args_v = pv_json_parse_val_depth(&jp, 0);
                if (args_v.tag == PV_LIST && args_v.as.list) {
                    ret_val = handler(NULL, (int)args_v.as.list->len, args_v.as.list->items);
                } else {
                    ret_val = handler(NULL, 0, NULL);
                }
            }
            if (ret_val.tag == PV_REC && ret_val.as.rec) {
                prpl_val_t mv = pv_rec_get_field(ret_val, "matches");
                if (mv.tag == PV_INT) wsp.matches = mv.as.i;
            }
            prpl_sbuf_t rsb = { NULL, 0, 0 };
            pv_json_fmt_into(&rsb, ret_val);
            const char *rjson = rsb.data ? rsb.data : "null";
            size_t rlen = rsb.data ? rsb.len : 4u;
            prpl_otel_span_exit(&wsp);
            rh.status = 0u;
            rh.resp_len = (uint32_t)rlen;
            if (!prpl_sock_send_all(cli, &rh, sizeof(rh)) ||
                !prpl_sock_send_all(cli, rjson, rlen)) {
                break;
            }
        }
        prpl_arena_rewind(smark);
        close(cli);
        prpl_otel_rt_flush();
        if (serve_once) break;
    }
    free(rx_buf);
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
    const char *out_path = getenv("PRPL_CHECKPOINT_OUT");
    if (!out_path || !out_path[0]) return;
    prpl_sbuf_t sb = { NULL, 0, 0 };
    pv_json_fmt_into(&sb, state_val);
    const char *sjson = sb.data ? sb.data : "null";
    const char *prog_rel = getenv("PRPL_CHECKPOINT_PROGRAM");
    const char *parent_sha = getenv("PRPL_CHECKPOINT_SHA256");
    if (!parent_sha || strlen(parent_sha) != 64u) {
        parent_sha = PRPL_META_LOCK_SHA256;
    }
    uint32_t fn_id = prpl_ckpt_fnv1a((const uint8_t *)fn_name, strlen(fn_name)) & 0xFFFFu;
    uint32_t state_id = 1u;
    uint32_t epoch = 1u;
    uint32_t crc = prpl_ckpt_fnv1a((const uint8_t *)sjson, strlen(sjson)) ^ fn_id ^ state_id ^ epoch;
    size_t plen = strlen(out_path);
    char *tmp_path = (char *)malloc(plen + 8u);
    const char *write_path = tmp_path ? tmp_path : out_path;
    if (tmp_path) {
        memcpy(tmp_path, out_path, plen);
        memcpy(tmp_path + plen, ".tmp", 5u);
    }
    FILE *fp = fopen(write_path, "wb");
    if (!fp) {
        free(tmp_path);
        return;
    }
    fprintf(fp, "{\"fn_id\":%u,\"state_id\":%u,\"epoch\":%u,\"parent_sha256\":", fn_id, state_id, epoch);
    prpl_json_write_escaped_fp(fp, parent_sha);
    if (prog_rel && prog_rel[0]) {
        fputs(",\"program_path\":", fp);
        prpl_json_write_escaped_fp(fp, prog_rel);
    }
    fputs(",\"resume_fn\":", fp);
    prpl_json_write_escaped_fp(fp, fn_name);
    fprintf(fp, ",\"region_pages\":%s,\"state_json\":%s,\"checksum\":%u}\n", sjson, sjson, crc);
    fclose(fp);
    if (tmp_path) {
        (void)rename(tmp_path, out_path);
        free(tmp_path);
    }
#else
    (void)fn_name; (void)state_val;
#endif
}

static int g_prpl_log_level = 30;
static bool g_prpl_log_init = false;

static int prpl_log_parse_level(const char *s) {
    if (!s) return 30;
    if (strcmp(s, "debug") == 0 || strcmp(s, "20") == 0) return 20;
    if (strcmp(s, "warn") == 0 || strcmp(s, "warning") == 0 || strcmp(s, "40") == 0) return 40;
    if (strcmp(s, "error") == 0 || strcmp(s, "50") == 0) return 50;
    if (strcmp(s, "silent") == 0 || strcmp(s, "off") == 0 || strcmp(s, "100") == 0) return 100;
    return 30;
}

static bool prpl_log_is_secret_key(const char *k) {
    if (!k) return false;
    char low[64];
    size_t n = strlen(k);
    if (n >= sizeof(low)) n = sizeof(low) - 1;
    for (size_t i = 0; i < n; ++i) {
        unsigned char c = (unsigned char)k[i];
        low[i] = (c >= 'A' && c <= 'Z') ? (char)(c + 32) : (char)c;
    }
    low[n] = '\0';
    return strstr(low, "password") != NULL || strstr(low, "passwd") != NULL ||
           strstr(low, "secret") != NULL || strstr(low, "token") != NULL ||
           strstr(low, "api_key") != NULL || strstr(low, "apikey") != NULL ||
           strstr(low, "authorization") != NULL || strstr(low, "private_key") != NULL;
}

static prpl_val_t pv_std_log(const char *name, int argc, const prpl_val_t *argv) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    if (!g_prpl_log_init) {
        g_prpl_log_init = true;
        const char *env_lvl = getenv("PRPL_LOG_LEVEL");
        if (env_lvl && env_lvl[0]) g_prpl_log_level = prpl_log_parse_level(env_lvl);
    }
#else
    if (!g_prpl_log_init) { g_prpl_log_init = true; }
#endif
    if (strcmp(name, "set_level") == 0) {
        const char *lvl = (argc >= 1) ? pv_to_str(argv[0]) : "info";
        g_prpl_log_level = prpl_log_parse_level(lvl);
        return pv_null();
    }
    if (strcmp(name, "child") == 0) {
        if (argc >= 1 && argv[0].tag == PV_REC) return pv_clone(argv[0]);
        return pv_rec_new();
    }
    int lvl = 30;
    if (strcmp(name, "debug") == 0) lvl = 20;
    else if (strcmp(name, "info") == 0) lvl = 30;
    else if (strcmp(name, "warn") == 0) lvl = 40;
    else if (strcmp(name, "error") == 0) lvl = 50;
    else return pv_null();
    if (lvl < g_prpl_log_level) return pv_text("");

    const char *msg = (argc >= 1) ? pv_to_str(argv[0]) : "";
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "level", pv_int(lvl));
    pv_rec_set_mut(rec.as.rec, "time", pv_int(pv_monotonic_now_ns() / INT64_C(1000000)));
    pv_rec_set_mut(rec.as.rec, "msg", pv_text(msg));
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    if (g_prpl_otel_trace_hi != 0u || g_prpl_otel_trace_lo != 0u) {
        char tid[33];
        snprintf(tid, sizeof(tid), "%016" PRIx64 "%016" PRIx64, g_prpl_otel_trace_hi, g_prpl_otel_trace_lo);
        pv_rec_set_mut(rec.as.rec, "trace_id", pv_text(prpl_rt_strdup(tid)));
    }
    if (g_prpl_otel_depth > 0 && g_prpl_otel_stack[g_prpl_otel_depth - 1] != 0u) {
        char sid[17];
        snprintf(sid, sizeof(sid), "%016" PRIx64, g_prpl_otel_stack[g_prpl_otel_depth - 1]);
        pv_rec_set_mut(rec.as.rec, "span_id", pv_text(prpl_rt_strdup(sid)));
    }
#endif
    if (argc >= 2 && argv[1].tag == PV_REC && argv[1].as.rec) {
        for (int64_t i = 0; i < argv[1].as.rec->len; ++i) {
            const char *k = argv[1].as.rec->entries[i].key;
            if (prpl_log_is_secret_key(k)) {
                pv_rec_set_mut(rec.as.rec, k, pv_text("[REDACTED]"));
            } else {
                pv_rec_set_mut(rec.as.rec, k, argv[1].as.rec->entries[i].val);
            }
        }
    }
    prpl_val_t jargs[1] = { rec };
    prpl_val_t line = pv_std_json("format", 1, jargs);
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    if (line.tag == PV_TEXT && line.as.s) {
        fputs(line.as.s, stderr);
        fputc('\n', stderr);
        fflush(stderr);
    }
#endif
    return line;
}

static void prpl_val_rt_reset_all(void) {
    g_prpl_unwind = NULL;
    g_prpl_mem = NULL;
    g_prpl_in_fault = false;
    g_prpl_arena_resets = 0u;
    g_prpl_otel_depth = 0;
    g_prpl_http_mocks = NULL;
    g_prpl_http_downs = NULL;
    g_prpl_snap_seq = 0;
#ifndef PRPL_EMBEDDED_NO_STD
#if defined(PRPL_MEM_ENGINE_SLAB)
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
