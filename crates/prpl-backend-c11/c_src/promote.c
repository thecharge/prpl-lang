// Copy only reachable values. Handles retain identity across repeated references.
static PRPL_TLS bool prpl_force_promote;
static prpl_val_t prpl_promote(prpl_val_t v);
static prpl_val_t pv_map_clone(const prpl_vrec_t *src, int64_t skip);

static prpl_vrec_t *prpl_promote_record(prpl_vrec_t *source) {
    if (!source)
        return NULL;
    if (source->map) {
        prpl_val_t promoted = pv_map_clone(source, -1);
        prpl_vrec_t *copy = promoted.as.rec;
        for (int64_t i = 0; i < copy->len; ++i)
            copy->entries[i].val = prpl_promote(copy->entries[i].val);
        return copy;
    }
    prpl_vrec_t *copy = pv_rec_alloc(source->len);
    for (int64_t i = 0; i < source->len; ++i) {
        prpl_kv_t field = source->entries[i];
        pv_rec_set_mut_n(copy, field.key, pv_map_key_size(source, (size_t)i),
                         prpl_promote(field.val));
    }
    return copy;
}

static prpl_vlist_t *prpl_promote_list(prpl_vlist_t *source) {
    if (!source)
        return NULL;
#if !defined(PRPL_WASM_FREESTANDING)
    if (source->packing) {
        prpl_vlist_t *copy = pv_list_alloc(0);
        copy->packing = source->packing;
        copy->len = source->len;
        copy->shared = true;
        size_t bytes = (size_t)source->len * (size_t)pv_packed_width(source->packing);
        if (bytes) {
            copy->packed = prpl_rt_alloc_raw(bytes);
            memcpy(copy->packed, source->packed, bytes);
        }
        return copy;
    }
#endif
    if (source->singles) {
        prpl_vlist_t *packed = pv_list_alloc(0);
        size_t bytes = (size_t)source->len * sizeof(float);
        packed->singles = prpl_rt_alloc_raw(bytes);
        memcpy(packed->singles, source->singles, bytes);
        packed->len = source->len;
        packed->shared = true;
        return packed;
    }
    if (source->signed_bytes) {
        prpl_vlist_t *packed = pv_list_alloc(0);
        packed->signed_bytes = prpl_rt_alloc_raw((size_t)source->len);
        memcpy(packed->signed_bytes, source->signed_bytes, (size_t)source->len);
        packed->len = source->len;
        packed->shared = true;
        return packed;
    }
    if (source->numbers) {
        prpl_vlist_t *packed = pv_list_alloc(0);
        size_t bytes = (size_t)source->len * sizeof(double);
        packed->numbers = prpl_rt_alloc_raw(bytes);
        memcpy(packed->numbers, source->numbers, bytes);
        packed->len = source->len;
        packed->shared = true;
        return packed;
    }
    if (pv_list_wide(source) && source->integers) {
        prpl_vlist_t *packed = pv_list_alloc(0);
        size_t bytes = sizeof(prpl_int_buffer) + (size_t)source->len * sizeof(int64_t);
        packed->integers = prpl_rt_alloc_raw(bytes);
        packed->integers->len = packed->integers->capacity = source->len;
        if (source->len > 0)
            memcpy(packed->integers->values, source->integers->values,
                   (size_t)source->len * sizeof(int64_t));
        packed->len = source->len;
        packed->cap = source->len;
        packed->shared = true;
        return packed;
    }
    prpl_vlist_t *copy = pv_list_alloc(source->len);
    for (int64_t i = 0; i < source->len; ++i)
        pv_list_push_mut(copy, prpl_promote(pv_at(source, i)));
    copy->shared = true;
    return copy;
}

static void prpl_promote_ring(prpl_vring_t *dst, prpl_vring_t src) {
    if (!dst->slots)
        prpl_ring_storage(dst, src.cap);
    for (int64_t i = 0; i < src.len; ++i)
        dst->slots[i] = pv_store_owned(&dst->storage[i], src.slots[(src.head + i) % src.cap]);
    for (int64_t i = src.len; i < dst->cap; ++i) {
        prpl_owner_reset(&dst->storage[i]);
        dst->slots[i] = pv_null();
    }
    dst->head = 0;
    dst->len = src.len;
    dst->cap = src.cap;
}

static prpl_val_t prpl_promote_stream(prpl_val_t v) {
    prpl_vstream_t *st = v.as.stream;
    void *frame = prpl_rt_alloc_raw(st->frame_bytes);
    memcpy(frame, st->frame, st->frame_bytes);
    if (st->promote_fields)
        st->promote_fields(frame);
    v = pv_stream_new(frame, st->frame_bytes, st->promote_fields, st->step);
    for (prpl_stream_op_t *op = st->ops_head; op; op = op->next)
        pv_stream_add_op(v, op->kind, prpl_promote(op->fn), op->remaining);
    return v;
}

static prpl_vboard_t *prpl_promote_board(prpl_vboard_t *board) {
    if (prpl_force_promote) {
        prpl_vboard_t *copy = prpl_rt_alloc(sizeof(*board));
        copy->depth = prpl_depth;
        copy->table = pv_board_copy(board->table, board->table->capacity, true);
        return copy;
    }
    if (board->depth <= prpl_depth)
        return board;
    if (!board->forward) {
        board->forward = prpl_rt_alloc(sizeof(*board));
        board->forward->depth = prpl_depth;
        board->forward->table = pv_board_copy(board->table, board->table->capacity, true);
    }
    return board->forward;
}

static prpl_vring_t *prpl_promote_ring_val(prpl_vring_t *r) {
    if (prpl_force_promote) {
        prpl_vring_t *copy = prpl_rt_alloc(sizeof(*r));
        copy->depth = prpl_depth;
        prpl_promote_ring(copy, *r);
        return copy;
    }
    if (r->depth <= prpl_depth)
        return r;
    if (!r->forward) {
        r->forward = prpl_rt_alloc(sizeof(*r));
        r->forward->depth = prpl_depth;
        prpl_promote_ring(r->forward, *r);
    }
    return r->forward;
}

static prpl_val_t prpl_promote(prpl_val_t v) {
    switch (v.tag) {
    case PV_WORD:
        return pv_word_value(*v.as.word);
    case PV_CSV:
    case PV_DECIMAL:
        v.as.s = prpl_rt_strdup(v.as.s);
        return v;
    case PV_TEXT: {
        size_t bytes = pv_text_bytes(v);
        char *copy = prpl_rt_alloc(bytes + 1);
        memcpy(copy, v.as.s, bytes + 1);
        v.as.s = copy;
        return v;
    }
    case PV_LIST:
        v.as.list = prpl_promote_list(v.as.list);
        break;
    case PV_REC:
        v.as.rec = prpl_promote_record(v.as.rec);
        break;
    case PV_STREAM:
        return prpl_promote_stream(v);
    case PV_FN:
        v.as.cl.env = prpl_promote_record(v.as.cl.env);
        break;
    case PV_ERR: {
        prpl_verr_t *e = v.as.err;
        v = pv_err_path(prpl_rt_strdup(e->kind), e->msg, e->path);
        v.as.err->fields = prpl_promote_record(e->fields);
        break;
    }
    case PV_ENUM: {
        prpl_venum_t *e = v.as.en;
        v.as.en = prpl_rt_alloc(sizeof(*e));
        v.as.en->enum_name = prpl_rt_strdup(e->enum_name);
        v.as.en->variant = prpl_rt_strdup(e->variant);
        v.as.en->fields = prpl_promote_list(e->fields);
        break;
    }
    case PV_BOARD:
        v.as.board = prpl_promote_board(v.as.board);
        break;
    case PV_RING:
        v.as.ring = prpl_promote_ring_val(v.as.ring);
        break;
    default:
        break;
    }
    return v;
}

static void prpl_restore_handles(prpl_change *changes) {
    for (prpl_change *c = changes; c; c = c->next) {
        if (c->handle.tag == PV_BOARD) {
            prpl_vboard_t *board = c->handle.as.board;
            prpl_vboard_t edited = *board;
            *board = c->saved.board;
            c->saved.board = edited;
        } else {
            prpl_vring_t *ring = c->handle.as.ring;
            prpl_vring_t edited = *ring;
            *ring = c->saved.ring;
            c->saved.ring = edited;
        }
    }
}

static void prpl_commit_handles(prpl_change *changes) {
    for (prpl_change *c = changes; c; c = c->next) {
        if (c->handle.tag == PV_BOARD) {
            prpl_vboard_t *board = c->handle.as.board;
            prpl_board_write(board);
            board->table = pv_board_commit(board->table, c->saved.board.table);
        } else {
            prpl_vring_t *ring = c->handle.as.ring;
            prpl_ring_write(ring);
            prpl_promote_ring(ring, c->saved.ring);
        }
    }
}

#ifdef PRPL_EMBEDDED_NO_STD
static bool prpl_val_is_scalar(prpl_val_t v) {
    return v.tag == PV_NULL || v.tag == PV_INT || v.tag == PV_UINT || v.tag == PV_FLOAT ||
           v.tag == PV_BOOL || v.tag == PV_QTY;
}

static prpl_val_t prpl_embedded_scope_commit(prpl_scope *scope, prpl_val_t result) {
    if (scope->changes) {
        prpl_restore_handles(scope->changes);
        return result;
    }
    size_t mark_used = scope->parent.mark.used;
    size_t before = prpl_slab_offset;
    if (before <= mark_used)
        return result;
    if (prpl_val_is_scalar(result)) {
        prpl_arena_rewind(scope->parent.mark);
        return result;
    }
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    prpl_enter_frame(&guard);
    prpl_val_t staged = result;
    if (setjmp(guard.jb) == 0)
        staged = prpl_promote(result);
    g_prpl_unwind = guard.prev;
    if (g_prpl_in_fault) {
        prpl_arena_rewind(scope->parent.mark);
        prpl_rethrow_fault();
        return pv_null();
    }
    size_t after = prpl_slab_offset;
    size_t kept = after > before ? after - before : 0u;
    if (kept == 0u) {
        prpl_arena_rewind(scope->parent.mark);
        return staged;
    }
    if (mark_used + kept > before) {
        // Re-stage above `after` so `[mark_used, mark_used + kept)` is strictly disjoint.
        if (kept > prpl_slab_tail - after)
            return staged;
        prpl_unwind_frame_t guard2 = {.prev = g_prpl_unwind};
        prpl_enter_frame(&guard2);
        prpl_val_t moved = staged;
        if (setjmp(guard2.jb) == 0)
            moved = prpl_promote(staged);
        g_prpl_unwind = guard2.prev;
        if (g_prpl_in_fault) {
            prpl_arena_rewind(scope->parent.mark);
            prpl_rethrow_fault();
            return pv_null();
        }
        staged = moved;
    }
    prpl_arena_rewind(scope->parent.mark);
    return prpl_promote(staged);
}
#endif

static prpl_val_t prpl_scope_end(prpl_scope *scope, prpl_val_t result, bool commit) {
    prpl_current_scope = scope->outer;
    prpl_active_scope_ptr = prpl_current_scope;
    --prpl_depth;
    prpl_restore_handles(scope->changes);
#ifdef PRPL_EMBEDDED_NO_STD
    if (!commit) {
        prpl_arena_rewind(scope->parent.mark);
        return result;
    }
    return prpl_embedded_scope_commit(scope, result);
#else
    prpl_storage child = prpl_storage_take();
    prpl_storage_restore(scope->parent);
    pv_mem_release(g_prpl_live_bytes - scope->parent.mark.live);
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    prpl_enter_frame(&guard);
    if (commit) {
        if (setjmp(guard.jb) == 0) {
            result = prpl_promote(result);
            prpl_commit_handles(scope->changes);
        }
    }
    g_prpl_unwind = guard.prev;
    // The response borrows scratch bytes until the commit has succeeded.
    if (commit && !g_prpl_in_fault && scope->committed)
        scope->committed(scope->context);
    prpl_storage_drop(child);
    if (commit && g_prpl_in_fault)
        prpl_rethrow_fault();
    return result;
#endif
}

static void prpl_rollback_scopes_to(void *target) {
    while (prpl_current_scope && (void *)prpl_current_scope != target)
        (void)prpl_scope_end(prpl_current_scope, pv_null(), false);
}

static void pv_self_push_in_parent(prpl_val_t *list, prpl_val_t item, int depth) {
#if !defined(PRPL_EMBEDDED_NO_STD)
    prpl_scope *target = prpl_current_scope;
    while (target && depth > 1 && target->outer) {
        target = target->outer;
        --depth;
    }
    if (target) {
        prpl_storage child = prpl_storage_take();
        prpl_storage_restore(target->parent);
        prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
        prpl_enter_frame(&guard);
        if (setjmp(guard.jb) == 0) {
            prpl_val_t promoted = prpl_promote(item);
            pv_self_push(list, promoted);
        }
        g_prpl_unwind = guard.prev;
        target->parent = prpl_storage_take();
        prpl_storage_restore(child);
        if (g_prpl_in_fault)
            prpl_rethrow_fault();
        return;
    }
#else
    (void)depth;
#endif
    pv_self_push(list, item);
}

// Keep the mutable budget and write log outside the function containing setjmp.
static prpl_val_t prpl_protected_call(prpl_val_t action) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    prpl_enter_frame(&guard);
    if (setjmp(guard.jb) != 0) {
        g_prpl_unwind = guard.prev;
        return pv_null();
    }
    prpl_val_t result = pv_call_val(action, 0, NULL);
    g_prpl_unwind = guard.prev;
    return result;
}

static int64_t prpl_limit_enter(prpl_scope *scope, prpl_mem_budget_t *budget, prpl_val_t limit) {
    memset(budget, 0, sizeof(*budget));
    budget->limit = pv_parse_mem_bytes(limit);
    budget->prev = g_prpl_mem;
    // MemoryError reports the configured ceiling. Admission also includes live parent storage.
    int64_t ceiling = budget->limit;
    if (g_prpl_global_budget >= 0 && ceiling > g_prpl_global_budget)
        ceiling = g_prpl_global_budget;
    if (g_prpl_global_budget >= 0 && budget->limit > g_prpl_global_budget - g_prpl_live_bytes)
        budget->limit = g_prpl_global_budget - g_prpl_live_bytes;
    prpl_scope_begin(scope);
    return ceiling;
}

static prpl_val_t prpl_limit_finish(prpl_scope *scope, prpl_mem_budget_t *budget, int64_t ceiling,
                                    prpl_val_t action) {
    g_prpl_mem = budget;
    prpl_val_t result = prpl_protected_call(action);
    g_prpl_mem = budget->prev;
    result = prpl_scope_end(scope, result, !g_prpl_in_fault);
    if (budget->tripped) {
        g_prpl_in_fault = false;
        return pv_make_mem_full(budget->needed, ceiling);
    }
    if (g_prpl_in_fault)
        prpl_rethrow_fault();
    return result;
}

static prpl_val_t prpl_limit_call(prpl_val_t limit, prpl_val_t action) {
    prpl_scope scope;
    prpl_mem_budget_t budget;
    int64_t ceiling = prpl_limit_enter(&scope, &budget, limit);
    return prpl_limit_finish(&scope, &budget, ceiling, action);
}

static bool pv_stream_next_scoped(prpl_vstream_t *st, prpl_val_t *item, prpl_arena_mark_t *mark) {
    prpl_arena_rewind(*mark);
    if (!st->promote_fields)
        return pv_stream_next(st, item);
#ifdef PRPL_EMBEDDED_NO_STD
    bool ok = pv_stream_next(st, item);
    if (ok)
        *mark = prpl_arena_save();
    return ok;
#else
    prpl_storage parent = prpl_storage_take();
    bool ok = pv_stream_next(st, item);
    prpl_storage child = prpl_storage_take();
    prpl_storage_restore(parent);
    pv_mem_release(g_prpl_live_bytes - parent.mark.live);
    if (ok) {
        st->promote_fields(st->frame);
        *mark = prpl_arena_save();
        *item = prpl_promote(*item);
    }
    prpl_storage_drop(child);
    return ok;
#endif
}

typedef struct {
    prpl_val_t val;
    prpl_storage storage;
    bool active;
} prpl_val_carry;

static void pv_keep_val(prpl_val_carry *slot, prpl_val_t value) {
    if (memcmp(&value, &slot->val, sizeof(prpl_val_t)) == 0)
        return;
    switch (value.tag) {
    case PV_NULL:
    case PV_INT:
    case PV_UINT:
    case PV_FLOAT:
    case PV_BOOL:
    case PV_QTY:
#ifndef PRPL_EMBEDDED_NO_STD
        if (slot->active) {
            prpl_storage_drop(slot->storage);
            slot->active = false;
        }
#endif
        slot->val = value;
        return;
    default:
        break;
    }
#ifndef PRPL_EMBEDDED_NO_STD
    prpl_storage parent = prpl_storage_take();
    prpl_mem_budget_t *saved_mem = g_prpl_mem;
    g_prpl_mem = NULL;
    prpl_force_promote = true;
    prpl_val_t promoted = pv_share(prpl_promote(value));
    prpl_force_promote = false;
    prpl_storage next = prpl_storage_take();
    prpl_storage_restore(parent);
    pv_mem_release(g_prpl_live_bytes - parent.mark.live);
    g_prpl_mem = saved_mem;
    if (slot->active)
        prpl_storage_drop(slot->storage);
    slot->storage = next;
    slot->val = promoted;
    slot->active = true;
#else
    slot->val = prpl_promote(value);
    slot->active = true;
#endif
}

static prpl_val_t pv_finish_val(prpl_val_carry *slot) {
    prpl_val_t out = slot->val;
#ifndef PRPL_EMBEDDED_NO_STD
    if (slot->active) {
        prpl_force_promote = true;
        out = prpl_promote(slot->val);
        prpl_force_promote = false;
        prpl_storage_drop(slot->storage);
        slot->active = false;
    }
#else
    if (slot->active) {
        out = prpl_promote(slot->val);
        slot->active = false;
    }
#endif
    return out;
}
