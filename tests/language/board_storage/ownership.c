// Probe the exact generated implementation. No alternate allocator or board is linked.
#define main prpl_program_main
#include "strategy.c"
#undef main
#include <assert.h>

static prpl_vboard_t *open_store(const char *policy) {
    prpl_val_t options = pv_rec_new();
    pv_rec_set_mut(options.as.rec, PRPL_STORAGE_FIELD, pv_text(policy));
    return pv_std_board("open", 1, &options).as.board;
}

static void check_exclusive(void) {
    prpl_vboard_t *store = open_store("exclusive");
    pv_board_store(store, "2", pv_text("first"));
    const prpl_board_slot *slot = &store->table->slots[2];
    assert(slot->sequence && !strcmp(slot->key, "2"));
    const void *address = slot->owner->bytes;
    pv_board_store(store, "2", pv_text("other"));
    assert(slot->owner->bytes == address && !strcmp(slot->val.as.s, "other"));
    assert(!store->table->pool && !slot->owner->borrowed);
}

static void check_cow(void) {
    prpl_vboard_t *store = open_store("cow");
    pv_board_store(store, "k", pv_text("first"));
    const prpl_board_slot *slot = prpl_board_find(store->table, "k");
    prpl_owner *owner = slot->owner;
    pv_board_store(store, "k", pv_text("other"));
    assert(slot->owner == owner);
    prpl_val_t view = pv_board_key_operation(store, "get", "k", NULL);
    assert(view.as.s == slot->val.as.s && owner->borrowed);
    pv_board_store(store, "k", pv_text("third"));
    assert(owner != slot->owner && !strcmp(view.as.s, "other"));
    prpl_val_t second = pv_board_key_operation(store, "get", "k", NULL);
    assert(pv_board_remove(&store->table, "k"));
    assert(!strcmp(second.as.s, "third"));
}

static void check_loan_rewind(void) {
    prpl_vboard_t *store = open_store("cow");
    pv_board_store(store, "k", pv_text("first"));
    prpl_board_slot *slot = &store->table->slots[prpl_board_position(store->table, "k")];
    prpl_owner *owner = slot->owner;
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t view = pv_board_key_operation(store, "get", "k", NULL);
    assert(owner->borrowed && view.as.s == slot->val.as.s);
    prpl_arena_rewind(mark);
    assert(!owner->borrowed && owner->bytes);
    mark = prpl_arena_save();
    view = pv_board_key_operation(store, "get", "k", NULL);
    assert(pv_board_remove(&store->table, "k"));
    assert(owner->bytes && !strcmp(view.as.s, "first"));
    prpl_arena_rewind(mark);
    assert(!owner->bytes && !owner->capacity);
}

static void check_dedup(void) {
    prpl_vboard_t *store = open_store("dedup");
    char key[24], text[24];
    for (int i = 0; i < 80; ++i) {
        snprintf(key, sizeof(key), "%d", i);
        snprintf(text, sizeof(text), "group %d", i % 12);
        pv_board_store(store, key, pv_text(text));
    }
    struct prpl_text_pool *pool = store->table->pool;
    assert(pool->used == 12 && store->table->count == 80);
    uint32_t first = prpl_board_find(store->table, "0")->val.as.intern.id;
    assert(first == prpl_board_find(store->table, "12")->val.as.intern.id);
    for (int i = 0; i < 80; i += 12) {
        snprintf(key, sizeof(key), "%d", i);
        assert(pv_board_remove(&store->table, key));
    }
    assert(!pool->blocks[first - 1].owner->bytes);
    pv_board_store(store, "new", pv_text("fresh"));
    assert(prpl_board_find(store->table, "new")->val.as.intern.id == first);
    assert(pool->used == 12);
}

int main(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    check_exclusive();
    check_cow();
    check_loan_rewind();
    check_dedup();
    prpl_arena_rewind(mark);
    puts("Exclusive storage reused. Shared storage detached. 80 text rows used 12 blocks.");
    return 0;
}
