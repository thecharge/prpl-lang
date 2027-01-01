#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <fcntl.h>
#include <poll.h>
#ifdef __linux__
#include <sys/epoll.h>
#endif
typedef struct {
    _Alignas(64) pthread_rwlock_t lock;
} prpl_http_shard_lock;
typedef struct {
    int listener;
    int64_t maximum;
    bool stateless, use_shards;
    unsigned depth;
    prpl_val_t handler;
    prpl_http_limits limits;
    prpl_vboard_t *pinned[PRPL_MAINTENANCE_CAPACITY];
    size_t pins, worker_count;
    prpl_http_worker_slot *workers;
    prpl_storage parent;
    prpl_scope *outer;
    _Atomic int64_t drain_until;
    atomic_bool stop, pending, failed, draining, processing, fence_reads;
    atomic_uint parked, queued;
    _Atomic uint64_t revision;
    _Alignas(64) _Atomic int64_t available;
    _Alignas(64) _Atomic int64_t served;
    _Alignas(64) atomic_uint waiting_clients;
    _Alignas(64) atomic_uint active_readers;
    _Alignas(64) pthread_rwlock_t state;
    prpl_http_shard_lock shards[PRPL_HTTP_WORKERS];
    _Alignas(64) pthread_mutex_t schedule;
    pthread_cond_t available_work, writer_cv;
    _Alignas(64) pthread_mutex_t writer_mu;
    uint64_t writer_next_ticket, writer_serving_ticket;
} prpl_http_server;
static PRPL_TLS int64_t g_prpl_worker_served = 0;
static PRPL_TLS size_t g_prpl_worker_idx = 0;
static inline pthread_rwlock_t *prpl_http_reader_lock_ptr(prpl_http_server *s) {
    return s->use_shards ? &s->shards[g_prpl_worker_idx].lock : &s->state;
}
static inline void prpl_http_rdlock(prpl_http_server *s) {
    pthread_rwlock_rdlock(prpl_http_reader_lock_ptr(s));
}
static inline void prpl_http_wrlock(prpl_http_server *s) {
    if (!s->use_shards) {
        pthread_rwlock_wrlock(&s->state);
        return;
    }
    for (size_t i = 0; i < s->worker_count; ++i)
        pthread_rwlock_wrlock(&s->shards[i].lock);
}
static inline void prpl_http_unlock_state(prpl_http_server *s, bool reader) {
    if (!s->use_shards) {
        pthread_rwlock_unlock(&s->state);
        return;
    }
    if (reader) {
        pthread_rwlock_unlock(&s->shards[g_prpl_worker_idx].lock);
        return;
    }
    for (size_t i = s->worker_count; i > 0; --i)
        pthread_rwlock_unlock(&s->shards[i - 1].lock);
}
static int prpl_http_decode(int fd, prpl_http_input *in, prpl_http_limits limits, prpl_val_t *req) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb)) {
        g_prpl_unwind = guard.prev;
        g_prpl_in_fault = false;
        return 413;
    }
    prpl_val_t body = pv_null();
    char boundary[PRPL_UPLOAD_BOUNDARY + 1] = {0};
    int status = prpl_upload_boundary(in->bytes, boundary);
    if (!status && boundary[0]) {
        status = limits.uploads ? prpl_upload_receive(fd, in, limits.uploads, boundary) : 400;
        body = pv_rec_new();
    } else if (!status) {
        status = http_read_body(fd, in, limits, &body);
    }
    if (!status) {
        *req = prpl_http_request(in, body);
        if (req->tag != PV_REC)
            status = 400;
        else if (limits.notice_ms)
            pv_rec_set_mut(req->as.rec, "draining", pv_bool(atomic_load(&prpl_http_quiesce)));
    }
    g_prpl_unwind = guard.prev;
    return status;
}
static bool prpl_http_fence(prpl_http_server *server, prpl_val_t result) {
    if (result.tag != PV_REC || prpl_read_depth || server->limits.maintenance.tag != PV_FN)
        return false;
    prpl_val_t drain = pv_rec_get_field(result, "drain_maintenance");
    prpl_val_t workers = pv_rec_get_field(result, "quiesce_workers");
    return (drain.tag == PV_BOOL && drain.as.b) || (workers.tag == PV_BOOL && workers.as.b);
}
static bool prpl_http_append(prpl_http_server *server, prpl_scope *scope, prpl_val_t result) {
    if (!server->pins || result.tag != PV_REC)
        return false;
    prpl_val_t append = pv_rec_get_field(result, "appended");
    if (append.tag != PV_BOOL || !append.as.b)
        return false;
    for (prpl_change *c = scope->changes; c; c = c->next)
        for (size_t i = 0; i < server->pins; ++i)
            if (c->handle.tag == PV_BOARD && c->handle.as.board == server->pinned[i])
                return false;
    return true;
}
static void prpl_http_invalidate(prpl_http_server *server) {
    atomic_fetch_add(&server->revision, 1);
    if (!atomic_load(&server->processing))
        return;
    pthread_mutex_lock(&server->schedule);
    for (size_t i = 0; i < PRPL_MAX_DRAIN_TICKS && atomic_load(&server->processing); ++i)
        pthread_cond_wait(&server->available_work, &server->schedule);
    bool busy = atomic_load(&server->processing);
    pthread_mutex_unlock(&server->schedule);
    if (busy)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_DISPATCH_LIMIT, 0);
}
typedef struct {
    prpl_http_server *server;
    prpl_http_output output;
    bool append, fence_reads;
} prpl_http_receipt;
static PRPL_TLS prpl_http_receipt g_prpl_http_receipt;
static void prpl_http_admit_reply(void *context) {
    prpl_http_receipt *receipt = context;
    prpl_http_server *server = receipt->server;
    if (receipt->append) {
        if (receipt->fence_reads)
            atomic_store(&server->fence_reads, true);
        atomic_fetch_add(&server->queued, 1);
        pthread_mutex_lock(&server->schedule);
        atomic_store(&server->pending, true);
        pthread_cond_broadcast(&server->available_work);
        pthread_mutex_unlock(&server->schedule);
    }
    prpl_http_reply(&receipt->output);
}
static bool prpl_http_invoke(prpl_http_server *server, prpl_scope *scope, prpl_download *download,
                             prpl_val_t req, bool reuse, prpl_http_tail *tail) {
    int fd = download->client;
    size_t saved_call_depth = g_prpl_call_depth;
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb)) {
        g_prpl_unwind = guard.prev;
        g_prpl_call_depth = saved_call_depth;
        if (prpl_current_scope == scope)
            prpl_scope_end(scope, pv_null(), false);
        g_prpl_in_fault = false;
        const char *error = prpl_read_conflict ? PRPL_HTTP_CONFLICT : PRPL_HTTP_HANDLER_ERROR;
        prpl_http_send_all(fd, error, strlen(error));
        return false;
    }
    prpl_val_t result = pv_call_val(server->handler, 1, &req);
    if (prpl_read_conflict) {
        prpl_scope_end(scope, pv_null(), false);
        g_prpl_unwind = guard.prev;
        prpl_http_send_all(fd, PRPL_HTTP_CONFLICT, strlen(PRPL_HTTP_CONFLICT));
        return false;
    }
    bool drain = prpl_http_fence(server, result);
    if (!prpl_read_depth && !prpl_http_append(server, scope, result))
        prpl_http_invalidate(server);
    prpl_http_receipt *receipt = &g_prpl_http_receipt;
    receipt->server = server;
    receipt->output.fd = fd;
    receipt->output.tail = tail;
    receipt->output.length = 0;
    receipt->output.body = NULL;
    receipt->output.size = 0;
    receipt->append = receipt->fence_reads = false;
    prpl_val_t leaf = result.tag == PV_REC ? pv_rec_get_field(result, "download") : pv_null();
    if (prpl_relay_select(&download->relay, server->limits.relays, result)) {
        scope->committed = prpl_relay_pin;
        scope->context = &download->relay;
    } else if (leaf.tag == PV_TEXT) {
        download->leaf = leaf.as.s;
        scope->committed = prpl_download_pin;
        scope->context = download;
    } else {
        receipt->append = !prpl_read_depth && server->limits.inputs.tag == PV_FN &&
                          result.tag == PV_REC && pv_truthy(pv_rec_get_field(result, "appended"));
        receipt->fence_reads = drain;
        if (receipt->append)
            drain = false;
        prpl_http_prepare(&receipt->output, result, reuse);
        scope->committed = prpl_http_admit_reply;
        scope->context = receipt;
    }
    prpl_observe_response(result);
    prpl_scope_end(scope, pv_null(), true);
    if (drain) {
        pthread_mutex_lock(&server->schedule);
        atomic_store(&server->pending, true);
        atomic_store(&server->draining, true);
        pthread_cond_broadcast(&server->available_work);
        pthread_mutex_unlock(&server->schedule);
    }
    g_prpl_unwind = guard.prev;
    return true;
}
static void prpl_http_attach(prpl_http_server *server, prpl_scope *scope) {
    scope->borrowed = true;
    scope->parent = server->parent;
    scope->outer = server->outer;
    g_prpl_live_bytes += server->parent.mark.live;
    prpl_owned_bytes += server->parent.mark.owned;
}
static void prpl_http_detach(prpl_http_server *server) {
    server->parent = prpl_storage_take();
    g_prpl_live_bytes = prpl_owned_bytes = 0;
    prpl_current_scope = NULL;
}
static bool prpl_http_tick(prpl_http_server *server, prpl_scope *scope) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb)) {
        g_prpl_unwind = guard.prev;
        if (prpl_current_scope == scope)
            prpl_scope_end(scope, pv_null(), false);
        g_prpl_in_fault = false;
        return false;
    }
    prpl_val_t more = pv_call_val(server->limits.maintenance, 0, NULL);
    bool ok = more.tag == PV_BOOL;
    prpl_scope_end(scope, pv_null(), ok);
    g_prpl_unwind = guard.prev;
    atomic_store(&server->pending, ok && more.as.b);
    return ok;
}
static void prpl_http_write_budget(bool streaming) {
#if defined(PRPL_MEM_ENGINE_TREE)
    prpl_spare_pages = streaming ? 0u : PRPL_TREE_DEFAULT_SPARES;
    if (streaming)
        prpl_trim_spares();
#else
    (void)streaming;
#endif
}
static void prpl_http_wake(prpl_http_server *server) {
    pthread_mutex_lock(&server->schedule);
    pthread_cond_broadcast(&server->available_work);
    pthread_mutex_unlock(&server->schedule);
    pthread_mutex_lock(&server->writer_mu);
    pthread_cond_broadcast(&server->writer_cv);
    pthread_mutex_unlock(&server->writer_mu);
}
typedef struct {
    prpl_vboard_t *target;
    const prpl_board_map *base;
    prpl_val_t input;
    prpl_board_map *patch;
    prpl_storage scratch;
#if defined(PRPL_MEM_ENGINE_TREE)
    prpl_http_root root;
#endif
    bool ok;
} prpl_http_partition;
typedef struct {
    prpl_http_server *server;
    size_t count;
    prpl_http_partition *parts;
    _Atomic uint64_t revision;
    _Atomic size_t active;
    bool detached, independent, async_committed;
} prpl_http_wave;
static bool prpl_http_portable(const prpl_board_map *patch) {
    for (size_t i = 0; i < patch->capacity; ++i) {
        const prpl_board_slot *slot = &patch->slots[i];
        if (!slot->sequence || slot->deleted)
            continue;
        if (slot->owner && slot->owner->self_contained)
            continue;
        prpl_layout check = {0};
        pv_layout_value(&check, slot->val);
        if (check.external)
            return false;
    }
    return true;
}
static bool prpl_http_build(prpl_http_wave *wave, size_t index) {
    prpl_http_partition *part = &wave->parts[index];
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb)) {
        g_prpl_unwind = guard.prev;
        g_prpl_in_fault = false;
        return false;
    }
    prpl_vboard_t local = {.depth = prpl_depth, .table = pv_board_snapshot(part->base)};
    prpl_val_t args[] = {{.tag = PV_BOARD, .as.board = &local}, pv_int((int64_t)index)};
    prpl_http_limits *limits = &wave->server->limits;
    if (wave->detached) {
        pv_inherit_rows(local.table, part->base);
        prpl_isolated_board = &local;
        args[1] = part->input;
    }
    prpl_val_t result = pv_call_val(wave->detached ? limits->consumer : limits->worker, 2, args);
    part->patch = local.table;
    bool ok = result.tag == PV_BOOL && result.as.b && !prpl_read_conflict &&
              prpl_http_portable(part->patch);
#if defined(PRPL_MEM_ENGINE_TREE)
    if (ok && wave->independent && part->patch->count) {
        size_t count = part->patch->count;
        if (count > SIZE_MAX / sizeof(prpl_root_transfer))
            ok = false;
        else
            part->root.moves = prpl_rt_alloc(count * sizeof(prpl_root_transfer));
    }
#endif
    g_prpl_unwind = guard.prev;
    return ok;
}
static void prpl_http_lane(void *context, size_t index) {
    prpl_http_wave *wave = context;
    prpl_http_partition *part = &wave->parts[index];
    prpl_storage saved = prpl_storage_take();
    prpl_scope *outer = prpl_current_scope;
    unsigned depth = prpl_depth, read = prpl_read_depth;
    bool conflict = prpl_read_conflict, worker = g_prpl_is_worker_thread;
    g_prpl_live_bytes = prpl_owned_bytes = 0;
    prpl_current_scope = NULL;
    g_prpl_is_worker_thread = true;
    prpl_read_conflict = false;
    prpl_read_depth = prpl_depth = wave->server->depth + 1;
    const prpl_vboard_t *previous = prpl_isolated_board;
    part->ok = prpl_http_build(wave, index);
    prpl_isolated_board = previous;
    part->scratch = prpl_storage_take();
#if defined(PRPL_MEM_ENGINE_TREE)
    if (part->ok && wave->independent) {
        g_prpl_live_bytes = prpl_owned_bytes = 0;
        part->ok = prpl_root_prepare(&part->root, part->patch);
    }
#endif
    prpl_storage_restore(saved);
    g_prpl_live_bytes = saved.mark.live;
    prpl_owned_bytes = saved.mark.owned;
    prpl_current_scope = outer;
    prpl_depth = depth;
    prpl_read_depth = read;
    prpl_read_conflict = conflict;
    g_prpl_is_worker_thread = worker;
}
static bool prpl_http_capture(prpl_http_wave *wave) {
    prpl_val_t inputs = wave->server->limits.inputs;
    if (inputs.tag != PV_FN)
        return true;
    prpl_val_t list = pv_call_val(inputs, 0, NULL);
    if (list.tag != PV_LIST || !list.as.list || prpl_read_conflict)
        return false;
    if (!list.as.list->len)
        return true;
    if ((size_t)list.as.list->len != wave->count)
        return false;
    prpl_layout size = {0};
    pv_layout_value(&size, list);
    if (size.external)
        return false;
    prpl_layout copy = {.base = prpl_rt_alloc(size.size)};
    prpl_val_t frozen = pv_layout_value(&copy, list);
    for (size_t i = 0; i < wave->count; ++i)
        wave->parts[i].input = pv_at(frozen.as.list, (int64_t)i);
    wave->detached = true;
    return true;
}
static bool prpl_http_unique_targets(prpl_http_wave *wave, prpl_val_t list, size_t count) {
    for (size_t i = 0; i < count; ++i) {
        prpl_val_t handle = pv_at(list.as.list, i);
        if (handle.tag != PV_BOARD || !handle.as.board || handle.as.board->depth >= prpl_depth)
            return false;
        for (size_t j = 0; j < i; ++j)
            if (wave->parts[j].target == handle.as.board)
                return false;
        wave->parts[i].target = handle.as.board;
        wave->parts[i].base = handle.as.board->table;
    }
    return true;
}
static bool prpl_http_targets(prpl_http_wave *wave) {
    prpl_val_t list = pv_call_val(wave->server->limits.targets, 0, NULL);
    if (prpl_read_conflict || list.tag != PV_LIST || !list.as.list)
        return false;
    size_t count = list.as.list->len;
    if (!count)
        return true;
    if (count > PRPL_MAINTENANCE_CAPACITY)
        return false;
    if (!prpl_http_unique_targets(wave, list, count))
        return false;
    wave->count = count;
    if (!prpl_http_capture(wave))
        return false;
    if (wave->detached)
        return true;
    prpl_run_lanes(count, prpl_http_lane, wave);
    for (size_t i = 0; i < count; ++i)
        if (!wave->parts[i].ok)
            return false;
    return true;
}
static bool prpl_http_plan(prpl_http_wave *wave) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    prpl_read_depth = prpl_depth;
    prpl_read_conflict = false;
    bool ok = false;
    if (setjmp(guard.jb) == 0)
        ok = prpl_http_targets(wave);
    g_prpl_unwind = guard.prev;
    g_prpl_in_fault = prpl_read_conflict = false;
    prpl_read_depth = 0;
    return ok;
}
static bool prpl_http_publish(prpl_http_wave *wave, prpl_scope *scope) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb)) {
        g_prpl_unwind = guard.prev;
        if (prpl_current_scope == scope)
            prpl_scope_end(scope, pv_null(), false);
        g_prpl_in_fault = false;
        return false;
    }
    for (size_t i = 0; i < wave->count; ++i) {
        prpl_http_partition *part = &wave->parts[i];
        prpl_board_write(part->target);
        part->target->table = part->patch;
    }
    prpl_scope_end(scope, pv_null(), true);
    g_prpl_unwind = guard.prev;
    return true;
}
#if defined(PRPL_MEM_ENGINE_TREE)
static void prpl_http_swap_root(void *context, size_t index);
static void prpl_http_async_lane(void *context, size_t index);
#endif
static bool prpl_http_is_batched(const prpl_http_wave *wave) {
    if (!wave->count)
        return false;
    prpl_val_t item = wave->parts[0].input;
    return item.tag == PV_REC && pv_rec_get_field(item, "batches").tag == PV_LIST;
}
static bool prpl_http_consume_wave(prpl_http_wave *wave) {
#if defined(PRPL_MEM_ENGINE_TREE)
    if (wave->detached && wave->independent && prpl_http_is_batched(wave)) {
        wave->async_committed = true;
        atomic_store(&wave->active, wave->count);
        prpl_run_lanes(wave->count, prpl_http_async_lane, wave);
    } else
#endif
        prpl_run_lanes(wave->count, prpl_http_lane, wave);
    atomic_store(&wave->server->processing, false);
    prpl_http_wake(wave->server);
    for (size_t i = 0; i < wave->count; ++i)
        if (!wave->parts[i].ok)
            return false;
    return true;
}
static void prpl_http_pin_wave(prpl_http_wave *wave) {
    prpl_http_server *server = wave->server;
#if defined(PRPL_MEM_ENGINE_TREE)
    wave->independent = true;
    for (size_t i = 0; i < wave->count; ++i) {
        prpl_http_partition *part = &wave->parts[i];
        if (part->base->base || part->base->policy != PRPL_STORAGE_DENSE)
            wave->independent = false;
        part->root.spare = part->target->spare;
    }
#endif
    server->pins = wave->count;
    for (size_t i = 0; i < wave->count; ++i)
        server->pinned[i] = wave->parts[i].target;
    atomic_store(&server->processing, true);
}
#if defined(PRPL_MEM_ENGINE_TREE)
static void prpl_http_swap_root(void *context, size_t index) {
    prpl_http_partition *part = &((prpl_http_wave *)context)->parts[index];
    prpl_root_move(&part->root);
    part->target->spare =
        __atomic_exchange_n(&part->target->table, part->root.next, __ATOMIC_ACQ_REL);
    part->scratch.mark.live -= part->root.transferred;
    part->scratch.mark.owned -= part->root.transferred;
}
#endif
static bool prpl_http_finish_wave(prpl_http_wave *wave, prpl_scope *scope, bool valid) {
    prpl_http_server *server = wave->server;
    if (wave->async_committed) {
        prpl_scope_end(scope, pv_null(), false);
        return true;
    }
#if defined(PRPL_MEM_ENGINE_TREE)
    if (valid && wave->independent)
        prpl_run_lanes(wave->count, prpl_http_swap_root, wave);
#endif
    for (size_t i = 0; i < wave->count; ++i) {
        prpl_http_partition *part = &wave->parts[i];
#if defined(PRPL_MEM_ENGINE_TREE)
        if (valid && wave->independent)
            prpl_root_adopt(&server->parent.mark, &part->root);
        else if (part->root.storage.mark.live) {
            prpl_refund(part->root.storage.mark.live);
            prpl_storage_drop(part->root.storage);
        }
#endif
        prpl_refund(part->scratch.mark.live);
    }
    if (valid && wave->count && !wave->independent) {
        prpl_http_attach(server, scope);
        bool ok = prpl_http_publish(wave, scope);
        prpl_http_detach(server);
        return ok;
    }
    prpl_scope_end(scope, pv_null(), false);
    return true;
}
static void prpl_http_retire_batches(prpl_http_wave *wave) {
#if defined(__GLIBC__) && defined(PRPL_MEM_ENGINE_TREE)
    if (!wave->count && wave->server->limits.inputs.tag == PV_FN)
        malloc_trim(0);
#else
    (void)wave;
#endif
}
static bool prpl_http_partitions(prpl_http_server *server) {
    prpl_http_partition parts[PRPL_MAINTENANCE_CAPACITY] = {0};
    prpl_http_wave wave = {.server = server, .parts = parts};
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_http_rdlock(server);
    uint64_t revision = atomic_load(&server->revision);
    wave.revision = revision;
    if (atomic_exchange(&server->queued, 0))
        prpl_http_wake(server);
    bool ok = prpl_http_plan(&wave);
    if (ok && wave.detached)
        prpl_http_pin_wave(&wave);
    prpl_http_unlock_state(server, true);
    prpl_http_retire_batches(&wave);
    if (ok && wave.detached)
        ok = prpl_http_consume_wave(&wave);
    prpl_http_wrlock(server);
    server->pins = 0;
    bool valid = ok && revision == atomic_load(&server->revision) && !atomic_load(&server->stop);
    if (valid && !wave.count) {
        atomic_store(&server->fence_reads, false);
        prpl_http_wake(server);
    }
    if (valid)
        atomic_store(&server->pending, wave.count != 0);
    ok = prpl_http_finish_wave(&wave, &scope, valid) && ok;
    prpl_http_unlock_state(server, false);
    for (size_t i = 0; i < wave.count; ++i)
        prpl_storage_drop(parts[i].scratch);
    prpl_owned_bytes = 0;
    return ok;
}
static void prpl_http_maintain_once(prpl_http_server *server) {
    if (server->limits.targets.tag == PV_FN && prpl_run_lanes) {
        if (!prpl_http_partitions(server)) {
            atomic_store(&server->failed, true);
            atomic_store(&server->stop, true);
        }
        return;
    }
    prpl_http_wrlock(server);
    if (atomic_load(&server->pending) && !atomic_load(&server->stop)) {
        prpl_scope scope;
        prpl_scope_begin(&scope);
        prpl_http_attach(server, &scope);
        if (!prpl_http_tick(server, &scope)) {
            atomic_store(&server->failed, true);
            atomic_store(&server->stop, true);
        }
        prpl_http_detach(server);
    }
    prpl_http_unlock_state(server, false);
}
static void prpl_http_fail(prpl_http_server *server) {
    atomic_store(&server->failed, true);
    atomic_store(&server->stop, true);
    atomic_store(&server->draining, false);
    prpl_http_wake(server);
}
static void prpl_http_maintain(prpl_http_server *server) {
    if (prpl_in_maintenance || prpl_dispatch_depth) {
        prpl_http_fail(server);
        return;
    }
    prpl_in_maintenance = true;
    prpl_http_maintain_once(server);
    prpl_in_maintenance = false;
    if (atomic_load(&server->failed))
        prpl_http_fail(server);
}
static void *prpl_http_background(void *arg) {
    prpl_http_server *server = arg;
    g_prpl_is_worker_thread = true;
    prpl_credit = &server->available;
    prpl_depth = server->depth;
#if defined(PRPL_MEM_ENGINE_TREE)
    prpl_spare_pages = PRPL_HTTP_SCRATCH;
#endif
    size_t ticks = 0;
    pthread_mutex_lock(&server->schedule);
    while (!atomic_load(&server->stop)) {
        if (!atomic_load(&server->pending)) {
            pthread_cond_wait(&server->available_work, &server->schedule);
            continue;
        }
        pthread_mutex_unlock(&server->schedule);
        if (++ticks > PRPL_MAX_DRAIN_TICKS)
            prpl_http_fail(server);
        else
            prpl_http_maintain(server);
        if (!atomic_load(&server->pending))
            ticks = 0;
        pthread_mutex_lock(&server->schedule);
        if (!atomic_load(&server->pending) && atomic_exchange(&server->draining, false))
            pthread_cond_broadcast(&server->available_work);
    }
    pthread_mutex_unlock(&server->schedule);
    prpl_credit = NULL;
    prpl_rt_thread_cleanup();
    return NULL;
}
static void prpl_http_pin_reader(void) {
#if defined(PRPL_MEM_ENGINE_TREE)
    if (prpl_spare_pages)
        prpl_spare_pages = PRPL_HTTP_SCRATCH;
#endif
    prpl_read_depth = prpl_depth;
}
static bool prpl_http_blocked(prpl_http_server *server, bool reader) {
    return !atomic_load(&server->stop) &&
           (atomic_load(&server->draining) || (reader && atomic_load(&server->fence_reads)) ||
            (!reader && atomic_load(&server->queued) >= PRPL_MAINTENANCE_CAPACITY));
}
static bool prpl_http_wait_readers(prpl_http_server *server, bool reader) {
#if PRPL_ASYNC_FIBERS
    while (g_prpl_reactor && g_prpl_reactor->suspended_reads &&
           (!reader || prpl_http_blocked(server, reader))) {
        if (g_prpl_reactor->closing || !prpl_async_yield_timer(1))
            return false;
    }
#else
    (void)server;
    (void)reader;
#endif
    return true;
}
static bool prpl_http_writer_enter(prpl_http_server *server) {
    if (server->worker_count <= 1u)
        return !atomic_load(&server->stop);
    pthread_mutex_lock(&server->writer_mu);
    uint64_t ticket = server->writer_next_ticket++;
    while (ticket != server->writer_serving_ticket && !atomic_load(&server->stop))
        pthread_cond_wait(&server->writer_cv, &server->writer_mu);
    bool stopped = atomic_load(&server->stop);
    if (stopped && ticket == server->writer_serving_ticket) {
        ++server->writer_serving_ticket;
        pthread_cond_broadcast(&server->writer_cv);
    }
    pthread_mutex_unlock(&server->writer_mu);
    return !stopped;
}
static void prpl_http_writer_leave(prpl_http_server *server) {
    if (server->worker_count <= 1u)
        return;
    pthread_mutex_lock(&server->writer_mu);
    ++server->writer_serving_ticket;
    if (server->writer_next_ticket > server->writer_serving_ticket)
        pthread_cond_broadcast(&server->writer_cv);
    pthread_mutex_unlock(&server->writer_mu);
}
static void prpl_http_park_wait(prpl_http_server *server, bool reader) {
    pthread_mutex_lock(&server->schedule);
    atomic_fetch_add(&server->parked, 1);
    for (unsigned wake = 0; prpl_http_blocked(server, reader) && wake < PRPL_MAX_DRAIN_TICKS;
         ++wake)
        pthread_cond_wait(&server->available_work, &server->schedule);
    atomic_fetch_sub(&server->parked, 1);
    pthread_mutex_unlock(&server->schedule);
}
static inline void prpl_http_acquire_state(prpl_http_server *server, bool reader) {
    bool track = server->limits.maintenance.tag == PV_FN || server->limits.inputs.tag == PV_FN;
    if (track)
        atomic_fetch_add(&server->waiting_clients, 1);
    if (reader)
        prpl_http_rdlock(server);
    else
        prpl_http_wrlock(server);
    if (track && atomic_fetch_sub(&server->waiting_clients, 1) == 1 &&
        atomic_load(&server->pending))
        prpl_http_wake(server);
}
static bool prpl_http_lock_request(prpl_http_server *server, bool reader) {
    if (!reader && (!prpl_http_wait_readers(server, false) || !prpl_http_writer_enter(server)))
        return false;
    for (unsigned attempt = 0;; ++attempt) {
        if (!prpl_http_wait_readers(server, reader)) {
            if (!reader)
                prpl_http_writer_leave(server);
            return false;
        }
        if (attempt == PRPL_MAX_FENCE_RETRIES)
            prpl_http_fail(server);
        prpl_http_acquire_state(server, reader);
        if (!prpl_http_blocked(server, reader))
            break;
        prpl_http_unlock_state(server, reader);
#if PRPL_ASYNC_FIBERS
        if (g_prpl_reactor && g_prpl_reactor->suspended_reads)
            continue;
#endif
        prpl_http_park_wait(server, reader);
    }
    return true;
}
static bool prpl_http_enter(prpl_http_server *server, prpl_scope *scope, int fd, prpl_val_t req,
                            bool *reader) {
    if (prpl_in_maintenance || prpl_dispatch_depth) {
        prpl_scope_end(scope, pv_null(), false);
        prpl_http_send_all(fd, PRPL_HTTP_CONFLICT, strlen(PRPL_HTTP_CONFLICT));
        return false;
    }
    *reader = !server->maximum &&
              (server->stateless || prpl_http_reader(server->handler, server->limits.reads, req));
    if (!prpl_http_lock_request(server, *reader)) {
        prpl_scope_end(scope, pv_null(), false);
        return false;
    }
    if (atomic_load(&server->stop)) {
        prpl_http_unlock_state(server, *reader);
        if (!*reader)
            prpl_http_writer_leave(server);
        prpl_scope_end(scope, pv_null(), false);
        if (atomic_load(&server->failed))
            prpl_http_send_all(fd, PRPL_HTTP_CONFLICT, strlen(PRPL_HTTP_CONFLICT));
        return false;
    }
    return true;
}
static inline void prpl_http_reader_mark(prpl_http_server *s, bool enter) {
    if (!prpl_run_lanes)
        return;
    if (enter) {
        atomic_fetch_add(&s->active_readers, 1);
        prpl_request_readers = &s->active_readers;
    } else {
        prpl_request_readers = NULL;
        atomic_fetch_sub(&s->active_readers, 1);
    }
}
static bool prpl_http_dispatch(prpl_http_server *server, prpl_scope *scope, prpl_download *download,
                               prpl_val_t req, bool reuse, bool reader, prpl_http_tail *tail) {
    if (!reader) {
#if PRPL_ASYNC_FIBERS
        if (g_prpl_reactor && g_prpl_reactor->current)
            g_prpl_reactor->current->holding_wrlock = true;
#endif
        bool ok = prpl_http_invoke(server, scope, download, req, reuse, tail);
#if PRPL_ASYNC_FIBERS
        if (g_prpl_reactor && g_prpl_reactor->current)
            g_prpl_reactor->current->holding_wrlock = false;
#endif
        return ok;
    }
    prpl_http_reader_mark(server, true);
#if PRPL_ASYNC_FIBERS
    if (g_prpl_reactor && g_prpl_reactor->current)
        g_prpl_reactor->current->held_rdlock = prpl_http_reader_lock_ptr(server);
#endif
    bool ok = prpl_http_invoke(server, scope, download, req, reuse, tail);
#if PRPL_ASYNC_FIBERS
    if (g_prpl_reactor && g_prpl_reactor->current)
        g_prpl_reactor->current->held_rdlock = NULL;
#endif
    prpl_http_reader_mark(server, false);
    return ok;
}
static bool prpl_http_last(prpl_http_server *server) {
    return atomic_load(&server->drain_until) ||
           (server->maximum > 0 && server->served + 1 >= server->maximum);
}
static inline void prpl_http_record_served(prpl_http_server *server) {
    if (server->maximum > 0) {
        if (atomic_fetch_add(&server->served, 1) + 1 == server->maximum)
            atomic_store(&server->stop, true);
    } else {
        ++g_prpl_worker_served;
    }
}
static bool prpl_http_apply(prpl_http_server *server, prpl_scope *scope, int fd, prpl_val_t req,
                            bool reuse, prpl_http_tail *tail) {
    bool reader;
    if (!prpl_http_enter(server, scope, fd, req, &reader))
        return false;
    prpl_read_conflict = false;
    if (reader)
        prpl_http_pin_reader();
    else
        prpl_http_attach(server, scope);
    if (prpl_http_last(server))
        reuse = false;
    prpl_download download = {.directory = server->limits.downloads, .file = -1, .client = fd};
    bool ok = prpl_http_dispatch(server, scope, &download, req, reuse, reader, tail);
    prpl_read_depth = 0;
    if (!reader) {
        prpl_http_detach(server);
        if (ok && server->limits.maintenance.tag == PV_FN &&
            !atomic_exchange(&server->pending, true))
            prpl_http_wake(server);
    }
    if (ok)
        prpl_http_record_served(server);
    prpl_observe_relay(&download.relay);
    prpl_http_unlock_state(server, reader);
    if (!reader)
        prpl_http_writer_leave(server);
    if (!ok || prpl_download_dispatch(&download))
        return false;
    return reuse && !tail->failed;
}
static bool prpl_http_finish(prpl_http_server *server, int fd, prpl_http_input *input, int status) {
    if (status < 0)
        return false;
    prpl_http_write_budget(input->body > server->limits.chunk);
    prpl_scope scope;
    prpl_scope_begin(&scope);
    prpl_val_t req = pv_null();
    if (!status) {
        prpl_otel_span_t span = {0};
        if (input->body && server->limits.json && g_prpl_otel_mode != PRPL_OTEL_RT_OFF) {
            span = prpl_otel_span_enter(!strncmp(input->bytes, "PUT ", 4) ? PRPL_HTTP_PUT_SPAN
                                                                          : PRPL_HTTP_BODY_SPAN);
            span.bytes_in = (int64_t)input->body;
            prpl_socket_read_ns = 0;
        }
        status = prpl_http_decode(fd, input, server->limits, &req);
        if (span.active) {
            span.socket_read_ns = prpl_socket_read_ns;
            prpl_otel_span_exit(&span);
        }
    }
    if (!status) {
        prpl_observe_request(true);
        bool again = prpl_http_apply(server, &scope, fd, req, input->reuse, &input->tail);
        prpl_observe_request(false);
        if (input->upload[0])
            unlink(input->upload);
        return again;
    }
    if (input->upload[0])
        unlink(input->upload);
    prpl_scope_end(&scope, pv_null(), false);
    const char *response = status == 413 ? PRPL_HTTP_TOO_LARGE : PRPL_HTTP_BAD_REQUEST;
    if (status == 500)
        response = PRPL_UPLOAD_ERROR;
    if (status == 401)
        response = PRPL_HTTP_UNAUTHORIZED;
    prpl_http_send_all(fd, response, strlen(response));
    prpl_http_discard(fd, input);
    return false;
}
static void *prpl_http_worker(void *arg);
static bool prpl_http_start_worker(prpl_http_worker_slot *slot, prpl_http_server *server) {
    if (!prpl_http_channel(slot, server))
        return false;
    if (!pthread_create(&slot->thread, NULL, prpl_http_worker, slot))
        return true;
    prpl_http_dispose(slot);
    return false;
}
static void prpl_http_sig_handler(int sig) {
    (void)sig;
    atomic_store(&prpl_http_quiesce, true);
}
static bool prpl_http_enable_shutdown(struct sigaction *previous_term,
                                      struct sigaction *previous_int) {
    atomic_store(&prpl_http_quiesce, false);
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sigemptyset(&sa.sa_mask);
    sa.sa_handler = prpl_http_sig_handler;
    if (sigaction(SIGTERM, &sa, previous_term))
        return false;
    if (sigaction(SIGINT, &sa, previous_int)) {
        sigaction(SIGTERM, previous_term, NULL);
        return false;
    }
    return true;
}
static void prpl_http_close_admission(prpl_http_server *server, bool ok) {
    shutdown(server->listener, SHUT_RDWR);
    if (ok && atomic_load(&prpl_http_quiesce))
        atomic_store(&server->drain_until,
                     pv_monotonic_now_ns() + PRPL_HTTP_IDLE * INT64_C(1000000000));
    else
        atomic_store(&server->stop, true);
    prpl_http_wake(server);
}
static bool prpl_http_run(prpl_http_server *server) {
    int flags = fcntl(server->listener, F_GETFL);
    if (flags < 0 || fcntl(server->listener, F_SETFL, flags | O_NONBLOCK) < 0)
        return false;
    (void)signal(SIGPIPE, SIG_IGN);
    size_t available = prpl_http_remaining();
    atomic_init(&server->available, available > INT64_MAX ? INT64_MAX : (int64_t)available);
    atomic_init(&server->stop, false);
    struct sigaction previous_term, previous_int;
    if (!prpl_http_enable_shutdown(&previous_term, &previous_int))
        return false;
    server->parent = prpl_storage_take();
    server->depth = prpl_depth;
    server->outer = prpl_current_scope;
    const size_t width = prpl_http_worker_count();
    server->worker_count = width;
    prpl_http_worker_slot workers[PRPL_HTTP_WORKERS];
    server->workers = workers;
    size_t count = 0;
    while (count < width && prpl_http_start_worker(&workers[count], server))
        ++count;
    pthread_t background;
    bool enabled = server->limits.maintenance.tag == PV_FN;
    bool started = enabled && !pthread_create(&background, NULL, prpl_http_background, server);
    bool ok =
        count == width && (!enabled || started) &&
        prpl_http_admit(server->listener, workers, width, &server->stop, server->limits.notice_ms);
    prpl_http_close_admission(server, ok);
    for (size_t i = 0; i < count; ++i) {
        pthread_join(workers[i].thread, NULL);
        prpl_http_dispose(&workers[i]);
    }
    atomic_store(&server->stop, true);
    if (started) {
        prpl_http_wake(server);
        pthread_join(background, NULL);
    }
    sigaction(SIGINT, &previous_int, NULL);
    sigaction(SIGTERM, &previous_term, NULL);
    prpl_storage_restore(server->parent);
    prpl_owned_bytes = server->parent.mark.owned;
    int64_t delta = server->parent.mark.live - g_prpl_live_bytes;
    if (delta > 0)
        pv_mem_account(delta);
    else
        pv_mem_release(-delta);
    return ok && !atomic_load(&server->failed);
}
static inline void prpl_http_shards_destroy(prpl_http_server *s) {
    for (size_t i = 0; i < PRPL_HTTP_WORKERS; ++i)
        pthread_rwlock_destroy(&s->shards[i].lock);
    pthread_rwlock_destroy(&s->state);
}
static prpl_val_t pv_std_http_serve(const char *addr, prpl_val_t handler, int64_t maximum,
                                    prpl_http_limits limits) {
    if (prpl_in_maintenance || prpl_dispatch_depth || prpl_credit)
        return pv_err("HttpError", PRPL_MSG_DISPATCH_LIMIT);
    if (handler.tag != PV_FN || !handler.as.cl.fn)
        return pv_err("HttpError", PRPL_MSG_HTTP_SERVE_REQUIRES_A_HANDLER_FUNCTION);
    if (limits.startup.tag == PV_FN &&
        (!prpl_http_startup(limits.startup) || !prpl_http_startup(limits.maintenance)))
        return pv_err("HttpError", PRPL_MSG_HTTP_MAINTENANCE_FAILED);
    bool stateless = prpl_http_server_is_stateless(handler, limits);
    prpl_http_server server = {.handler = handler,
                               .maximum = maximum,
                               .limits = limits,
                               .stateless = stateless,
                               .use_shards = limits.inputs.tag != PV_FN,
                               .schedule = PTHREAD_MUTEX_INITIALIZER,
                               .writer_mu = PTHREAD_MUTEX_INITIALIZER,
                               .available_work = PTHREAD_COND_INITIALIZER,
                               .writer_cv = PTHREAD_COND_INITIALIZER,
                               .state = PTHREAD_RWLOCK_INITIALIZER};
    for (size_t i = 0; i < PRPL_HTTP_WORKERS; ++i)
        pthread_rwlock_init(&server.shards[i].lock, NULL);
    const char *error = prpl_http_listen(addr, &server.listener);
    if (error) {
        prpl_http_shards_destroy(&server);
        return pv_err("HttpError", error);
    }
    bool ok = prpl_http_run(&server);
    close(server.listener);
    prpl_http_shards_destroy(&server);
    pthread_cond_destroy(&server.writer_cv);
    pthread_mutex_destroy(&server.writer_mu);
    pthread_cond_destroy(&server.available_work);
    pthread_mutex_destroy(&server.schedule);
    if (atomic_load(&server.failed))
        return pv_err("HttpError", PRPL_MSG_HTTP_MAINTENANCE_FAILED);
    return ok ? pv_int(server.served)
              : pv_err("HttpError", PRPL_MSG_FAILED_TO_BIND_LISTEN_ON_ADDRESS);
}
#endif
