// Count logical writes separately from retries during transaction promotion.
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#ifdef PRPL_EMBEDDED_NO_STD
static bool prpl_trace_storage;
static _Atomic uint64_t prpl_cow_writes, prpl_intern_writes, prpl_intern_hits;
#endif
#endif

// Handle zero is empty. Hash chains and the free list use one-based block IDs.
typedef struct {
    prpl_owner *owner;
    size_t hash, references, bytes;
    uint32_t next;
} prpl_text_block;

struct prpl_text_pool {
    prpl_text_block *blocks;
    uint32_t *heads;
    uint32_t capacity, used, free_head;
};

static prpl_storage_policy pv_storage_policy(int argc, const prpl_val_t *args) {
    if (!argc || (argc == 1 && args[0].tag == PV_TEXT))
        return PRPL_STORAGE_DEFAULT;
    prpl_val_t policy = pv_null();
    if (argc == 1 && args[0].tag == PV_REC && args[0].as.rec->len == 1)
        policy = pv_rec_get_field(args[0], PRPL_STORAGE_FIELD);
    if (policy.tag == PV_TEXT) {
        const char *s = policy.as.s;
        if (!strcmp(s, PRPL_STORAGE_EXCLUSIVE))
            return PRPL_STORAGE_DENSE;
        if (!strcmp(s, PRPL_STORAGE_COW))
            return PRPL_STORAGE_SHARED;
        if (!strcmp(s, PRPL_STORAGE_DEDUP))
            return PRPL_STORAGE_INTERN;
    }
    prpl_fault(PRPL_CODE_F005, PRPL_MSG_BOARD_STORAGE_POLICY, 0);
    return PRPL_STORAGE_DEFAULT;
}

static void pv_intern_grow(struct prpl_text_pool *pool) {
    size_t current = pool->capacity;
    if (current >= UINT32_MAX / 2 || current > SIZE_MAX / sizeof(prpl_text_block) / 2)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
    uint32_t capacity = pool->capacity ? pool->capacity * 2 : 8;
    prpl_text_block *blocks = prpl_rt_alloc(capacity * sizeof(*blocks));
    uint32_t *heads = prpl_rt_alloc(capacity * sizeof(*heads));
    for (uint32_t i = 0; i < pool->used; ++i) {
        blocks[i] = pool->blocks[i];
        size_t bucket = blocks[i].hash % capacity;
        blocks[i].next = heads[bucket];
        heads[bucket] = i + 1;
    }
    pool->blocks = blocks;
    pool->heads = heads;
    pool->capacity = capacity;
}

static uint32_t pv_intern_acquire(struct prpl_text_pool *pool, const char *text, size_t n) {
    size_t hash = pv_map_hash(text, n);
    if (!pool->capacity)
        pv_intern_grow(pool);
    for (uint32_t id = pool->heads[hash % pool->capacity]; id;) {
        prpl_text_block *block = &pool->blocks[id - 1];
        if (block->hash == hash && block->bytes == n && !memcmp(block->owner->bytes, text, n)) {
            ++block->references;
            return id;
        }
        id = block->next;
    }
    if (!pool->free_head && pool->used == pool->capacity)
        pv_intern_grow(pool);
    uint32_t id = pool->free_head ? pool->free_head : ++pool->used;
    prpl_text_block *block = &pool->blocks[id - 1];
    pool->free_head = block->next;
    block->bytes = n;
    size_t bytes = n + 1;
    memcpy(prpl_owner_reserve(&block->owner, bytes), text, bytes);
    block->references = 1;
    block->hash = hash;
    uint32_t *head = &pool->heads[hash % pool->capacity];
    block->next = *head;
    *head = id;
    return id;
}

static void pv_intern_release(prpl_board_map *map, const prpl_board_slot *slot) {
    if (!map->pool || slot->val.tag != PV_TEXT)
        return;
    struct prpl_text_pool *pool = map->pool;
    uint32_t id = slot->val.as.intern.id;
    prpl_text_block *block = &pool->blocks[id - 1];
    if (--block->references)
        return;
    uint32_t *link = &pool->heads[block->hash % pool->capacity];
    while (*link != id)
        link = &pool->blocks[*link - 1].next;
    *link = block->next;
    prpl_owner_reset(block->owner);
    block->next = pool->free_head;
    pool->free_head = id;
}

// A loan lives until the owning region rewinds. Detach the slot only on the first write.
static void pv_board_detach(prpl_board_map *map, prpl_board_slot *slot) {
    if (map->policy == PRPL_STORAGE_SHARED && slot->owner && slot->owner->borrowed) {
        slot->owner->detached = true;
        slot->owner = NULL;
    }
}

static void pv_board_place(prpl_board_map *map, prpl_board_slot *slot, prpl_val_t value) {
    pv_board_detach(map, slot);
    if (map->policy != PRPL_STORAGE_INTERN || value.tag != PV_TEXT) {
        pv_intern_release(map, slot);
        pv_board_replace(slot, value);
        return;
    }
    if (!map->pool)
        map->pool = prpl_rt_alloc(sizeof(*map->pool));
    // Acquire before release so self-assignment cannot invalidate the input.
    uint32_t id = pv_intern_acquire(map->pool, value.as.s, pv_text_bytes(value));
    pv_intern_release(map, slot);
    prpl_owner_reset(slot->owner);
    slot->val = value;
    slot->val.as.intern.text = (const char *)map->pool->blocks[id - 1].owner->bytes;
    slot->val.as.intern.id = id;
}
