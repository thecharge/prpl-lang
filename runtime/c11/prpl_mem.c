/* Task 8.6: Zero-storage mem.limit boundaries (MemoryError.Full / F008),
 * flat-memory Ring<T>, and MVCC Board<T> (snapshot isolation, single-flight
 * get_or_make, and deterministic highest-round-wins cap commits).
 */
#include "prpl_os.h"
#include "prpl_rt.h"

#include <stdlib.h>
#include <string.h>

static prpl_os_mutex_t g_board_mu = PRPL_OS_MUTEX_INIT;
#define BOARD_LOCK() prpl_os_mutex_lock(&g_board_mu)
#define BOARD_UNLOCK() prpl_os_mutex_unlock(&g_board_mu)

bool prpl_mem_limit_charge(prpl_mem_limit_t *lim, uint64_t bytes) {
    if (!lim || bytes > lim->limit_bytes) {
        return false;
    }
    uint64_t cur = atomic_load_explicit(&lim->used_bytes, memory_order_relaxed);
    for (;;) {
        if (cur > (lim->limit_bytes - bytes)) {
            return false;
        }
        if (atomic_compare_exchange_weak_explicit(&lim->used_bytes, &cur, cur + bytes,
                                                  memory_order_acq_rel, memory_order_relaxed)) {
            return true;
        }
    }
}

prpl_mem_status_t prpl_mem_limit_charge_checked(prpl_mem_limit_t *lim, uint64_t bytes,
                                                bool has_error_handler) {
    if (!lim) {
        return PRPL_MEM_FAULT_F008;
    }
    if (prpl_mem_limit_charge(lim, bytes)) {
        return PRPL_MEM_OK;
    }
    if (lim->zero_storage && !has_error_handler) {
        return PRPL_MEM_FAULT_F008;
    }
    return PRPL_MEM_ERR_FULL;
}

void prpl_mem_limit_release(prpl_mem_limit_t *lim, uint64_t bytes) {
    if (!lim) {
        return;
    }
    uint64_t cur = atomic_load_explicit(&lim->used_bytes, memory_order_relaxed);
    for (;;) {
        uint64_t next = (bytes >= cur) ? 0u : (cur - bytes);
        if (atomic_compare_exchange_weak_explicit(&lim->used_bytes, &cur, next,
                                                  memory_order_acq_rel, memory_order_relaxed)) {
            return;
        }
    }
}

bool prpl_ring_init(prpl_ring_i64_t *r, size_t cap) {
    if (!r || cap == 0u || cap > (SIZE_MAX / sizeof(int64_t))) {
        return false;
    }
    r->buf = (int64_t *)calloc(cap, sizeof(int64_t));
    if (!r->buf) {
        r->cap = 0;
        r->head = 0;
        r->len = 0;
        return false;
    }
    r->cap = cap;
    r->head = 0;
    r->len = 0;
    return true;
}

void prpl_ring_push(prpl_ring_i64_t *r, int64_t val) {
    if (!r || !r->buf || r->cap == 0u) {
        return;
    }
    if (r->len == r->cap) {
        r->buf[r->head] = val;
        r->head = (r->head + 1u) % r->cap;
    } else {
        size_t tail = (r->head + r->len) % r->cap;
        r->buf[tail] = val;
        r->len++;
    }
}

bool prpl_ring_pop(prpl_ring_i64_t *r, int64_t *out) {
    if (!r || !r->buf || r->cap == 0u || r->len == 0u) {
        return false;
    }
    if (out) {
        *out = r->buf[r->head];
    }
    r->head = (r->head + 1u) % r->cap;
    r->len--;
    return true;
}

bool prpl_ring_get(const prpl_ring_i64_t *r, size_t index, int64_t *out) {
    if (!r || !r->buf || r->cap == 0u || index >= r->len) {
        return false;
    }
    if (out) {
        *out = r->buf[(r->head + index) % r->cap];
    }
    return true;
}

void prpl_ring_destroy(prpl_ring_i64_t *r) {
    if (!r) {
        return;
    }
    free(r->buf);
    r->buf = NULL;
    r->cap = 0;
    r->head = 0;
    r->len = 0;
}

void prpl_board_init(prpl_board_t *b) {
    if (!b) {
        return;
    }
    memset(b, 0, sizeof(*b));
}

static bool board_upsert(prpl_board_kv_t row[PRPL_BOARD_MAX_KEYS], const char *key, int64_t val) {
    if (!key)
        return false;
    prpl_board_map map = {.slots = row, .capacity = PRPL_BOARD_MAX_KEYS};
    prpl_board_slot *slot = prpl_board_entry(&map, key);
    if (!slot)
        return false;
    slot->val = val;
    return true;
}

static uint64_t board_put_unlocked(prpl_board_t *b, const char *key, int64_t val) {
    if (!b || !key) {
        return b ? b->version : 0u;
    }
    uint64_t cur_slot = b->version % PRPL_BOARD_MAX_VERSIONS;
    uint64_t next = b->version + 1u;
    uint64_t next_slot = next % PRPL_BOARD_MAX_VERSIONS;
    prpl_board_kv_t staging[PRPL_BOARD_MAX_KEYS];
    memcpy(staging, b->snaps[cur_slot], sizeof(staging));
    if (!board_upsert(staging, key, val)) {
        return b->version;
    }
    memcpy(b->snaps[next_slot], staging, sizeof(staging));
    b->version = next;
    return b->version;
}

static bool board_get_at_unlocked(const prpl_board_t *b, uint64_t ver, const char *key,
                                  int64_t *out) {
    if (!b || !key) {
        return false;
    }
    uint64_t v = ver <= b->version ? ver : b->version;
    if (b->version >= PRPL_BOARD_MAX_VERSIONS && v <= b->version - PRPL_BOARD_MAX_VERSIONS) {
        return false;
    }
    uint64_t slot_idx = v % PRPL_BOARD_MAX_VERSIONS;
    prpl_board_map map = {.slots = (prpl_board_slot *)b->snaps[slot_idx],
                          .capacity = PRPL_BOARD_MAX_KEYS};
    const prpl_board_slot *slot = prpl_board_find(&map, key);
    if (slot && out)
        *out = slot->val;
    return slot != NULL;
}

uint64_t prpl_board_put(prpl_board_t *b, const char *key, int64_t val) {
    BOARD_LOCK();
    uint64_t ver = board_put_unlocked(b, key, val);
    BOARD_UNLOCK();
    return ver;
}

bool prpl_board_get_at(const prpl_board_t *b, uint64_t ver, const char *key, int64_t *out) {
    BOARD_LOCK();
    bool ok = board_get_at_unlocked(b, ver, key, out);
    BOARD_UNLOCK();
    return ok;
}

int64_t prpl_board_get_or_make(prpl_board_t *b, const char *key, int64_t (*maker)(void *ctx),
                               void *ctx) {
    if (!b || !key || !maker) {
        return 0;
    }
    BOARD_LOCK();
    int64_t existing = 0;
    if (board_get_at_unlocked(b, b->version, key, &existing)) {
        BOARD_UNLOCK();
        return existing;
    }
    BOARD_UNLOCK();
    int64_t created = maker(ctx);
    BOARD_LOCK();
    if (board_get_at_unlocked(b, b->version, key, &existing)) {
        BOARD_UNLOCK();
        return existing;
    }
    board_put_unlocked(b, key, created);
    BOARD_UNLOCK();
    return created;
}

static int cmp_write_round(const void *pa, const void *pb) {
    const prpl_board_write_t *a = (const prpl_board_write_t *)pa;
    const prpl_board_write_t *b = (const prpl_board_write_t *)pb;
    if (a->round_idx < b->round_idx)
        return -1;
    if (a->round_idx > b->round_idx)
        return 1;
    return 0;
}

uint64_t prpl_board_commit_cap(prpl_board_t *b, const prpl_board_write_t *writes, size_t count) {
    if (!b) {
        return 0u;
    }
    prpl_board_write_t *sorted = NULL;
    if (count > 0u) {
        if (!writes || count > (SIZE_MAX / sizeof(prpl_board_write_t))) {
            BOARD_LOCK();
            uint64_t v = b->version;
            BOARD_UNLOCK();
            return v;
        }
        sorted = (prpl_board_write_t *)malloc(count * sizeof(prpl_board_write_t));
        if (!sorted) {
            BOARD_LOCK();
            uint64_t v = b->version;
            BOARD_UNLOCK();
            return v;
        }
        memcpy(sorted, writes, count * sizeof(prpl_board_write_t));
        qsort(sorted, count, sizeof(prpl_board_write_t), cmp_write_round);
    }
    BOARD_LOCK();
    uint64_t cur_slot = b->version % PRPL_BOARD_MAX_VERSIONS;
    uint64_t next = b->version + 1u;
    uint64_t next_slot = next % PRPL_BOARD_MAX_VERSIONS;
    memcpy(b->snaps[next_slot], b->snaps[cur_slot], sizeof(b->snaps[0]));
    for (size_t i = 0; i < count; ++i) {
        (void)board_upsert(b->snaps[next_slot], sorted[i].key, sorted[i].val);
    }
    b->version = next;
    uint64_t ver = b->version;
    BOARD_UNLOCK();
    free(sorted);
    return ver;
}
