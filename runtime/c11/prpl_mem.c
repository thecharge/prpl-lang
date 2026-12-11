/* Task 8.6: Zero-storage mem.limit boundaries, flat-memory Ring<T>,
 * and MVCC Board<T> (snapshot isolation, single-flight get_or_make,
 * and deterministic highest-round-wins cap commits).
 */
#include "prpl_rt.h"

#include <stdlib.h>
#include <string.h>

bool prpl_mem_limit_charge(prpl_mem_limit_t *lim, uint64_t bytes) {
    if (bytes > lim->limit_bytes || lim->used_bytes > (lim->limit_bytes - bytes)) {
        return false;
    }
    lim->used_bytes += bytes;
    return true;
}

bool prpl_ring_init(prpl_ring_i64_t *r, size_t cap) {
    if (cap == 0u) {
        return false;
    }
    r->buf = (int64_t *)calloc(cap, sizeof(int64_t));
    if (!r->buf) {
        return false;
    }
    r->cap = cap;
    r->head = 0;
    r->len = 0;
    return true;
}

void prpl_ring_push(prpl_ring_i64_t *r, int64_t val) {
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
    if (r->len == 0u) {
        return false;
    }
    if (out) {
        *out = r->buf[r->head];
    }
    r->head = (r->head + 1u) % r->cap;
    r->len--;
    return true;
}

void prpl_ring_destroy(prpl_ring_i64_t *r) {
    free(r->buf);
    r->buf = NULL;
    r->cap = 0;
    r->len = 0;
}

void prpl_board_init(prpl_board_t *b) { memset(b, 0, sizeof(*b)); }

static void board_upsert(prpl_board_kv_t row[PRPL_BOARD_MAX_KEYS], const char *key, int64_t val) {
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

uint64_t prpl_board_put(prpl_board_t *b, const char *key, int64_t val) {
    if (b->version + 1u >= PRPL_BOARD_MAX_VERSIONS) {
        return b->version;
    }
    uint64_t next = b->version + 1u;
    memcpy(b->snaps[next], b->snaps[b->version], sizeof(b->snaps[0]));
    board_upsert(b->snaps[next], key, val);
    b->version = next;
    return b->version;
}

bool prpl_board_get_at(const prpl_board_t *b, uint64_t ver, const char *key, int64_t *out) {
    uint64_t v = ver <= b->version ? ver : b->version;
    const prpl_board_kv_t *row = b->snaps[v];
    for (size_t i = 0; i < PRPL_BOARD_MAX_KEYS; ++i) {
        if (row[i].occupied && strcmp(row[i].key, key) == 0) {
            if (out)
                *out = row[i].val;
            return true;
        }
    }
    return false;
}

int64_t prpl_board_get_or_make(prpl_board_t *b, const char *key, int64_t (*maker)(void *ctx),
                               void *ctx) {
    int64_t existing = 0;
    if (prpl_board_get_at(b, b->version, key, &existing)) {
        return existing;
    }
    int64_t created = maker(ctx);
    prpl_board_put(b, key, created);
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
    if (b->version + 1u >= PRPL_BOARD_MAX_VERSIONS) {
        return b->version;
    }
    prpl_board_write_t *sorted = (prpl_board_write_t *)malloc(count * sizeof(prpl_board_write_t));
    if (!sorted && count > 0u) {
        return b->version;
    }
    if (count > 0u) {
        memcpy(sorted, writes, count * sizeof(prpl_board_write_t));
        qsort(sorted, count, sizeof(prpl_board_write_t), cmp_write_round);
    }
    uint64_t next = b->version + 1u;
    memcpy(b->snaps[next], b->snaps[b->version], sizeof(b->snaps[0]));
    for (size_t i = 0; i < count; ++i) {
        board_upsert(b->snaps[next], sorted[i].key, sorted[i].val);
    }
    free(sorted);
    b->version = next;
    return b->version;
}
