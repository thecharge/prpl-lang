#ifndef PRPL_BOARD_CORE_H
#define PRPL_BOARD_CORE_H

#ifndef PRPL_VAL_RUNTIME_DEFINED
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#endif

// The fixed ABI owns inline keys. Generated programs own keys in their arena.
typedef struct {
#ifdef PRPL_VAL_RUNTIME_DEFINED
    const char *key;
    prpl_val_t val;
    prpl_owner *owner;
    prpl_owner *key_storage;
#else
    char key[32];
    int64_t val;
#endif
    size_t sequence;
    bool deleted;
#ifdef PRPL_VAL_RUNTIME_DEFINED
    // Use the slot's tail padding for small keys. Longer keys retain their own storage.
    char inline_key[sizeof(size_t) - sizeof(bool)];
#endif
} prpl_board_slot;

#ifdef PRPL_VAL_RUNTIME_DEFINED
typedef enum {
    PRPL_STORAGE_DEFAULT,
    PRPL_STORAGE_DENSE,
    PRPL_STORAGE_SHARED,
    PRPL_STORAGE_INTERN
} prpl_storage_policy;
#endif

typedef struct prpl_board_map {
#ifdef PRPL_VAL_RUNTIME_DEFINED
    const struct prpl_board_map *base;
    size_t visible;
    prpl_vlist_t **rows;
    size_t inherited_rows;
    prpl_storage_policy policy;
    struct prpl_text_pool *pool;
#endif
    prpl_board_slot *slots;
    size_t capacity;
    size_t count;
    size_t last;
} prpl_board_map;

#ifdef PRPL_VAL_RUNTIME_DEFINED
// Only canonical decimal keys alias integer lookups. Sparse keys keep their hash slots.
static inline size_t prpl_board_index(const char *key, size_t capacity) {
    if (!*key || (*key == '0' && key[1]))
        return capacity;
    size_t index = 0;
    for (; *key; ++key) {
        if (*key < '0' || *key > '9' || index > (SIZE_MAX - 9u) / 10u)
            return capacity;
        index = index * 10u + (size_t)(*key - '0');
        if (index >= capacity)
            return capacity;
    }
    return index;
}
#endif

static inline size_t prpl_board_hash(const char *key) {
    // FNV-1a followed by an avalanche. Power-of-two tables select only low bits.
#ifdef CBMC
#pragma CPROVER check push
#pragma CPROVER check disable "unsigned-overflow"
#endif
    uint64_t hash = UINT64_C(14695981039346656037);
    for (const unsigned char *p = (const unsigned char *)key; *p; ++p)
        hash = (hash ^ *p) * UINT64_C(1099511628211);
    hash ^= hash >> 33;
    hash *= UINT64_C(0xff51afd7ed558ccd);
    hash ^= hash >> 33;
    hash *= UINT64_C(0xc4ceb9fe1a85ec53);
#ifdef CBMC
#pragma CPROVER check pop
#endif
    return (size_t)(hash ^ (hash >> 33));
}

static inline size_t prpl_board_position(const prpl_board_map *map, const char *key) {
    size_t first = map->capacity;
    size_t begin = 0;
    size_t hash;
#ifdef PRPL_VAL_RUNTIME_DEFINED
    if (map->policy == PRPL_STORAGE_DENSE) {
        begin = map->capacity / 2;
        size_t index = prpl_board_index(key, SIZE_MAX);
        if (index < begin)
            return index;
        hash = index == SIZE_MAX ? prpl_board_hash(key) : index;
    } else
#endif
        hash = prpl_board_hash(key);
    size_t at = begin + hash % (map->capacity - begin);
    for (size_t probes = begin; probes < map->capacity; ++probes) {
        const prpl_board_slot *slot = &map->slots[at];
        if (slot->sequence) {
            if (!strcmp(slot->key, key))
                return at;
        } else if (!slot->deleted) {
            return first < map->capacity ? first : at;
        } else if (first == map->capacity) {
            first = at;
        }
        at = at + 1 == map->capacity ? begin : at + 1;
    }
    return first;
}

static inline const prpl_board_slot *prpl_board_find(const prpl_board_map *map, const char *key) {
    size_t at = prpl_board_position(map, key);
    return at < map->capacity && map->slots[at].sequence ? &map->slots[at] : NULL;
}

static inline prpl_board_slot *prpl_board_entry(prpl_board_map *map, const char *key) {
    size_t at = prpl_board_position(map, key);
    if (at == map->capacity)
        return NULL;
    prpl_board_slot *slot = &map->slots[at];
    if (!slot->sequence) {
#ifdef PRPL_VAL_RUNTIME_DEFINED
        size_t bytes = strlen(key) + 1u;
        char *copy = slot->inline_key;
        if (bytes > sizeof(slot->inline_key))
            copy = prpl_owner_reserve(&slot->key_storage, bytes);
        memcpy(copy, key, bytes);
        slot->key = copy;
#else
        if (strlen(key) >= sizeof(slot->key))
            return NULL;
        memcpy(slot->key, key, strlen(key) + 1);
#endif
        slot->deleted = false;
        slot->sequence = ++map->last;
        ++map->count;
    }
    return slot;
}

static inline bool prpl_board_erase(prpl_board_map *map, const char *key) {
    size_t at = prpl_board_position(map, key);
    if (at == map->capacity || !map->slots[at].sequence)
        return false;
#ifdef PRPL_VAL_RUNTIME_DEFINED
    if (map->rows) {
        size_t width = map->inherited_rows ? map->inherited_rows : map->capacity;
        size_t index = prpl_board_index(key, width);
        if (index < width)
            map->rows[index] = NULL;
    }
    prpl_owner *owner = map->slots[at].owner;
    prpl_owner *key_storage = map->slots[at].key_storage;
    prpl_owner_reset(key_storage);
    prpl_owner_reset(owner);
#endif
    memset(&map->slots[at], 0, sizeof(map->slots[at]));
#ifdef PRPL_VAL_RUNTIME_DEFINED
    map->slots[at].owner = owner;
    map->slots[at].key_storage = key_storage;
#endif
    map->slots[at].deleted = true;
    --map->count;
    return true;
}
#endif
