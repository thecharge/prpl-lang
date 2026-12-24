/* One heap entry per candidate pair. A merge creates at most two new pairs. */
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
typedef struct {
    uint32_t left, right;
    int32_t rank;
} prpl_bpe_pair_t;

typedef struct {
    int32_t id;
    uint32_t previous, next;
} prpl_bpe_node;

typedef struct {
    prpl_bpe_pair_t *heap;
    prpl_bpe_node *nodes;
    uint32_t length, count;
} prpl_bpe_queue;

static bool prpl_bpe_before(prpl_bpe_pair_t a, prpl_bpe_pair_t b) {
    return a.rank < b.rank || (a.rank == b.rank && a.left < b.left);
}

static int32_t prpl_bpe_rank(const prpl_bpe_model *m, int32_t a, int32_t b) {
    const int32_t pair[2] = {a, b};
    return prpl_bpe_kv_get(m->merges, m->merge_cap - 1u, (const char *)pair, sizeof(pair));
}

static void prpl_bpe_push_pair(const prpl_bpe_model *m, prpl_bpe_queue *q, uint32_t i) {
    if (i >= q->length || q->nodes[i].next >= q->length)
        return;
    uint32_t j = q->nodes[i].next;
    int32_t rank = prpl_bpe_rank(m, q->nodes[i].id, q->nodes[j].id);
    if (rank < 0)
        return;
    prpl_bpe_pair_t p = {i, j, rank};
    uint32_t at = q->count++;
    while (at > 0) {
        uint32_t parent = (at - 1) / 2;
        if (!prpl_bpe_before(p, q->heap[parent]))
            break;
        q->heap[at] = q->heap[parent];
        at = parent;
    }
    q->heap[at] = p;
}

static prpl_bpe_pair_t prpl_bpe_pop_pair(prpl_bpe_queue *q) {
    prpl_bpe_pair_t best = q->heap[0], last = q->heap[--q->count];
    uint32_t at = 0;
    while (at < q->count / 2) {
        uint32_t child = 2 * at + 1;
        if (child + 1 < q->count && prpl_bpe_before(q->heap[child + 1], q->heap[child]))
            child++;
        if (!prpl_bpe_before(q->heap[child], last))
            break;
        q->heap[at] = q->heap[child];
        at = child;
    }
    q->heap[at] = last;
    return best;
}

static size_t prpl_bpe_reduce(const prpl_bpe_model *m, prpl_bpe_queue *q, int32_t *ids) {
    prpl_bpe_node *nodes = q->nodes;
    for (uint32_t i = 0; i < q->length; i++)
        prpl_bpe_push_pair(m, q, i);
    while (q->count) {
        prpl_bpe_pair_t pair = prpl_bpe_pop_pair(q);
        uint32_t i = pair.left, j = pair.right;
        if (nodes[i].next != j || prpl_bpe_rank(m, nodes[i].id, nodes[j].id) != pair.rank)
            continue;
        nodes[i].id = m->results[pair.rank];
        nodes[i].next = nodes[j].next;
        nodes[j].next = q->length;
        if (nodes[i].next < q->length)
            nodes[nodes[i].next].previous = i;
        prpl_bpe_push_pair(m, q, nodes[i].previous);
        prpl_bpe_push_pair(m, q, i);
    }
    size_t written = 0;
    for (uint32_t i = 0; i < q->length; i = nodes[i].next)
        ids[written++] = nodes[i].id;
    return written;
}

static size_t prpl_bpe_merge_piece(const prpl_bpe_model *m, const uint8_t *bytes, size_t n,
                                   int32_t *ids) {
    if (n > UINT32_MAX / 3 || n > PTRDIFF_MAX / (3 * sizeof(prpl_bpe_pair_t)))
        return 0;
    prpl_bpe_node nodes[64];
    prpl_bpe_pair_t heap[192];
    prpl_bpe_queue q = {heap, nodes, (uint32_t)n, 0};
    if (n > 64) {
        q.nodes = malloc(n * sizeof(*q.nodes));
        q.heap = malloc(3 * n * sizeof(*q.heap));
        if (!q.nodes || !q.heap) {
            free(q.nodes);
            free(q.heap);
            return 0;
        }
    }
    for (uint32_t i = 0; i < n; i++)
        q.nodes[i] = (prpl_bpe_node){m->initial[bytes[i]], i ? i - 1 : q.length, i + 1};
    size_t written = prpl_bpe_reduce(m, &q, ids);
    if (n > 64) {
        free(q.nodes);
        free(q.heap);
    }
    return written;
}

static uint32_t prpl_bpe_cache_index(const prpl_bpe_model *m, uint32_t hash, const uint8_t *bytes,
                                     size_t n) {
    uint32_t mask = PRPL_BPE_CACHE_CAP - 1u;
    uint32_t i = hash & mask;
    while (m->cache[i].used) {
        const prpl_bpe_cache_slot *slot = &m->cache[i];
        if (slot->hash == hash && slot->len == n && !memcmp(m->key_pool + slot->key_off, bytes, n))
            break;
        i = (i + 1u) & mask;
    }
    return i;
}

static bool prpl_bpe_reserve_cache(prpl_bpe_model *m, size_t n, size_t ids) {
    if (m->key_len + n > m->key_cap) {
        size_t cap = m->key_cap ? m->key_cap * 2 : 4096;
        uint8_t *tmp = realloc(m->key_pool, cap);
        if (!tmp)
            return false;
        m->key_pool = tmp;
        m->key_cap = cap;
    }
    if (m->ids_len + ids > m->ids_cap) {
        size_t cap = m->ids_cap ? m->ids_cap * 2 : 4096;
        int32_t *tmp = realloc(m->ids_pool, cap * sizeof(int32_t));
        if (!tmp)
            return false;
        m->ids_pool = tmp;
        m->ids_cap = cap;
    }
    return true;
}

static size_t prpl_bpe_lookup_or_cache(prpl_bpe_model *m, const uint8_t *piece, size_t n,
                                       int32_t *out) {
    if (n > 256)
        return prpl_bpe_merge_piece(m, piece, n, out);
    uint32_t hash = prpl_bpe_fnv1a(piece, n);
    uint32_t i = prpl_bpe_cache_index(m, hash, piece, n);
    if (m->cache[i].used) {
        size_t count = m->cache[i].ids_len;
        memcpy(out, m->ids_pool + m->cache[i].ids_off, count * sizeof(*out));
        return count;
    }
    size_t count = prpl_bpe_merge_piece(m, piece, n, out);
    if (!count)
        return 0;
    if (m->cache_used >= PRPL_BPE_CACHE_CAP / 2 ||
        m->key_len + n + (m->ids_len + count) * sizeof(*out) > PRPL_BPE_CACHE_BYTES) {
        memset(m->cache, 0, PRPL_BPE_CACHE_CAP * sizeof(*m->cache));
        m->cache_used = 0;
        m->key_len = m->ids_len = 0;
        i = hash & (PRPL_BPE_CACHE_CAP - 1u);
    }
    if (!prpl_bpe_reserve_cache(m, n, count))
        return count;
    memcpy(m->key_pool + m->key_len, piece, n);
    memcpy(m->ids_pool + m->ids_len, out, count * sizeof(*out));
    m->cache[i] = (prpl_bpe_cache_slot){(uint32_t)m->key_len, (uint32_t)n,     hash,
                                        (uint32_t)m->ids_len, (uint16_t)count, 1};
    m->cache_used++;
    m->key_len += n;
    m->ids_len += count;
    return count;
}
#endif
