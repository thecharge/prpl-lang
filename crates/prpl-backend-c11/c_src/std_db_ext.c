/* Pure-MIT ISO C11 std/db PostgreSQL v3 COPY FROM STDIN streaming & LISTEN/NOTIFY extensions. */

#if defined(PRPL_ENABLE_DB)

#if !defined(_WIN32) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <poll.h>
#endif

static bool prpl_pg_valid_ident(const char *s) {
    if (!s || !s[0])
        return false;
    for (size_t i = 0; s[i]; i++) {
        char c = s[i];
        bool ok =
            (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
        if (!ok)
            return false;
    }
    return true;
}

static prpl_val_t prpl_pg_copy_in(const char *dsn_raw, const char *copy_sql, const char *data) {
    prpl_pg_dsn dsn;
    if (!prpl_pg_parse_dsn(dsn_raw, &dsn))
        return pv_err("DbError", PRPL_MSG_DB_DRIVER_UNAVAILABLE);
    const char *err_msg = PRPL_MSG_DB_PROTOCOL_ERROR;
    prpl_pg_conn conn = {.fd = -1, .ssl = NULL, .ssl_ctx = NULL};
    int slot = -1;
    if (!prpl_pg_pool_checkout_mode(dsn_raw, &dsn, &conn, &slot, true, NULL, &err_msg))
        return pv_err("DbError", err_msg);
    if (!prpl_pg_send_frame(&conn, 'Q', (const uint8_t *)copy_sql, strlen(copy_sql) + 1u)) {
        prpl_pg_pool_release_mode(&conn, slot, false, true);
        return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
    }
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(&conn, &tag, &len);
        if (!body) {
            prpl_pg_pool_release_mode(&conn, slot, false, true);
            return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
        }
        if (tag == 'G') {
            free(body);
            break;
        }
        if (tag == 'E') {
            err_msg = prpl_pg_err_text(body, len);
            free(body);
            prpl_pg_pool_release_mode(&conn, slot, false, true);
            return pv_err("DbError", err_msg);
        }
        free(body);
    }
    size_t dlen = data ? strlen(data) : 0u;
    for (size_t off = 0u; off < dlen; off += 65536u) {
        size_t chunk = (dlen - off) > 65536u ? 65536u : (dlen - off);
        if (!prpl_pg_send_frame(&conn, 'd', (const uint8_t *)(data + off), chunk)) {
            prpl_pg_pool_release_mode(&conn, slot, false, true);
            return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
        }
    }
    if (!prpl_pg_send_frame(&conn, 'c', NULL, 0u)) {
        prpl_pg_pool_release_mode(&conn, slot, false, true);
        return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
    }
    bool conn_ok = false;
    prpl_val_t res = prpl_pg_collect(&conn, false, &conn_ok, NULL);
    prpl_pg_pool_release_mode(&conn, slot, conn_ok, true);
    return res;
}

static prpl_val_t prpl_pg_parse_notify(const uint8_t *body, size_t len) {
    if (len < 6u)
        return pv_null();
    int64_t pid = (int64_t)(int32_t)prpl_be32_get(body);
    const char *ch = (const char *)(body + 4u);
    size_t ch_len = strnlen(ch, len - 4u);
    const char *pl = (4u + ch_len + 1u < len) ? (const char *)(body + 4u + ch_len + 1u) : "";
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("pid"), pv_int(pid));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("channel"), pv_text(prpl_rt_strdup(ch)));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("payload"), pv_text(prpl_rt_strdup(pl)));
    return rec;
}

static void prpl_pg_poll_notifies(prpl_pg_conn *conn, prpl_val_t out, int64_t timeout_ms) {
    int wait_ms = (int)(timeout_ms > 0 ? (timeout_ms > 30000 ? 30000 : timeout_ms) : 1);
    for (;;) {
        struct pollfd pfd = {.fd = conn->fd, .events = POLLIN, .revents = 0};
        if (poll(&pfd, 1, wait_ms) <= 0 || !(pfd.revents & POLLIN))
            break;
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(conn, &tag, &len);
        if (!body)
            break;
        if (tag == 'A')
            pv_list_push_mut(out.as.list, prpl_pg_parse_notify(body, len));
        free(body);
        wait_ms = 10;
    }
}

static prpl_val_t prpl_pg_listen(const char *dsn_raw, const char *channel, int64_t timeout_ms) {
    if (!prpl_pg_valid_ident(channel))
        return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
    prpl_pg_dsn dsn;
    if (!prpl_pg_parse_dsn(dsn_raw, &dsn))
        return pv_err("DbError", PRPL_MSG_DB_DRIVER_UNAVAILABLE);
    const char *err_msg = PRPL_MSG_DB_PROTOCOL_ERROR;
    prpl_pg_conn conn = {.fd = -1, .ssl = NULL, .ssl_ctx = NULL};
    int slot = -1;
    if (!prpl_pg_pool_checkout_mode(dsn_raw, &dsn, &conn, &slot, false, NULL, &err_msg))
        return pv_err("DbError", err_msg);
    char q[160];
    int qn = snprintf(q, sizeof(q), "LISTEN %s", channel);
    if (qn <= 0 || !prpl_pg_send_frame(&conn, 'Q', (const uint8_t *)q, (size_t)qn + 1u)) {
        prpl_pg_pool_release_mode(&conn, slot, false, false);
        return pv_err("DbError", PRPL_MSG_DB_QUERY_FAILED);
    }
    prpl_val_t out = pv_list_new();
    for (;;) {
        uint8_t tag = 0;
        size_t len = 0;
        uint8_t *body = prpl_pg_read_frame(&conn, &tag, &len);
        if (!body) {
            prpl_pg_pool_release_mode(&conn, slot, false, false);
            return pv_err("DbError", PRPL_MSG_DB_PROTOCOL_ERROR);
        }
        if (tag == 'A')
            pv_list_push_mut(out.as.list, prpl_pg_parse_notify(body, len));
        else if (tag == 'E') {
            err_msg = prpl_pg_err_text(body, len);
            free(body);
            prpl_pg_pool_release_mode(&conn, slot, false, false);
            return pv_err("DbError", err_msg);
        }
        free(body);
        if (tag == 'Z')
            break;
    }
    prpl_pg_poll_notifies(&conn, out, timeout_ms);
    prpl_pg_pool_release_mode(&conn, slot, false, false);
    return out;
}

#endif
