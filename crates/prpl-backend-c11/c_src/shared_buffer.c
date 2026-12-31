struct prpl_backing_v1 {
    _Atomic uint64_t references;
    void *context;
    prpl_drop_v1 drop;
};

static uint32_t prpl_buffer_width(uint32_t kind) {
    switch (kind) {
    case PRPL_V1_I64:
    case PRPL_V1_F64:
        return 8;
    case PRPL_V1_I32:
    case PRPL_V1_U32:
    case PRPL_V1_F32:
        return 4;
    case PRPL_V1_U8:
    case PRPL_V1_I8:
    case PRPL_V1_UTF8:
        return 1;
    default:
        return 0;
    }
}

static uint32_t prpl_buffer_range(const prpl_layout_v1 *l, uint32_t width) {
    if (l->bytes > PTRDIFF_MAX || l->offset > l->bytes || l->count > PTRDIFF_MAX / width)
        return PRPL_V1_BOUNDS;
    if (l->bytes && (!l->base || (uintptr_t)l->base > UINTPTR_MAX - l->bytes))
        return PRPL_V1_BOUNDS;
    if (!l->count)
        return PRPL_V1_OK;
    uint64_t available = l->bytes - l->offset;
    if (available < width || l->stride == INT64_MIN)
        return PRPL_V1_BOUNDS;
    uint64_t step = (uint64_t)(l->stride < 0 ? -l->stride : l->stride);
    uint64_t span = l->stride < 0 ? l->offset : available - width;
    if (step < width || l->count - 1 > span / step)
        return PRPL_V1_BOUNDS;
    return PRPL_V1_OK;
}

static bool prpl_buffer_valid_header(const prpl_layout_v1 *l, uint32_t policy) {
    return l && l->version == 1 && !l->reserved && l->flags <= PRPL_V1_READ_ONLY &&
           policy <= PRPL_V1_FORCE_COPY;
}

static uint32_t prpl_buffer_check(const prpl_layout_v1 *l, uint32_t policy) {
    if (!prpl_buffer_valid_header(l, policy))
        return PRPL_V1_INVALID;
    uint32_t width = prpl_buffer_width(l->kind);
    if (!width || (l->kind == PRPL_V1_UTF8 && l->stride != 1))
        return PRPL_V1_INVALID;
    uint32_t status = prpl_buffer_range(l, width);
    if (status != PRPL_V1_OK)
        return status;
    if (l->count && l->kind == PRPL_V1_UTF8 &&
        !pv_utf8_valid_bytes((const uint8_t *)l->base + l->offset, (size_t)l->count))
        return PRPL_V1_ENCODING;
    if (policy == PRPL_V1_FORCE_COPY)
        return PRPL_V1_COPIED;
    if (l->count &&
        (((uintptr_t)l->base + l->offset) % width || (l->count > 1 && l->stride % (int64_t)width)))
        return policy == PRPL_V1_NO_COPY ? PRPL_V1_ALIGNMENT : PRPL_V1_COPIED;
    return PRPL_V1_OK;
}

static bool prpl_buffer_copy(prpl_layout_v1 *l) {
    uint32_t width = prpl_buffer_width(l->kind);
    size_t size = (size_t)l->count * width;
    uint8_t *copy = size ? malloc(size) : NULL;
    if (size && !copy)
        return false;
    for (uint64_t i = 0; i < l->count; i++) {
        const uint8_t *src = (const uint8_t *)l->base + l->offset + (int64_t)i * l->stride;
        memcpy(copy + i * width, src, width);
    }
    l->base = copy;
    l->bytes = size;
    l->offset = 0;
    l->stride = width;
    return true;
}

PRPL_EXPORT uint32_t prpl_buffer_import_v1(const prpl_layout_v1 *layout, void *context,
                                           prpl_drop_v1 drop, uint32_t policy,
                                           prpl_buffer_v1 *out) {
    if (!out || out->owner)
        return PRPL_V1_STATE;
    uint32_t status = prpl_buffer_check(layout, policy);
    if (status != PRPL_V1_OK && status != PRPL_V1_COPIED)
        return status;
    if (status == PRPL_V1_OK && layout->bytes && !drop)
        return PRPL_V1_STATE;
    struct prpl_backing_v1 *owner = malloc(sizeof(*owner));
    if (!owner)
        return PRPL_V1_ALLOCATION;
    prpl_layout_v1 view = *layout;
    if (status == PRPL_V1_COPIED) {
        if (!prpl_buffer_copy(&view)) {
            free(owner);
            return PRPL_V1_ALLOCATION;
        }
        drop = free;
        context = view.base;
    }
    atomic_init(&owner->references, 1);
    owner->context = context;
    owner->drop = drop;
    *out = (prpl_buffer_v1){view, owner};
    return status;
}

PRPL_EXPORT uint32_t prpl_buffer_clone_v1(const prpl_buffer_v1 *source, prpl_buffer_v1 *out) {
    if (!source || !source->owner || !out || out->owner)
        return PRPL_V1_STATE;
    _Atomic uint64_t *refs = &source->owner->references;
    uint64_t value = atomic_load(refs);
    do {
        if (value == UINT64_MAX)
            return PRPL_V1_STATE;
    } while (!atomic_compare_exchange_weak(refs, &value, value + 1));
    *out = *source;
    return PRPL_V1_OK;
}

PRPL_EXPORT uint32_t prpl_buffer_move_v1(prpl_buffer_v1 *source, prpl_buffer_v1 *out) {
    if (!source || !source->owner || !out || out->owner)
        return PRPL_V1_STATE;
    *out = *source;
    *source = (prpl_buffer_v1){0};
    return PRPL_V1_OK;
}

PRPL_EXPORT uint32_t prpl_buffer_release_v1(prpl_buffer_v1 *buffer) {
    if (!buffer || !buffer->owner)
        return PRPL_V1_STATE;
    struct prpl_backing_v1 *owner = buffer->owner;
    *buffer = (prpl_buffer_v1){0};
    if (atomic_fetch_sub(&owner->references, 1) == 1) {
        if (owner->drop)
            owner->drop(owner->context);
        free(owner);
    }
    return PRPL_V1_OK;
}
