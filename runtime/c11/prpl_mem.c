/* Task 8.6: Zero-storage mem.limit boundaries (MemoryError.Full / F008),
 * flat-memory Ring<T>, and MVCC Board<T> (snapshot isolation, single-flight
 * get_or_make, and deterministic highest-round-wins cap commits).
 */
#include "prpl_rt.h"

#include <stdlib.h>
#include <string.h>

#if !defined(CBMC) && defined(__unix__)
#include <pthread.h>
static pthread_mutex_t g_board_mu = PTHREAD_MUTEX_INITIALIZER;
#define BOARD_LOCK() pthread_mutex_lock(&g_board_mu)
#define BOARD_UNLOCK() pthread_mutex_unlock(&g_board_mu)
#else
#define BOARD_LOCK() ((void)0)
#define BOARD_UNLOCK() ((void)0)
#endif

bool prpl_mem_limit_charge(prpl_mem_limit_t *lim, uint64_t bytes) {
    if (!lim || bytes > lim->limit_bytes || lim->used_bytes > (lim->limit_bytes - bytes)) {
        return false;
    }
    lim->used_bytes += bytes;
    return true;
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
    if (bytes >= lim->used_bytes) {
        lim->used_bytes = 0;
    } else {
        lim->used_bytes -= bytes;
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

static void board_upsert(prpl_board_kv_t row[PRPL_BOARD_MAX_KEYS], const char *key, int64_t val) {
    if (!key) {
        return;
    }
    for (size_t i = 0; i < PRPL_BOARD_MAX_KEYS; ++i) {
        if (row[i].occupied && strcmp(row[i].key, key) == 0) {
            row[i].val = val;
            return;
        }
    }
    for (size_t i = 0; i < PRPL_BOARD_MAX_KEYS; ++i) {
        if (!row[i].occupied) {
            row[i].occupied = true;
            strncpy(row[i].key, key, sizeof(row[i].key) - 1u);
            row[i].key[sizeof(row[i].key) - 1u] = '\0';
            row[i].val = val;
            return;
        }
    }
}

static uint64_t board_put_unlocked(prpl_board_t *b, const char *key, int64_t val) {
    if (!b || !key || b->version + 1u >= PRPL_BOARD_MAX_VERSIONS) {
        return b ? b->version : 0u;
    }
    uint64_t next = b->version + 1u;
    memcpy(b->snaps[next], b->snaps[b->version], sizeof(b->snaps[0]));
    board_upsert(b->snaps[next], key, val);
    b->version = next;
    return b->version;
}

static bool board_get_at_unlocked(const prpl_board_t *b, uint64_t ver, const char *key,
                                  int64_t *out) {
    if (!b || !key) {
        return false;
    }
    uint64_t v = ver <= b->version ? ver : b->version;
    if (v >= PRPL_BOARD_MAX_VERSIONS) {
        v = PRPL_BOARD_MAX_VERSIONS - 1u;
    }
    const prpl_board_kv_t *row = b->snaps[v];
    for (size_t i = 0; i < PRPL_BOARD_MAX_KEYS; ++i) {
        if (row[i].occupied && strcmp(row[i].key, key) == 0) {
            if (out) {
                *out = row[i].val;
            }
            return true;
        }
    }
    return false;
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
    int64_t created = maker(ctx);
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
    if (b->version + 1u >= PRPL_BOARD_MAX_VERSIONS) {
        uint64_t v = b->version;
        BOARD_UNLOCK();
        free(sorted);
        return v;
    }
    uint64_t next = b->version + 1u;
    memcpy(b->snaps[next], b->snaps[b->version], sizeof(b->snaps[0]));
    for (size_t i = 0; i < count; ++i) {
        board_upsert(b->snaps[next], sorted[i].key, sorted[i].val);
    }
    b->version = next;
    uint64_t ver = b->version;
    BOARD_UNLOCK();
    free(sorted);
    return ver;
}
