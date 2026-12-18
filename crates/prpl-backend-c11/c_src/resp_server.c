#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#define PRPL_RESP_BUF_CAP 16384u
#define PRPL_RESP_MAX_ARGS 16u
#define PRPL_RESP_MAX_SUBS 16u
#define PRPL_RESP_CHAN_MAX 128u

typedef struct {
    int fd;
    size_t len;
    char buf[PRPL_RESP_BUF_CAP];
    size_t sub_count;
    char subs[PRPL_RESP_MAX_SUBS][PRPL_RESP_CHAN_MAX];
} prpl_resp_client;

typedef struct {
    const char *items[PRPL_RESP_MAX_ARGS];
    size_t lens[PRPL_RESP_MAX_ARGS];
    size_t argc;
    size_t consumed;
} prpl_resp_cmd;

static bool prpl_resp_eq_ci(const char *a, size_t alen, const char *lit) {
    size_t llen = strlen(lit);
    if (alen != llen)
        return false;
    for (size_t i = 0; i < alen; ++i) {
        char ca = a[i];
        if (ca >= 'a' && ca <= 'z')
            ca = (char)(ca - 32);
        if (ca != lit[i])
            return false;
    }
    return true;
}

static int prpl_resp_parse_array(const char *buf, size_t len, prpl_resp_cmd *cmd) {
    const char *eol = memchr(buf, '\n', len);
    if (!eol || eol == buf || eol[-1] != '\r')
        return 0;
    long count = strtol(buf + 1, NULL, 10);
    if (count <= 0 || (size_t)count > PRPL_RESP_MAX_ARGS)
        return -1;
    size_t pos = (size_t)(eol - buf) + 1u;
    cmd->argc = 0;
    for (size_t i = 0; i < (size_t)count; ++i) {
        if (pos >= len)
            return 0;
        if (buf[pos] != '$')
            return -1;
        const char *beol = memchr(buf + pos, '\n', len - pos);
        if (!beol || beol == buf + pos || beol[-1] != '\r')
            return 0;
        long blen = strtol(buf + pos + 1, NULL, 10);
        if (blen < 0 || (size_t)blen > PRPL_RESP_BUF_CAP)
            return -1;
        size_t data_pos = (size_t)(beol - buf) + 1u;
        if (data_pos + (size_t)blen + 2u > len)
            return 0;
        cmd->items[cmd->argc] = buf + data_pos;
        cmd->lens[cmd->argc] = (size_t)blen;
        ++cmd->argc;
        pos = data_pos + (size_t)blen + 2u;
    }
    cmd->consumed = pos;
    return 1;
}

static int prpl_resp_parse_inline(const char *buf, size_t len, prpl_resp_cmd *cmd) {
    const char *eol = memchr(buf, '\n', len);
    if (!eol)
        return 0;
    size_t line_len = (size_t)(eol - buf);
    if (line_len && buf[line_len - 1u] == '\r')
        --line_len;
    cmd->argc = 0;
    size_t pos = 0;
    while (pos < line_len && cmd->argc < PRPL_RESP_MAX_ARGS) {
        while (pos < line_len && (buf[pos] == ' ' || buf[pos] == '\t'))
            ++pos;
        if (pos >= line_len)
            break;
        size_t start = pos;
        while (pos < line_len && buf[pos] != ' ' && buf[pos] != '\t')
            ++pos;
        cmd->items[cmd->argc] = buf + start;
        cmd->lens[cmd->argc] = pos - start;
        ++cmd->argc;
    }
    cmd->consumed = (size_t)(eol - buf) + 1u;
    return 1;
}

static int prpl_resp_parse(const char *buf, size_t len, prpl_resp_cmd *cmd) {
    if (!len)
        return 0;
    if (buf[0] == '*')
        return prpl_resp_parse_array(buf, len, cmd);
    return prpl_resp_parse_inline(buf, len, cmd);
}

static bool prpl_resp_has_sub(const prpl_resp_client *c, const char *ch, size_t clen) {
    for (size_t i = 0; i < c->sub_count; ++i) {
        if (strlen(c->subs[i]) == clen && memcmp(c->subs[i], ch, clen) == 0)
            return true;
    }
    return false;
}

static void prpl_resp_send_sub(int fd, const char *kind, const char *ch, size_t clen,
                               size_t count) {
    char out[512];
    int n = snprintf(out, sizeof(out), "*3\r\n$%zu\r\n%s\r\n$%zu\r\n%.*s\r\n:%zu\r\n", strlen(kind),
                     kind, clen, (int)clen, ch, count);
    if (n > 0 && (size_t)n < sizeof(out))
        prpl_http_send_all(fd, out, (size_t)n);
}

static void prpl_resp_subscribe(prpl_resp_client *c, const prpl_resp_cmd *cmd) {
    for (size_t i = 1; i < cmd->argc; ++i) {
        size_t clen = cmd->lens[i];
        if (!clen || clen >= PRPL_RESP_CHAN_MAX)
            continue;
        if (!prpl_resp_has_sub(c, cmd->items[i], clen) && c->sub_count < PRPL_RESP_MAX_SUBS) {
            memcpy(c->subs[c->sub_count], cmd->items[i], clen);
            c->subs[c->sub_count][clen] = '\0';
            ++c->sub_count;
        }
        prpl_resp_send_sub(c->fd, "subscribe", cmd->items[i], clen, c->sub_count);
    }
}

static void prpl_resp_unsubscribe(prpl_resp_client *c, const prpl_resp_cmd *cmd) {
    for (size_t i = 1; i < cmd->argc; ++i) {
        size_t clen = cmd->lens[i];
        for (size_t j = 0; j < c->sub_count; ++j) {
            if (strlen(c->subs[j]) == clen && memcmp(c->subs[j], cmd->items[i], clen) == 0) {
                --c->sub_count;
                if (j < c->sub_count)
                    memcpy(c->subs[j], c->subs[c->sub_count], PRPL_RESP_CHAN_MAX);
                break;
            }
        }
        prpl_resp_send_sub(c->fd, "unsubscribe", cmd->items[i], clen, c->sub_count);
    }
}

static void prpl_resp_publish(prpl_resp_client *clients, size_t nclients, prpl_resp_client *sender,
                              const prpl_resp_cmd *cmd) {
    if (cmd->argc < 3) {
        const char *err = "-ERR wrong number of arguments\r\n";
        prpl_http_send_all(sender->fd, err, strlen(err));
        return;
    }
    const char *ch = cmd->items[1];
    size_t clen = cmd->lens[1];
    const char *msg = cmd->items[2];
    size_t mlen = cmd->lens[2];
    char head[384];
    int hlen = snprintf(head, sizeof(head), "*3\r\n$7\r\nmessage\r\n$%zu\r\n%.*s\r\n$%zu\r\n", clen,
                        (int)clen, ch, mlen);
    size_t delivered = 0;
    for (size_t i = 0; i < nclients; ++i) {
        if (!prpl_resp_has_sub(&clients[i], ch, clen))
            continue;
        if (hlen > 0 && (size_t)hlen < sizeof(head) &&
            prpl_http_send_all(clients[i].fd, head, (size_t)hlen) &&
            prpl_http_send_all(clients[i].fd, msg, mlen) &&
            prpl_http_send_all(clients[i].fd, "\r\n", 2u)) {
            ++delivered;
        }
    }
    char reply[64];
    int rlen = snprintf(reply, sizeof(reply), ":%zu\r\n", delivered);
    if (rlen > 0 && (size_t)rlen < sizeof(reply))
        prpl_http_send_all(sender->fd, reply, (size_t)rlen);
}

static bool prpl_resp_dispatch_prpl(prpl_val_t handler, int fd, const prpl_resp_cmd *cmd) {
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_val_t words = pv_list_new();
    for (size_t i = 0; i < cmd->argc; ++i) {
        char *w = prpl_rt_alloc(cmd->lens[i] + 1u);
        memcpy(w, cmd->items[i], cmd->lens[i]);
        w[cmd->lens[i]] = '\0';
        pv_list_push_mut(words.as.list, pv_text(w));
    }
    prpl_val_t req = pv_rec_new();
    pv_rec_set_mut(req.as.rec, "method", pv_text("RESP"));
    pv_rec_set_mut(req.as.rec, "words", words);
    prpl_val_t res = pv_call_val(handler, 1, &req);
    const char *out = "-ERR internal\r\n";
    if (res.tag == PV_REC && res.as.rec) {
        prpl_val_t bv = pv_rec_get_field(res, "body");
        if (bv.tag == PV_TEXT && bv.as.s)
            out = bv.as.s;
    } else if (res.tag == PV_TEXT && res.as.s) {
        out = res.as.s;
    }
    bool ok = prpl_http_send_all(fd, out, strlen(out));
    prpl_scope_end(&scope, pv_null(), true);
    return ok;
}

static bool prpl_resp_exec_cmd(prpl_resp_client *clients, size_t nclients, prpl_resp_client *c,
                               const prpl_resp_cmd *cmd, prpl_val_t handler) {
    if (prpl_resp_eq_ci(cmd->items[0], cmd->lens[0], "SUBSCRIBE")) {
        prpl_resp_subscribe(c, cmd);
        return true;
    }
    if (prpl_resp_eq_ci(cmd->items[0], cmd->lens[0], "UNSUBSCRIBE")) {
        prpl_resp_unsubscribe(c, cmd);
        return true;
    }
    if (prpl_resp_eq_ci(cmd->items[0], cmd->lens[0], "PUBLISH")) {
        prpl_resp_publish(clients, nclients, c, cmd);
        return true;
    }
    return prpl_resp_dispatch_prpl(handler, c->fd, cmd);
}

static bool prpl_resp_step_client(prpl_resp_client *clients, size_t nclients, size_t idx,
                                  prpl_val_t handler, int64_t *served, int64_t maximum) {
    prpl_resp_client *c = &clients[idx];
    if (c->len >= PRPL_RESP_BUF_CAP)
        return false;
    ssize_t n = recv(c->fd, c->buf + c->len, PRPL_RESP_BUF_CAP - c->len, 0);
    if (n <= 0)
        return n < 0 && (errno == EINTR || errno == EAGAIN);
    c->len += (size_t)n;
    for (;;) {
        prpl_resp_cmd cmd;
        int rc = prpl_resp_parse(c->buf, c->len, &cmd);
        if (rc <= 0)
            return rc == 0;
        if (cmd.argc > 0) {
            if (!prpl_resp_exec_cmd(clients, nclients, c, &cmd, handler))
                return false;
            ++(*served);
        }
        if (cmd.consumed < c->len)
            memmove(c->buf, c->buf + cmd.consumed, c->len - cmd.consumed);
        c->len -= cmd.consumed;
        if (maximum > 0 && *served >= maximum)
            return true;
    }
}

static void prpl_resp_accept_one(int listener, prpl_resp_client *clients, size_t *nclients) {
    int fd = accept(listener, NULL, NULL);
    if (fd < 0)
        return;
    if (*nclients >= PRPL_HTTP_CONNECTIONS) {
        close(fd);
        return;
    }
    int yes = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
    memset(&clients[*nclients], 0, sizeof(clients[*nclients]));
    clients[*nclients].fd = fd;
    ++(*nclients);
}

static void prpl_resp_poll_ready(prpl_resp_client *clients, size_t *nclients,
                                 const struct pollfd *pfds, prpl_val_t handler, int64_t *served,
                                 int64_t maximum) {
    for (size_t i = *nclients; i > 0; --i) {
        if (!(pfds[i].revents & (POLLIN | POLLHUP | POLLERR)))
            continue;
        if (!prpl_resp_step_client(clients, *nclients, i - 1u, handler, served, maximum)) {
            close(clients[i - 1u].fd);
            --(*nclients);
            if (i - 1u < *nclients)
                clients[i - 1u] = clients[*nclients];
        }
        if (maximum > 0 && *served >= maximum)
            break;
    }
}

static prpl_val_t pv_std_resp_serve(const char *addr, prpl_val_t handler, int64_t maximum) {
    if (handler.tag != PV_FN || !handler.as.cl.fn)
        return pv_err("HttpError", PRPL_MSG_HTTP_SERVE_REQUIRES_A_HANDLER_FUNCTION);
    int listener = -1;
    const char *err = prpl_http_listen(addr, &listener);
    if (err)
        return pv_err("HttpError", err);
    prpl_resp_client *clients = calloc(PRPL_HTTP_CONNECTIONS, sizeof(*clients));
    struct pollfd pfds[PRPL_HTTP_CONNECTIONS + 1u];
    if (!clients) {
        close(listener);
        return pv_err("HttpError", PRPL_MSG_OUT_OF_MEMORY);
    }
    size_t nclients = 0;
    int64_t served = 0;
    while (maximum <= 0 || served < maximum) {
        pfds[0] = (struct pollfd){.fd = listener, .events = POLLIN};
        for (size_t i = 0; i < nclients; ++i)
            pfds[i + 1u] = (struct pollfd){.fd = clients[i].fd, .events = POLLIN};
        if (poll(pfds, nclients + 1u, 100) <= 0)
            continue;
        if (pfds[0].revents & POLLIN)
            prpl_resp_accept_one(listener, clients, &nclients);
        prpl_resp_poll_ready(clients, &nclients, pfds, handler, &served, maximum);
    }
    for (size_t i = 0; i < nclients; ++i)
        close(clients[i].fd);
    free(clients);
    close(listener);
    return pv_int(served);
}
#endif
