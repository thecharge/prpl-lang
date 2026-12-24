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

#include "../../crates/prpl-backend-c11/c_src/http_authority.c"
#include "../../crates/prpl-backend-c11/c_src/http_fixed.c"

static const char get[] = "GET /ok HTTP/1.1\r\nHost: localhost\r\n\r\n";
static fx_config cfg = {.path = "/ok", .path_len = 3, .reply = "ok", .size = 2};

static void split_requests(void) {
    char pair[2 * sizeof(get)];
    size_t n = sizeof(get) - 1;
    memcpy(pair, get, n);
    memcpy(pair + n, get, n);
    for (size_t split = 0; split <= 2 * n; ++split) {
        fx_conn c = {0};
        memcpy(c.input, pair, split);
        c.used = split;
        fx_batch(&c, &cfg);
        assert(c.queued == 2 * (split / n));
        memcpy(c.input + c.used, pair + split, 2 * n - split);
        c.used += 2 * n - split;
        fx_batch(&c, &cfg);
        assert(!c.used && !c.closing && c.queued == 4 && !memcmp(c.output, "okok", 4));
    }
}

static void queue_boundary(void) {
    fx_conn c = {.used = sizeof(get) - 1, .queued = FX_QUEUE - FX_MAX_REPLY + 1};
    memcpy(c.input, get, c.used);
    fx_batch(&c, &cfg);
    assert(c.used == sizeof(get) - 1);
    cfg.size = FX_MAX_REPLY;
    --c.queued;
    fx_batch(&c, &cfg);
    assert(c.used == 0 && c.queued == FX_QUEUE);
    cfg.size = 2;
}

int main(void) {
    assert(fx_serve(0, "/ok", "a") < 0);
    assert(fx_serve(65536, "/ok", "a") < 0);
    assert(fx_serve(12345, "bad", "a") < 0);
    assert(fx_serve(12345, "/bad\n", "a") < 0);
    split_requests();
    queue_boundary();
    fx_conn full = {.used = FX_HEAD};
    memset(full.input, 'b', FX_HEAD);
    fx_batch(&full, &cfg);
    assert(full.closing && full.queued == sizeof(fx_invalid) - 1);
    puts("All split points, full input, queue limits and setup checks passed.");
}
