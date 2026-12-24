/* Arrow C Data interface. Keep the public header independent of an Arrow SDK.
 * Arrow owns these structures. Producers must supply valid storage throughout
 * ownership transfer, including for every buffer and child pointer. */
struct ArrowArray {
    int64_t length, null_count, offset, n_buffers, n_children;
    const void **buffers;
    struct ArrowArray **children;
    struct ArrowArray *dictionary;
    void (*release)(struct ArrowArray *);
    void *private_data;
};

struct ArrowSchema {
    const char *format, *name, *metadata;
    int64_t flags, n_children;
    struct ArrowSchema **children;
    struct ArrowSchema *dictionary;
    void (*release)(struct ArrowSchema *);
    void *private_data;
};

struct prpl_arrow_owner {
    void (*release)(struct ArrowArray *);
    void *private_data;
};

static _Atomic uint64_t prpl_arrow_drops;

PRPL_EXPORT uint64_t prpl_arrow_releases_v1(void) { return atomic_load(&prpl_arrow_drops); }

static void prpl_arrow_release(struct ArrowArray *batch) {
    struct prpl_arrow_owner *owner = batch->private_data;
    batch->private_data = owner->private_data;
    batch->release = owner->release;
    free(owner);
    batch->release(batch);
    atomic_fetch_add(&prpl_arrow_drops, 1);
}

static bool prpl_arrow_format(const struct ArrowArray *a, const struct ArrowSchema *s,
                              const char *format) {
    return a && a->release && s && s->release && s->format && !a->dictionary && !s->dictionary &&
           strcmp(s->format, format) == 0;
}

static bool prpl_arrow_i64(const struct ArrowArray *a, const struct ArrowSchema *s, int64_t rows) {
    if (!prpl_arrow_format(a, s, "l") || a->n_children || s->n_children)
        return false;
    if (a->length != rows || a->offset < 0 || a->offset > PTRDIFF_MAX / 8 - rows)
        return false;
    if (a->n_buffers != 2 || !a->buffers || (rows && !a->buffers[1]))
        return false;
    return a->null_count >= -1 && a->null_count <= rows && (a->null_count <= 0 || a->buffers[0]);
}

static bool prpl_arrow_record(const struct ArrowArray *batch, const struct ArrowSchema *schema) {
    if (!prpl_arrow_format(batch, schema, "+s"))
        return false;
    if (batch->offset || batch->null_count || batch->length < 0 || batch->n_buffers != 1)
        return false;
    if (batch->n_children < 1 || batch->n_children != schema->n_children)
        return false;
    return batch->children && schema->children;
}

PRPL_EXPORT uint32_t prpl_arrow_transfer_v1(struct ArrowArray *batch,
                                            const struct ArrowSchema *schema,
                                            struct ArrowArray *out) {
    if (!out || out->release)
        return PRPL_V1_STATE;
    if (!prpl_arrow_record(batch, schema))
        return PRPL_V1_INVALID;
    for (int64_t i = 0; i < batch->n_children; i++) {
        if (!prpl_arrow_i64(batch->children[i], schema->children[i], batch->length))
            return PRPL_V1_INVALID;
    }
    struct prpl_arrow_owner *owner = malloc(sizeof(*owner));
    if (!owner)
        return PRPL_V1_ALLOCATION;
    owner->release = batch->release;
    owner->private_data = batch->private_data;
    *out = *batch;
    out->private_data = owner;
    out->release = prpl_arrow_release;
    batch->release = NULL;
    return PRPL_V1_OK;
}
