#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&       \
    !defined(_WIN32)
// A detached writer owns the inactive directory. Only the directory and new
// ownership handles allocate here. Existing payloads stay pinned until cutover.
typedef struct {
    prpl_owner *from, *to;
} prpl_root_transfer;

typedef struct {
    prpl_root_transfer *moves;
    size_t move_count;
    prpl_board_map *next, *spare;
    prpl_storage storage;
    int64_t transferred;
} prpl_http_root;

static bool prpl_root_clone(prpl_board_map *next, const prpl_board_map *base) {
    next->count = 0;
    next->policy = base->policy;
    memset(next->slots, 0, next->capacity * sizeof(*next->slots));
    if (!next->rows)
        next->rows = prpl_rt_alloc(next->capacity * sizeof(*next->rows));
    else
        memset(next->rows, 0, next->capacity * sizeof(*next->rows));
    for (size_t i = 0; i < base->capacity; ++i) {
        const prpl_board_slot *src = &base->slots[i];
        if (!src->sequence)
            continue;
        size_t at = prpl_board_position(next, src->key);
        if (at == next->capacity)
            return false;
        prpl_board_slot *dst = &next->slots[at];
        *dst = *src;
        if (src->key == src->inline_key)
            dst->key = dst->inline_key;
        ++next->count;
        pv_index_row(next, dst);
    }
    return true;
}

static bool prpl_root_fill(prpl_http_root *root, const prpl_board_map *patch) {
    const prpl_board_map *base = patch->base;
    size_t capacity = base->capacity;
    if (patch->count > SIZE_MAX / 2 - base->count)
        return false;
    size_t required = 2 * (base->count + patch->count);
    while (capacity < required) {
        if (capacity > SIZE_MAX / 2)
            return false;
        capacity *= 2;
    }
    prpl_board_map *next = root->spare;
    if (!next || next->capacity < capacity)
        next = pv_board_map_new(capacity);
    if (!prpl_root_clone(next, base))
        return false;
    for (size_t i = 0; i < patch->capacity; ++i) {
        const prpl_board_slot *src = &patch->slots[i];
        if (!src->sequence)
            continue;
        if (src->deleted || (src->owner && !src->owner->self_contained && src->owner->bytes))
            return false;
        prpl_board_slot *dst = prpl_board_entry(next, src->key);
        if (!dst)
            return false;
        if (src->owner) {
            pv_board_owner(dst);
            root->moves[root->move_count++] = (prpl_root_transfer){src->owner, dst->owner};
            root->transferred += (int64_t)src->owner->capacity - (int64_t)dst->owner->capacity;
        }
        dst->val = src->val;
        dst->sequence = src->sequence;
        pv_index_row(next, dst);
    }
    next->last = patch->last;
    root->next = next;
    return true;
}

static bool prpl_root_prepare(prpl_http_root *root, const prpl_board_map *patch) {
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    volatile bool ok = false;
    if (!setjmp(guard.jb))
        ok = prpl_root_fill(root, patch);
    g_prpl_unwind = guard.prev;
    g_prpl_in_fault = false;
    root->storage = prpl_storage_take();
    return ok;
}

// Move the previous bytes into scratch for retirement. No allocation, retry,
// or fallible promotion is allowed after the first directory becomes visible.
static void prpl_root_move(const prpl_http_root *root) {
    for (size_t i = 0; i < root->move_count; ++i) {
        prpl_owner *from = root->moves[i].from;
        prpl_owner *to = root->moves[i].to;
        prpl_owner prior = *to;
        *to = *from;
        to->next = prior.next;
        prior.next = from->next;
        *from = prior;
    }
}

// Link the prepared arena into the server lifetime. The shared credit was
// charged on the allocating lane. No second charge or copy takes place here.
static void prpl_root_adopt(prpl_arena_mark_t *parent, prpl_http_root *root) {
    prpl_arena_mark_t child = root->storage.mark;
    if (child.page) {
        prpl_tree_pg_t *tail = child.page;
        while (tail->next)
            tail = tail->next;
        tail->next = parent->page;
        parent->page = child.page;
        parent->used = child.used;
    }
    if (child.owners) {
        prpl_owner *tail = child.owners;
        while (tail->next)
            tail = tail->next;
        tail->next = parent->owners;
        parent->owners = child.owners;
    }
    parent->owned += child.owned + root->transferred;
    parent->live += child.live + root->transferred;
    root->storage = (prpl_storage){0};
}
#endif
