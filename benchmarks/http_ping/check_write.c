// Exhaust all legal nonempty output queue lengths and successful partial writes.
// The socket model may accept any positive prefix up to the requested length.
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

extern size_t nondet_size(void);
extern bool nondet_bool(void);
static size_t accepted;
static ssize_t model_send(int fd, const void *buf, size_t n, int flags) {
    (void)fd;
    assert(flags == MSG_NOSIGNAL);
    assert(n > 0 && __CPROVER_r_ok(buf, n));
    accepted = nondet_size();
    __CPROVER_assume(accepted > 0 && accepted <= n);
    return (ssize_t)accepted;
}

#define send model_send

#include "../../crates/prpl-backend-c11/c_src/http_fixed.c"

int main(void) {
    fx_conn c = {0};
    struct pollfd fd = {.fd = 3, .revents = POLLOUT};
    fx_config cfg = {0};
    size_t queued = nondet_size(), sent = nondet_size();
    __CPROVER_assume(sent < queued && queued <= FX_QUEUE);
    c.sent = sent;
    c.queued = queued;
    c.closing = nondet_bool();
    bool keep = fx_step(&fd, &c, &cfg, 1);
    assert(accepted > 0 && accepted <= queued - sent);
    if (accepted == queued - sent) {
        assert(keep == !c.closing);
        if (keep)
            assert(c.sent == 0 && c.queued == 0 && fd.events == POLLIN && c.since == 1);
    } else {
        assert(keep && c.sent == sent + accepted && c.queued == queued && fd.events == POLLOUT);
        assert(c.queued - c.sent == queued - sent - accepted);
    }
}
