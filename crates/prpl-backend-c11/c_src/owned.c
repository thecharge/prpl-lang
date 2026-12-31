#define PRPL_TREE_PAGE_BYTES 65536u
// Reclaimable payloads live outside bump pages. The owning arena supplies the handles.
#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/mman.h>
#define PRPL_LARGE_OWNERS 1

enum {
    PRPL_MAPPED_POOL_SLOTS = 16,
    PRPL_MAPPED_POOL_MAX_BYTES = 8u * 1024u * 1024u,
};

typedef struct {
    void *bytes;
    size_t capacity;
} prpl_mapped_spare;

static PRPL_TLS prpl_mapped_spare prpl_mapped_pool[PRPL_MAPPED_POOL_SLOTS];
static PRPL_TLS size_t prpl_mapped_pool_bytes;

static void *prpl_mapped_pool_take(size_t size) {
    for (size_t i = 0; i < PRPL_MAPPED_POOL_SLOTS; ++i) {
        if (prpl_mapped_pool[i].bytes && prpl_mapped_pool[i].capacity == size) {
            void *block = prpl_mapped_pool[i].bytes;
            prpl_mapped_pool[i].bytes = NULL;
            prpl_mapped_pool[i].capacity = 0;
            prpl_mapped_pool_bytes -= size;
            ASAN_UNPOISON_MEMORY_REGION(block, size);
            return block;
        }
    }
    return NULL;
}

static bool prpl_mapped_pool_put(void *bytes, size_t capacity) {
    if (!bytes || capacity == 0u || capacity > PRPL_MAPPED_POOL_MAX_BYTES - prpl_mapped_pool_bytes)
        return false;
    for (size_t i = 0; i < PRPL_MAPPED_POOL_SLOTS; ++i) {
        if (prpl_mapped_pool[i].bytes)
            continue;
        prpl_mapped_pool[i].bytes = bytes;
        prpl_mapped_pool[i].capacity = capacity;
        prpl_mapped_pool_bytes += capacity;
        ASAN_POISON_MEMORY_REGION(bytes, capacity);
        return true;
    }
    return false;
}

static void prpl_release_mapped_pool(void) {
    for (size_t i = 0; i < PRPL_MAPPED_POOL_SLOTS; ++i) {
        if (!prpl_mapped_pool[i].bytes)
            continue;
        ASAN_UNPOISON_MEMORY_REGION(prpl_mapped_pool[i].bytes, prpl_mapped_pool[i].capacity);
        munmap(prpl_mapped_pool[i].bytes, prpl_mapped_pool[i].capacity);
        prpl_mapped_pool_bytes -= prpl_mapped_pool[i].capacity;
        prpl_mapped_pool[i].bytes = NULL;
        prpl_mapped_pool[i].capacity = 0;
    }
}

// Keep the exact mapping size. The kernel can back dense arrays with fewer page faults.
static void *prpl_map_payload(size_t size) {
    void *warm = prpl_mapped_pool_take(size);
    if (warm)
        return warm;
    void *block = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (block == MAP_FAILED)
        return NULL;
#ifdef MADV_HUGEPAGE
    if (size >= 4u * 1024u * 1024u)
        (void)madvise(block, size, MADV_HUGEPAGE);
#endif
    return block;
}
#endif

typedef struct prpl_owner {
    struct prpl_owner *next, *loan;
    bool detached;
    void *bytes;
    size_t capacity;
    bool mapped;
    bool growing;
    bool self_contained;
#ifdef PRPL_EMBEDDED_NO_STD
    // The freestanding arena has a single foreground owner. ISRs only post copied events.
    bool borrowed;
#else
    _Atomic bool borrowed;
#endif
    bool marks;
    bool pending;
} prpl_owner;

typedef struct {
    uint32_t generation;
    uint32_t values[];
} prpl_marks;

// Reuse nested boolean buffers without sharing live generations. Bound idle bytes per thread.
#ifndef PRPL_EMBEDDED_NO_STD
enum { PRPL_MARK_SLOTS = 8 };
static PRPL_TLS prpl_owner prpl_mark_pool[PRPL_MARK_SLOTS];
static PRPL_TLS size_t prpl_mark_bytes;
#endif

static PRPL_TLS prpl_owner *prpl_owners;
static PRPL_TLS bool prpl_detached_cleanup;
static PRPL_TLS int64_t prpl_owned_bytes;
static void *prpl_rt_alloc(size_t n);

// Large blocks must be returnable even when a different worker retires them.
static void *prpl_owner_resize(prpl_owner *owner, size_t size) {
#ifdef PRPL_LARGE_OWNERS
    if (owner->mapped) {
        void *block = mremap(owner->bytes, owner->capacity, size, MREMAP_MAYMOVE);
        return block == MAP_FAILED ? NULL : block;
    }
    if (size >= PRPL_TREE_PAGE_BYTES) {
        void *block = prpl_map_payload(size);
        if (!block)
            return NULL;
        if (owner->bytes) {
            memcpy(block, owner->bytes, owner->capacity);
            prpl_volatile_zero_rt(owner->bytes, owner->capacity);
            free(owner->bytes);
        }
        owner->mapped = true;
        return block;
    }
#endif
    return realloc(owner->bytes, size);
}

static bool prpl_cache_marks(prpl_owner *owner) {
#ifdef PRPL_EMBEDDED_NO_STD
    (void)owner;
    return false;
#else
    if (!owner->marks || owner->capacity > 64u * PRPL_TREE_PAGE_BYTES - prpl_mark_bytes)
        return false;
    for (size_t i = 0; i < PRPL_MARK_SLOTS; ++i) {
        if (prpl_mark_pool[i].bytes)
            continue;
        prpl_mark_pool[i] = *owner;
        prpl_mark_pool[i].next = NULL;
        prpl_mark_bytes += owner->capacity;
        return true;
    }
    return false;
#endif
}

static void prpl_owner_reset(prpl_owner *owner) {
    if (!owner || !owner->bytes)
        return;
    if (owner->growing)
        prpl_slots_drop(owner->capacity);
    if (prpl_cache_marks(owner)) {
        ASAN_POISON_MEMORY_REGION(owner->bytes, owner->capacity);
    } else {
        prpl_volatile_zero_rt(owner->bytes, owner->capacity);
#ifdef PRPL_EMBEDDED_NO_STD
        prpl_slot_release(owner->bytes);
#else
#ifdef PRPL_LARGE_OWNERS
        if (owner->mapped) {
            if (!prpl_mapped_pool_put(owner->bytes, owner->capacity))
                munmap(owner->bytes, owner->capacity);
            owner->mapped = false;
        } else
#endif
            free(owner->bytes);
#endif
    }
    owner->bytes = NULL;
    if (owner->pending) {
        owner->pending = false;
        owner->capacity = 0;
        return;
    }
    prpl_owned_bytes -= (int64_t)owner->capacity;
    if (!prpl_detached_cleanup)
        pv_mem_release((int64_t)owner->capacity);
    owner->capacity = 0;
}

#ifndef PRPL_EMBEDDED_NO_STD
static void prpl_discard_marks(prpl_owner *spare) {
    if (!spare->bytes)
        return;
    ASAN_UNPOISON_MEMORY_REGION(spare->bytes, spare->capacity);
    spare->marks = false;
    prpl_mark_bytes -= spare->capacity;
    prpl_owned_bytes += (int64_t)spare->capacity;
    bool saved = prpl_detached_cleanup;
    prpl_detached_cleanup = true;
    prpl_owner_reset(spare);
    prpl_detached_cleanup = saved;
}
#endif

static void prpl_release_marks(void) {
#ifndef PRPL_EMBEDDED_NO_STD
    for (size_t i = 0; i < PRPL_MARK_SLOTS; ++i)
        prpl_discard_marks(&prpl_mark_pool[i]);
#ifdef PRPL_LARGE_OWNERS
    prpl_release_mapped_pool();
#endif
#endif
}

static prpl_owner *prpl_find_marks(size_t size) {
#ifdef PRPL_EMBEDDED_NO_STD
    (void)size;
    return NULL;
#else
    prpl_owner *small = NULL;
    for (size_t i = 0; i < PRPL_MARK_SLOTS; ++i) {
        prpl_owner *slot = &prpl_mark_pool[i];
        if (slot->capacity >= size && slot->capacity / 2 <= size)
            return slot;
        if (slot->bytes && slot->capacity < size)
            small = slot;
    }
    if (small)
        prpl_discard_marks(small);
    return NULL;
#endif
}

// Register the first loan in the reader's arena. Later reads share its lifetime.
static void prpl_borrow_owner(prpl_owner *owner) {
    if (owner->borrowed)
        return;
    prpl_owner *ticket = prpl_rt_alloc(sizeof(*ticket));
    ticket->next = prpl_owners;
    ticket->loan = owner;
    prpl_owners = ticket;
    owner->borrowed = true;
}

static void prpl_owner_unwind(prpl_owner *mark) {
    while (prpl_owners && prpl_owners != mark) {
        prpl_owner *owner = prpl_owners;
        prpl_owners = owner->next;
        if (owner->loan) {
            owner = owner->loan;
            owner->borrowed = false;
            if (!owner->detached)
                continue;
        }
        prpl_owner_reset(owner);
    }
}

static void *prpl_owner_reserve(prpl_owner **slot, size_t needed) {
    prpl_owner *owner = *slot;
    if (!owner) {
        owner = prpl_rt_alloc(sizeof(*owner));
        owner->next = prpl_owners;
        prpl_owners = owner;
        *slot = owner;
    }
    if (owner->capacity >= needed && owner->capacity / 2 <= needed)
        return owner->bytes;
    prpl_owner_reset(owner);
    prpl_charge_raw(needed);
    owner->capacity = (needed + 15u) & ~(size_t)15u;
#ifdef PRPL_EMBEDDED_NO_STD
    owner->bytes = prpl_slot_alloc(owner->capacity);
#else
    owner->bytes = prpl_owner_resize(owner, owner->capacity);
#endif
    if (owner->bytes)
        prpl_owned_bytes += (int64_t)owner->capacity;
    if (!owner->bytes)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
    return owner->bytes;
}

#if defined(PRPL_MEM_ENGINE_TREE) && !defined(PRPL_PACKAGE_COUNT) && !defined(__wasm__) &&         \
    !defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_RESIZABLE_OWNER 1
// Grow a collection without publishing a new allocation until it succeeds.
// The arena owns the handle and the slot profiler includes the actual capacity.
static void *prpl_owner_grow(prpl_owner **slot, size_t bytes) {
    prpl_owner *owner = *slot;
    if (!owner) {
        owner = prpl_rt_alloc(sizeof(*owner));
        owner->growing = true;
    }
    if (bytes <= owner->capacity)
        return owner->bytes;
    size_t extra = bytes - owner->capacity;
    prpl_charge_raw(extra);
    void *larger = prpl_owner_resize(owner, bytes);
    if (!larger) {
        pv_mem_release((int64_t)extra);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, g_prpl_allocation_line);
        return NULL;
    }
    if (!*slot) {
        owner->next = prpl_owners;
        prpl_owners = owner;
        *slot = owner;
    }
    owner->bytes = larger;
    owner->capacity = bytes;
    prpl_owned_bytes += (int64_t)extra;
    prpl_slots_take(extra);
    return larger;
}
#endif
