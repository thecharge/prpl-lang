#include <assert.h>
// Use real sockets and the generated request path. No timing assumption about parking.
typedef struct {
    prpl_http_server *server;
    int pair[2];
    pthread_t thread;
} fence_reader;

static void *read_fence(void *opaque) {
    fence_reader *reader = opaque;
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_val_t request = pv_rec_new();
    pv_rec_set_mut(request.as.rec, "method", pv_text("GET"));
    pv_rec_set_mut(request.as.rec, "path", pv_text("/status"));
    assert(prpl_http_reader(reader->server->handler, reader->server->limits.reads, request));
    prpl_http_tail tail = {0};
    assert(!prpl_http_apply(reader->server, &scope, reader->pair[1], request, false, &tail));
    assert(!tail.bytes);
    close(reader->pair[1]);
    prpl_rt_thread_cleanup();
    return NULL;
}

static void test_fence(prpl_http_server *server, bool fault) {
    fence_reader readers[PRPL_HTTP_WORKERS];
    atomic_store(&server->stop, false);
    atomic_store(&server->failed, false);
    atomic_store(&server->draining, true);
    for (unsigned i = 0; i < PRPL_HTTP_WORKERS; ++i) {
        readers[i].server = server;
        assert(!socketpair(AF_UNIX, SOCK_STREAM, 0, readers[i].pair));
        assert(!pthread_create(&readers[i].thread, NULL, read_fence, &readers[i]));
    }
    for (unsigned i = 0; i < 5000 && atomic_load(&server->parked) < PRPL_HTTP_WORKERS; ++i)
        nanosleep(&(struct timespec){.tv_nsec = 1000000}, NULL);
    assert(atomic_load(&server->parked) == PRPL_HTTP_WORKERS);
    if (fault) {
        prpl_http_maintain(server);
        assert(atomic_load(&server->failed));
    } else {
        atomic_store(&server->stop, true);
        prpl_http_wake(server);
    }
    for (unsigned i = 0; i < PRPL_HTTP_WORKERS; ++i) {
        assert(!pthread_join(readers[i].thread, NULL));
        char reply[sizeof(PRPL_HTTP_CONFLICT)] = {0};
        ssize_t n = recv(readers[i].pair[0], reply, sizeof(reply), MSG_WAITALL);
        assert(n == (fault ? (ssize_t)strlen(PRPL_HTTP_CONFLICT) : 0));
        assert(!fault || !strcmp(reply, PRPL_HTTP_CONFLICT));
        close(readers[i].pair[0]);
    }
    assert(!atomic_load(&server->parked));
    atomic_store(&server->stop, false);
    atomic_store(&server->failed, false);
    atomic_store(&server->draining, false);
}

// A discarded scope must leave both the transport and scheduler untouched.
static void test_admission(prpl_http_server *server) {
    int pair[2];
    assert(!socketpair(AF_UNIX, SOCK_STREAM, 0, pair));
    prpl_http_receipt receipt = {.server = server, .append = true, .fence_reads = true};
    receipt.output.fd = pair[1];
    prpl_http_prepare(&receipt.output, pv_null(), false);
    for (int commit = 0; commit <= 1; ++commit) {
        prpl_scope scope;
        prpl_scope_begin(&scope);
        scope.committed = prpl_http_admit_reply;
        scope.context = &receipt;
        prpl_scope_end(&scope, pv_null(), commit != 0);
        assert(atomic_load(&server->queued) == (unsigned)commit);
        assert(atomic_load(&server->pending) == commit);
        assert(atomic_load(&server->fence_reads) == commit);
        char response[sizeof(receipt.output.head)];
        ssize_t got = recv(pair[0], response, sizeof(response), MSG_DONTWAIT);
        if (commit) {
            size_t header = (size_t)receipt.output.length;
            assert(got == (ssize_t)(header + receipt.output.size));
            assert(!memcmp(response, receipt.output.head, header));
            assert(!memcmp(response + header, receipt.output.body, receipt.output.size));
        } else {
            assert(got < 0 && (errno == EAGAIN || errno == EWOULDBLOCK));
        }
    }
    close(pair[0]);
    close(pair[1]);
    atomic_store(&server->queued, 0);
    atomic_store(&server->pending, false);
    atomic_store(&server->fence_reads, false);
    puts("Rollback admitted nothing. Commit scheduled one batch and sent one reply.");
}

static void test_capacity(prpl_http_server *server) {
    atomic_store(&server->stop, false);
    atomic_store(&server->failed, false);
    atomic_store(&server->queued, PRPL_MAINTENANCE_CAPACITY);
    assert(prpl_http_blocked(server, false));
    assert(!prpl_http_blocked(server, true));
    atomic_store(&server->queued, 0);
    assert(!prpl_http_blocked(server, false));
}

static unsigned ticks;
static prpl_val_t endless(prpl_vrec_t *env, int count, const prpl_val_t *args) {
    ++ticks;
    return pv_bool(true);
}

static void test_depth(prpl_http_server *server) {
    assert(!prpl_http_replay(pv_fn(endless, NULL), 3) && ticks == 3);
    prpl_in_maintenance = true;
    assert(!prpl_http_startup(pv_fn(endless, NULL)));
    prpl_http_maintain(server);
    assert(atomic_load(&server->failed));
    prpl_in_maintenance = false;
    prpl_cap_job jobs[PRPL_MAX_DISPATCH_DEPTH + 1] = {0};
    for (size_t i = 0; i < PRPL_MAX_DISPATCH_DEPTH; ++i)
        prpl_cap_submit(&jobs[i], NULL, NULL, 1);
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (!setjmp(guard.jb)) {
        prpl_cap_submit(&jobs[PRPL_MAX_DISPATCH_DEPTH], NULL, NULL, 1);
        assert(false);
    }
    g_prpl_unwind = guard.prev;
    g_prpl_in_fault = false;
    for (size_t i = PRPL_MAX_DISPATCH_DEPTH; i; --i)
        prpl_cap_finish(&jobs[i - 1]);
    assert(!prpl_dispatch_depth);
}
