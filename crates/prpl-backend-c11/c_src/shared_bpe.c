PRPL_EXPORT int64_t prpl_bpe_open_v1(const char *path, uint64_t *vocab) {
    if (!path || !vocab || !prpl_try_init())
        return -1;
    int64_t handle = prpl_bpe_load_slot(path, true);
    if (handle > 0) {
        PRPL_BPE_LOCK();
        const prpl_bpe_model *model = prpl_bpe_get_model(handle);
        if (model)
            *vocab = model->vocab_size;
        else
            handle = -1;
        PRPL_BPE_UNLOCK();
    }
    return handle;
}

/* A line break followed by non-whitespace finishes the whitespace run.
 * A whole-input model also needs proof no symbol can merge across that break. */
static size_t bpe_safe_prefix(const prpl_bpe_model *m, const uint8_t *bytes, size_t size) {
    if (m->whole && m->joins_newline)
        return 0;
    for (size_t i = size; i > 1; i--) {
        uint8_t next = bytes[i - 1];
        if (bytes[i - 2] == '\n' && next < 128 && !prpl_bpe_is_ws_byte(next))
            return i - 1;
    }
    return 0;
}

static uint32_t bpe_scan_prefix(prpl_bpe_model *m, const uint8_t *input, size_t n, int32_t **out,
                                uint64_t *count) {
    if (!pv_utf8_valid_bytes(input, n))
        return PRPL_V1_ENCODING;
    bpe_normalized map = {0};
    if (m->nfc) {
        if (!bpe_normalize(input, n, true, &map))
            return PRPL_V1_ALLOCATION;
        input = map.bytes;
        n = map.len;
    }
    size_t written = 0;
    int32_t *ids = malloc(n * sizeof(*ids));
    bool ok = ids && prpl_bpe_literal_or_special(m, input, n, false, ids, &written);
    int32_t *ranges = ok ? bpe_ranges(m, ids, written, map.source, n, input) : NULL;
    free(map.bytes);
    free(map.source);
    int32_t *triples = ranges ? malloc(written * 3 * sizeof(*triples)) : NULL;
    if (triples) {
        for (size_t i = 0; i < written; i++) {
            triples[3 * i] = ids[i];
            triples[3 * i + 1] = ranges[2 * i];
            triples[3 * i + 2] = ranges[2 * i + 1];
        }
        *out = triples;
        *count = written;
    }
    free(ids);
    free(ranges);
    return triples ? PRPL_V1_OK : PRPL_V1_ALLOCATION;
}

static uint32_t bpe_scan_locked(prpl_bpe_model *m, const uint8_t *bytes, size_t size, bool last,
                                uint64_t *consumed, int32_t **triples, uint64_t *count) {
    if (!m)
        return PRPL_V1_STATE;
    size_t prefix = last ? size : bpe_safe_prefix(m, bytes, size);
    if (!prefix && size == 65536)
        return PRPL_V1_BOUNDS;
    *consumed = 0;
    *count = 0;
    if (!prefix)
        return PRPL_V1_OK;
    uint32_t status = bpe_scan_prefix(m, bytes, prefix, triples, count);
    if (!status)
        *consumed = prefix;
    return status;
}

PRPL_EXPORT uint32_t prpl_bpe_scan_v1(int64_t handle, const uint8_t *bytes, uint64_t size,
                                      uint32_t final_chunk, uint64_t *consumed, int32_t **triples,
                                      uint64_t *count) {
    if ((!bytes && size) || !consumed || !triples || *triples || !count || final_chunk > 1 ||
        count == consumed)
        return PRPL_V1_INVALID;
    if (size > 65536)
        return PRPL_V1_BOUNDS;
    PRPL_BPE_LOCK();
    uint32_t status = bpe_scan_locked(prpl_bpe_get_model(handle), bytes, (size_t)size,
                                      final_chunk != 0, consumed, triples, count);
    PRPL_BPE_UNLOCK();
    return status;
}

PRPL_EXPORT uint32_t prpl_bpe_close_v1(int64_t handle) {
    return prpl_bpe_close(handle) ? PRPL_V1_OK : PRPL_V1_STATE;
}

static bool prpl_bpe_offsets(const uint64_t *starts, uint64_t rows, uint64_t size) {
    if (!starts || rows >= PTRDIFF_MAX / sizeof(uint64_t) || size > PTRDIFF_MAX / sizeof(int32_t))
        return false;
    if (starts[0] != 0 || starts[rows] != size)
        return false;
    for (uint64_t i = 0; i < rows; i++) {
        if (starts[i] > starts[i + 1])
            return false;
    }
    return true;
}

static bool prpl_bpe_batch_args(const uint8_t *bytes, uint64_t size, const uint64_t *starts,
                                int32_t **ids, uint64_t *ends) {
    return (!size || bytes) && ids && !*ids && ends && starts != ends;
}

PRPL_EXPORT uint32_t prpl_bpe_batch_v1(int64_t handle, const uint8_t *bytes, uint64_t size,
                                       const uint64_t *starts, uint64_t rows, int32_t **ids,
                                       uint64_t *ends) {
    if (!prpl_bpe_batch_args(bytes, size, starts, ids, ends))
        return PRPL_V1_INVALID;
    if (!prpl_bpe_offsets(starts, rows, size))
        return PRPL_V1_BOUNDS;
    size_t written = 0;
    PRPL_BPE_LOCK();
    prpl_bpe_model *model = prpl_bpe_get_model(handle);
    int32_t *output = size ? bpe_allocate_ids(model, size) : NULL;
    uint32_t status = model ? PRPL_V1_OK : PRPL_V1_STATE;
    if (model && size && !output)
        status = PRPL_V1_ALLOCATION;
    ends[0] = 0;
    for (uint64_t i = 0; status == PRPL_V1_OK && i < rows; i++) {
        size_t n = (size_t)(starts[i + 1] - starts[i]);
        if (n && !prpl_bpe_encode_span(model, bytes + starts[i], n, output, &written))
            status = PRPL_V1_ALLOCATION;
        ends[i + 1] = written;
    }
    PRPL_BPE_UNLOCK();
    if (status != PRPL_V1_OK)
        free(output);
    else
        *ids = output;
    return status;
}

static uint32_t prpl_bpe_byte_count(const prpl_bpe_model *m, const int32_t *ids, uint64_t count,
                                    size_t *size) {
    if (!m)
        return PRPL_V1_STATE;
    for (uint64_t i = 0; i < count; i++) {
        if (ids[i] < 0 || (uint32_t)ids[i] > m->max_id)
            return PRPL_V1_INVALID;
        size_t n = strlen(m->id_to_tok[ids[i]]);
        if (n > PTRDIFF_MAX - *size)
            return PRPL_V1_BOUNDS;
        *size += n;
    }
    return PRPL_V1_OK;
}

PRPL_EXPORT uint32_t prpl_bpe_bytes_v1(int64_t handle, const int32_t *ids, uint64_t count,
                                       uint8_t **bytes, uint64_t *size) {
    if ((count && !ids) || count > PTRDIFF_MAX / sizeof(int32_t) || !bytes || *bytes || !size)
        return PRPL_V1_INVALID;
    PRPL_BPE_LOCK();
    const prpl_bpe_model *m = prpl_bpe_get_model(handle);
    size_t length = 0;
    uint32_t status = prpl_bpe_byte_count(m, ids, count, &length);
    if (status == PRPL_V1_OK) {
        uint8_t *output = length ? malloc(length) : NULL;
        if (length && !output)
            status = PRPL_V1_ALLOCATION;
        else {
            size_t used = 0;
            for (uint64_t i = 0; i < count; i++)
                used += prpl_bpe_unpack_token(m->id_to_tok[ids[i]], output + used);
            *bytes = output;
            *size = used;
        }
    }
    PRPL_BPE_UNLOCK();
    return status;
}
