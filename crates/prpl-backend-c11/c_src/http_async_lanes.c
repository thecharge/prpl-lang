#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&       \
    !defined(_WIN32)
// Deadlock-free try-lock for async per-segment maintenance lanes: if an HTTP
// writer holding wrlock increments server->revision in prpl_http_invalidate(),
// any waiting lane bails out immediately so processing clears without deadlock.
static bool prpl_http_async_lock(prpl_http_wave *wave, bool write) {
    prpl_http_server *server = wave->server;
    struct timespec pause = {.tv_sec = 0, .tv_nsec = 100000L}; /* 100 us backoff, no CPU spin */
    for (;;) {
        int rc = write ? pthread_rwlock_trywrlock(&server->state)
                       : pthread_rwlock_tryrdlock(&server->state);
        if (rc == 0)
            return true;
        if (atomic_load(&server->revision) != wave->revision || atomic_load(&server->stop))
            return false;
        nanosleep(&pause, NULL);
    }
}

static bool prpl_http_async_commit(prpl_http_wave *wave, size_t index) {
    prpl_http_server *server = wave->server;
    prpl_http_partition *part = &wave->parts[index];
    bool locked = prpl_http_async_lock(wave, true);
    bool valid = locked && part->ok && atomic_load(&server->revision) == wave->revision &&
                 !atomic_load(&server->stop);
    if (valid) {
        prpl_http_swap_root(wave, index);
        prpl_root_adopt(&server->parent.mark, &part->root);
    } else if (part->root.storage.mark.live) {
        prpl_refund(part->root.storage.mark.live);
        prpl_storage_drop(part->root.storage);
    }
    prpl_refund(part->scratch.mark.live);
    if (locked)
        pthread_rwlock_unlock(&server->state);
    prpl_storage_drop(part->scratch);
    part->scratch = (prpl_storage){0};
    memset(&part->root, 0, sizeof(part->root));
    part->patch = NULL;
    return valid;
}

static bool prpl_http_async_extract(prpl_http_wave *wave, size_t index, prpl_val_t list,
                                    prpl_storage *temp, prpl_storage *in_store) {
    if (list.tag != PV_LIST || !list.as.list || prpl_read_conflict ||
        (size_t)list.as.list->len != wave->count)
        return false;
    prpl_val_t item = pv_at(list.as.list, (int64_t)index);
    prpl_val_t batches = item.tag == PV_REC ? pv_rec_get_field(item, "batches") : pv_null();
    if (batches.tag != PV_LIST || !batches.as.list || !batches.as.list->len)
        return false;
    prpl_layout size = {0};
    pv_layout_value(&size, item);
    if (size.external)
        return false;
    *temp = prpl_storage_take();
    g_prpl_live_bytes = prpl_owned_bytes = 0;
    prpl_layout copy = {.base = prpl_rt_alloc(size.size)};
    prpl_http_partition *part = &wave->parts[index];
    part->input = pv_layout_value(&copy, item);
    *in_store = prpl_storage_take();
    part->base = part->target->table;
    part->root.spare = part->target->spare;
    return true;
}

static bool prpl_http_async_refill(prpl_http_wave *wave, size_t index, prpl_storage *in_store) {
    prpl_http_server *server = wave->server;
    if (server->limits.inputs.tag != PV_FN)
        return false;
    prpl_storage saved = prpl_storage_take(), temp = {0};
    prpl_scope *outer = prpl_current_scope;
    unsigned depth = prpl_depth, read = prpl_read_depth;
    bool conflict = prpl_read_conflict, worker = g_prpl_is_worker_thread, has_work = false;
    g_prpl_live_bytes = prpl_owned_bytes = 0;
    prpl_current_scope = NULL;
    g_prpl_is_worker_thread = true;
    prpl_read_conflict = false;
    prpl_read_depth = prpl_depth = server->depth;
    if (prpl_http_async_lock(wave, false)) {
        if (atomic_exchange(&server->queued, 0))
            prpl_http_wake(server);
        if (atomic_load(&server->revision) == wave->revision && !atomic_load(&server->stop)) {
            prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
            g_prpl_unwind = &guard;
            if (setjmp(guard.jb) == 0)
                has_work = prpl_http_async_extract(
                    wave, index, pv_call_val(server->limits.inputs, 0, NULL), &temp, in_store);
            g_prpl_unwind = guard.prev;
            g_prpl_in_fault = prpl_read_conflict = false;
        }
        pthread_rwlock_unlock(&server->state);
    }
    if (!has_work)
        temp = prpl_storage_take();
    if (temp.mark.live)
        prpl_refund(temp.mark.live);
    prpl_storage_drop(temp);
    prpl_storage_restore(saved);
    g_prpl_live_bytes = saved.mark.live;
    prpl_owned_bytes = saved.mark.owned;
    prpl_current_scope = outer;
    prpl_depth = depth;
    prpl_read_depth = read;
    prpl_read_conflict = conflict;
    g_prpl_is_worker_thread = worker;
    return has_work;
}

static bool prpl_http_async_wait_refill(prpl_http_wave *wave, size_t index,
                                        prpl_storage *in_store) {
    prpl_http_server *server = wave->server;
    if (prpl_http_async_refill(wave, index, in_store))
        return true;
    atomic_fetch_sub(&wave->active, 1);
    struct timespec pause = {.tv_nsec = 5000000};
    while (atomic_load(&wave->active) > 0 && atomic_load(&server->revision) == wave->revision &&
           !atomic_load(&server->stop)) {
        nanosleep(&pause, NULL);
        if (prpl_http_async_refill(wave, index, in_store)) {
            atomic_fetch_add(&wave->active, 1);
            return true;
        }
    }
    return false;
}

static void prpl_http_async_lane(void *context, size_t index) {
    prpl_http_wave *wave = context;
    prpl_storage in_store = {0};
    for (;;) {
        prpl_http_lane(context, index);
        if (in_store.mark.live) {
            prpl_refund(in_store.mark.live);
            prpl_storage_drop(in_store);
            in_store = (prpl_storage){0};
        }
        if (!prpl_http_async_commit(wave, index)) {
            atomic_fetch_sub(&wave->active, 1);
            break;
        }
        if (!prpl_http_async_wait_refill(wave, index, &in_store))
            break;
    }
}
#endif
