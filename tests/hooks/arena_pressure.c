/* Compile beside the unmodified C11 candidate. Never start the gateway. */
#define main gateway_entry
#define PRPL_PROFILE_SLOTS 1
#include "application.c"
#undef main
#include <assert.h>

static size_t acquisitions;

void *__real_malloc(size_t);
void *__wrap_malloc(size_t size) {
    acquisitions++;
    return __real_malloc(size);
}

void *__real_mmap(void *, size_t, int, int, int, off_t);
void *__wrap_mmap(void *address, size_t size, int prot, int flags, int fd, off_t offset) {
    acquisitions++;
    return __real_mmap(address, size, prot, flags, fd, offset);
}

static prpl_mem_budget_t outer = {.limit = 32}, inner = {.limit = 128, .prev = &outer};

static unsigned overflows;
static void check_error(const char *code, const char *msg, int line) {
    assert(!strcmp(code, "F008") && !strcmp(msg, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW));
    assert(!line);
    overflows++;
}

static void check_alignment(void) {
    size_t before = acquisitions;
    g_prpl_fault_hook = check_error;
    for (size_t i = 0; i < 15; ++i) {
        assert(!prpl_rt_alloc(SIZE_MAX - i));
        assert(!prpl_rt_alloc_raw(SIZE_MAX - i));
    }
    assert(overflows == 30 && before == acquisitions);
    assert(!g_prpl_live_bytes && !g_prpl_allocated_bytes);
    g_prpl_fault_hook = NULL;
}

static void check_refusal(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    size_t before = acquisitions;
    g_prpl_mem = &inner;
    if (setjmp(outer.jb) == 0) {
        prpl_rt_alloc(33);
        assert(false);
    }
    assert(outer.tripped && outer.needed == 48 && !inner.tripped);
    assert(acquisitions == before && g_prpl_allocated_bytes == 0);
    assert(!prpl_slots.live && !prpl_slots.peak && !prpl_slots.acquired && !prpl_slots.released);
    assert(g_prpl_live_bytes == 0 && outer.used == 0 && inner.used == 0);
    g_prpl_mem = NULL;
    g_prpl_in_fault = false;
    assert(prpl_rt_alloc(32));
    assert(prpl_slots.live == 2 && prpl_slots.peak == 2 && prpl_slots.acquired == 2);
    assert(g_prpl_live_bytes == 32 && g_prpl_allocated_bytes == 32);
    assert(acquisitions > before);
    prpl_arena_rewind(mark);
    assert(g_prpl_live_bytes == 0);
    assert(!prpl_slots.live && prpl_slots.released == 2);
}

static void check_slots(void) {
    prpl_arena_mark_t base = prpl_arena_save();
    assert(prpl_rt_alloc(1));
    prpl_arena_mark_t partial = prpl_arena_save();
    assert(prpl_rt_alloc_raw(17));
    assert(prpl_slots.live == 3 && prpl_slots.peak == 3 && prpl_slots.acquired == 5);
    prpl_arena_rewind(partial);
    assert(prpl_slots.live == 1 && prpl_slots.released == 4);
    assert(prpl_rt_alloc(33));
    assert(prpl_slots.live == 4 && prpl_slots.peak == 4 && prpl_slots.acquired == 8);
    prpl_arena_rewind(base);
    assert(!prpl_slots.live && prpl_slots.released == 8);
}

#if defined(PRPL_MEM_ENGINE_TREE)
static void check_adoption(void) {
    prpl_arena_mark_t empty = prpl_arena_save();
    size_t plateau = acquisitions;
    uint64_t resets = g_prpl_arena_resets;
    for (int i = 0; i < 10000; ++i) {
        prpl_storage parent = prpl_storage_take();
        unsigned char *data = prpl_rt_alloc_raw(4096);
        for (size_t j = 0; j < 4096; ++j)
            assert(data[j] == 0);
        memset(data, 0x5a, 4096);
        prpl_http_root child = {.storage = prpl_storage_take()};
        prpl_root_adopt(&parent.mark, &child);
        assert(prpl_slots.live == 256 && prpl_slots.peak == 256);
        assert(!child.storage.mark.page && child.storage.mark.live == 0);
        assert(parent.mark.live == 4096 && g_prpl_live_bytes == 4096);
        prpl_storage_restore(parent);
        assert(data[0] == 0x5a && data[4095] == 0x5a);
        prpl_arena_rewind(empty);
        assert(!g_prpl_tree_head && g_prpl_tree_cache_len == 1);
        assert(g_prpl_live_bytes == 0 && acquisitions == plateau);
    }
    assert(g_prpl_arena_resets == resets + 10000);
    assert(!prpl_slots.live && prpl_slots.acquired == 2560008 && prpl_slots.released == 2560008);
}
#endif

static void check_nested_deletion(void) {
    prpl_arena_mark_t empty = prpl_arena_save();
    prpl_board_map *map = pv_board_map_new(16);
    prpl_val_t items = pv_list_new();
    prpl_val_t record = pv_rec_new();
    pv_rec_set_mut(record.as.rec, "item", pv_text("preserved"));
    pv_list_push_mut(items.as.list, record);
    const char *key = "a long key that requires independent storage for the key itself";
    prpl_board_slot *neighbor = pv_board_assign(&map, "0");
    pv_board_place(map, neighbor, items);
    int64_t retained = prpl_owned_bytes;
    assert(retained > 0);
    for (int i = 0; i < 1000; ++i) {
        prpl_board_slot *entry = pv_board_assign(&map, key);
        pv_board_place(map, entry, items);
        assert(entry->key_storage && entry->key_storage->bytes);
        assert(entry->owner && entry->owner->self_contained && entry->owner->bytes);
        int64_t extra = (int64_t)(entry->key_storage->capacity + entry->owner->capacity);
        assert(prpl_owned_bytes == retained + extra);
        int64_t before = g_prpl_live_bytes;
        assert(pv_board_remove(&map, key) && !pv_board_remove(&map, key));
        assert(!pv_board_lookup(map, key) && prpl_owned_bytes == retained);
        assert(g_prpl_live_bytes == before - extra);
        const prpl_board_slot *other = pv_board_lookup(map, "0");
        assert(other == neighbor && other->val.as.list->len == 1);
        prpl_val_t nested = pv_at(other->val.as.list, 0);
        assert(!strcmp(nested.as.rec->entries[0].val.as.s, "preserved"));
    }
    prpl_arena_rewind(empty);
    assert(prpl_owned_bytes == 0 && g_prpl_live_bytes == 0);
}

int main(void) {
    check_alignment();
    check_refusal();
    check_slots();
    assert(g_prpl_spill_forbid);
#if defined(PRPL_MEM_ENGINE_TREE)
    check_adoption();
#endif
    check_nested_deletion();
    assert(!prpl_slots.live && prpl_slots.acquired == prpl_slots.released);
    return 0;
}
