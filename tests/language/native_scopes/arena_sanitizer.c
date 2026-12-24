// Exercise the generated runtime directly, including the still-mapped part of a page.
#define main prpl_program_main
#include "scopes.c"
#undef main
#include <assert.h>

static void acknowledge(void *context) { ++*(unsigned *)context; }

static void check_admission(void) {
    prpl_http_worker_slot workers[PRPL_HTTP_WORKERS];
    for (size_t i = 0; i < PRPL_HTTP_WORKERS; ++i) {
        assert(prpl_http_channel(&workers[i], NULL));
        atomic_store(&workers[i].clients, PRPL_HTTP_CONNECTIONS);
    }
    assert(prpl_http_choose(workers, PRPL_HTTP_WORKERS, 0) == PRPL_HTTP_WORKERS);
    atomic_fetch_sub(&workers[1].clients, 1);
    assert(prpl_http_choose(workers, PRPL_HTTP_WORKERS, 2) == 1);
    assert(prpl_http_worker_count() >= 1 && prpl_http_worker_count() <= PRPL_HTTP_WORKERS);
    assert(prpl_http_choose(workers, 1, 0) == 1);
    atomic_store(&workers[0].clients, 0);
    assert(prpl_http_choose(workers, 1, 0) == 0);
    atomic_store(&workers[1].clients, 0);
    assert(prpl_http_choose(workers, 2, 1) == 1);
    atomic_store(&workers[1].clients, 1);
    assert(prpl_http_choose(workers, 2, 1) == 0);
    atomic_store(&workers[1].clients, PRPL_HTTP_CONNECTIONS - 1);
    atomic_store(&workers[0].clients, PRPL_HTTP_CONNECTIONS);
    int pair[2];
    assert(pipe(pair) == 0);
    assert(prpl_http_assign(&workers[1], pair[0]));
    assert(prpl_http_choose(workers, PRPL_HTTP_WORKERS, 1) == PRPL_HTTP_WORKERS);
    for (size_t i = 0; i < PRPL_HTTP_WORKERS; ++i)
        prpl_http_dispose(&workers[i]);
    assert(fcntl(pair[0], F_GETFD) < 0 && errno == EBADF);
    close(pair[1]);
    puts("Full workers rejected admission. Shutdown closed queued descriptors.");
}

static void check_commit_order(void) {
    static unsigned replies;
    static prpl_mem_budget_t full;
    prpl_unwind_frame_t guard = {.prev = g_prpl_unwind};
    g_prpl_unwind = &guard;
    if (setjmp(guard.jb) == 0) {
        prpl_scope write;
        prpl_scope_begin(&write);
        write.committed = acknowledge;
        write.context = &replies;
        g_prpl_mem = &full;
        prpl_scope_end(&write, pv_text("cannot promote"), true);
        assert(false);
    }
    assert(full.tripped && g_prpl_in_fault && replies == 0);
    g_prpl_mem = NULL;
    g_prpl_unwind = guard.prev;
    g_prpl_in_fault = false;
    prpl_scope retry;
    prpl_scope_begin(&retry);
    retry.committed = acknowledge;
    retry.context = &replies;
    prpl_scope_end(&retry, pv_text("committed"), true);
    assert(replies == 1);
    puts("Failed promotion suppressed acknowledgment. Recovery acknowledged once.");
}

static void check_board_adoption(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_vboard_t board = {.table = pv_board_map_new(8)};
    prpl_scope write;
    prpl_scope_begin(&write);
    prpl_val_t record = pv_rec_new();
    pv_rec_set_mut(record.as.rec, "field", pv_text("stored"));
    pv_board_store(&board, "plain", record);
    const prpl_board_slot *plain = pv_board_lookup(board.table, "plain");
    void *block = plain->owner->bytes;
    size_t bytes = plain->owner->capacity;
    assert(plain->owner->self_contained);
    prpl_val_t nested = pv_std_board("open", 0, NULL);
    pv_board_store(nested.as.board, "k", pv_int(17));
    pv_rec_set_mut(record.as.rec, "field", nested);
    pv_board_store(&board, "nested", record);
    assert(!pv_board_lookup(board.table, "nested")->owner->self_contained);
    prpl_scope_end(&write, pv_null(), true);
    plain = pv_board_lookup(board.table, "plain");
    assert(plain->owner->bytes == block);
    assert(g_prpl_live_bytes >= mark.live + (int64_t)bytes);
    assert(!strcmp(pv_rec_get_field(plain->val, "field").as.s, "stored"));
    nested = pv_rec_get_field(pv_board_lookup(board.table, "nested")->val, "field");
    assert(pv_board_lookup(nested.as.board->table, "k")->val.as.i == 17);
    pv_board_store(&board, "plain", pv_text("changed"));
    assert(!strcmp(pv_board_lookup(board.table, "plain")->val.as.s, "changed"));
    prpl_arena_rewind(mark);
    assert(prpl_owned_bytes == mark.owned && g_prpl_live_bytes == mark.live);
    puts("Board adopted a complete block, promoted a nested handle and released both.");
}

static void check_board_keys(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_board_map *map = pv_board_map_new(8);
    char key[sizeof(prpl_board_slot) + 1];
    size_t width = sizeof(map->slots->inline_key);
    memset(key, 'a', width);
    key[width - 1] = 0;
    prpl_board_slot *small = pv_board_assign(&map, key);
    assert(!small->key_storage && small->key == small->inline_key);
    key[width - 1] = 'a';
    key[width] = 0;
    prpl_board_slot *large = pv_board_assign(&map, key);
    assert(large->key_storage && large->key != large->inline_key);
    size_t charged = large->key_storage->capacity;
    assert(prpl_owned_bytes == mark.owned + (int64_t)charged);
    map = pv_board_copy(map, 16, false);
    assert(pv_board_remove(&map, key));
    assert(prpl_owned_bytes == mark.owned);
    key[width - 1] = 0;
    const prpl_board_slot *moved = pv_board_lookup(map, key);
    assert(moved && moved->key == moved->inline_key && moved != small);
    assert(pv_board_remove(&map, key));
    assert(pv_board_assign(&map, key) == moved);
    assert(prpl_owned_bytes == mark.owned);
    prpl_arena_rewind(mark);
    puts("Inline and owned keys survived growth, removal and reinsertion.");
}

static void check_sparse_edits(void) {
    prpl_vboard_t board = {.table = pv_board_map_new(8)};
    char key[24];
    for (int i = 0; i < 8192; ++i) {
        snprintf(key, sizeof(key), "%d", i);
        pv_board_store(&board, key, pv_text(key));
    }
    prpl_scope outer, inner;
    prpl_scope_begin(&outer);
    pv_board_store(&board, "1", pv_text("changed"));
    assert(board.table->count == 1 && board.table->capacity == 8);
    assert(pv_board_count(board.table) == 8192);
    prpl_scope_begin(&inner);
    prpl_board_write(&board);
    assert(pv_board_remove(&board.table, "1"));
    assert(!pv_board_remove(&board.table, "1"));
    for (int i = 2; i < 512; ++i) {
        snprintf(key, sizeof(key), "%d", i);
        assert(pv_board_remove(&board.table, key));
    }
    assert(!pv_board_lookup(board.table, "1"));
    assert(pv_board_count(board.table) == 8192 - 511);
    pv_board_store(&board, "1", pv_text("reinserted"));
    prpl_scope_end(&inner, pv_null(), true);
    prpl_val_t keys = pv_board_keys(board.table);
    assert(keys.as.list->len == 8192 - 510);
    assert(!strcmp(pv_list_get_opt(keys, 1).as.s, "1"));
    for (int64_t i = 1; i < keys.as.list->len; ++i)
        assert(strcmp(pv_list_get_opt(keys, i - 1).as.s, pv_list_get_opt(keys, i).as.s) < 0);
    assert(!strcmp(pv_board_lookup(board.table, "1")->val.as.s, "reinserted"));
    prpl_scope_end(&outer, pv_null(), false);
    assert(pv_board_count(board.table) == 8192);
    assert(!strcmp(pv_board_lookup(board.table, "1")->val.as.s, "1"));
    prpl_scope_begin(&outer);
    prpl_scope_begin(&inner);
    pv_board_store(&board, "new", pv_text("committed"));
    prpl_scope_end(&inner, pv_null(), true);
    prpl_scope_end(&outer, pv_null(), true);
    assert(pv_board_count(board.table) == 8193);
    assert(!strcmp(pv_board_lookup(board.table, "new")->val.as.s, "committed"));
    puts("Sparse Board edits: 8192 keys, nested commit, rollback, mask and reinsertion passed.");
}

static void check_variable_scratch(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    unsigned char *first = NULL;
    for (size_t size = 1; size <= 32; ++size) {
        unsigned char *block = prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES + size * 16);
        if (!first)
            first = block;
        assert(first == block);
        block[PRPL_TREE_PAGE_BYTES] = 42;
        prpl_arena_rewind(mark);
        assert(g_prpl_live_bytes == mark.live);
        assert(g_prpl_tree_cache_len == 1);
        assert(__asan_address_is_poisoned(block + PRPL_TREE_PAGE_BYTES));
    }
    unsigned char *standard = prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES);
    prpl_arena_rewind(mark);
    assert(__asan_address_is_poisoned(standard));
    assert(prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES) == standard);
    assert(!__asan_address_is_poisoned(standard + PRPL_TREE_PAGE_BYTES - 1));
    prpl_arena_rewind(mark);
    puts("Reused one medium page for 32 variable sizes. ASan verified both page classes.");
}

static void check_writer_retention(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_spare_pages = PRPL_HTTP_SCRATCH;
    for (size_t i = 0; i < PRPL_HTTP_SCRATCH / 2; ++i)
        prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES);
    prpl_arena_rewind(mark);
    size_t warm = g_prpl_tree_cache_len;
    assert(warm >= PRPL_HTTP_SCRATCH / 2 && warm < PRPL_HTTP_SCRATCH);
    prpl_http_idle(0, 1);
    prpl_http_idle(1, 0);
    assert(g_prpl_tree_cache_len == warm);
    prpl_http_write_budget(false);
    for (size_t i = 0; i < PRPL_HTTP_SCRATCH * 2; ++i)
        prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES);
    prpl_arena_rewind(mark);
    assert(g_prpl_tree_cache_len == PRPL_TREE_DEFAULT_SPARES);
    prpl_http_idle(0, 0);
    assert(!g_prpl_tree_cache_len);
    prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES);
    prpl_arena_rewind(mark);
    assert(g_prpl_tree_cache_len == 1);
    prpl_http_write_budget(true);
    for (size_t i = 0; i < PRPL_HTTP_SCRATCH; ++i)
        prpl_rt_alloc_raw(PRPL_TREE_PAGE_BYTES);
    prpl_rt_alloc_raw(2u * PRPL_TREE_PAGE_BYTES);
    prpl_arena_rewind(mark);
    assert(!g_prpl_tree_cache_len);
    prpl_http_write_budget(false);
    assert(prpl_spare_pages == PRPL_TREE_DEFAULT_SPARES);
    puts("A large writer released surplus scratch pages. Streaming released borrowed pages.");
}

static void check_packed_scratch(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_json_stream stream = {0};
    prpl_numbers numbers = {0};
    for (size_t i = 0; i < PRPL_INITIAL_NUMBERS; ++i)
        assert(http_number_append(&stream, &numbers, i + 0.25));
    assert(!numbers.buffer && http_number_data(&numbers) == numbers.initial);
    for (size_t i = PRPL_INITIAL_NUMBERS; i < PRPL_INITIAL_NUMBERS * 3; ++i)
        assert(http_number_append(&stream, &numbers, i + 0.25));
    assert(numbers.buffer && http_number_data(&numbers) != numbers.initial);
    for (size_t i = 0; i < numbers.count; ++i)
        assert(((float *)http_number_data(&numbers))[i] == (float)(i + 0.25));
    prpl_arena_rewind(mark);
    assert(g_prpl_live_bytes == mark.live && prpl_owned_bytes == mark.owned);
    assert(__asan_address_is_poisoned(numbers.initial));
    prpl_release_spares();
    puts("Packed numbers survived scratch spill, growth and rewind.");
}

static void check_page_retirement(void) {
#ifdef PRPL_LARGE_OWNERS
    unsigned char resident;
    prpl_tree_pg_t *kept = prpl_tree_new_page(PRPL_TREE_PAGE_BYTES);
    prpl_tree_pg_t *extra = prpl_tree_new_page(PRPL_TREE_PAGE_BYTES);
    assert(kept && extra);
    kept->cap = extra->cap = PRPL_TREE_PAGE_BYTES;
    assert(__asan_address_is_poisoned(extra->data));
    assert(mincore(extra, 1, &resident) == 0);
    prpl_rt_free_page(extra);
    assert(mincore(extra, 1, &resident) < 0 && errno == ENOMEM);
    assert(mincore(kept, 1, &resident) == 0);
    prpl_rt_free_page(kept);
    puts("A retired page left the address space while its neighbor stayed mapped.");
#endif
}

static void check_exit_parents(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_owner *root = NULL;
    char *kept = prpl_owner_reserve(&root, 32);
    *kept = 42;
    prpl_scope borrowed, outer, inner;
    prpl_scope_begin(&borrowed);
    borrowed.borrowed = true;
    prpl_owner *first = NULL;
    prpl_owner_reserve(&first, 64);
    prpl_scope_begin(&outer);
    prpl_owner *second = NULL;
    prpl_owner_reserve(&second, 128);
    prpl_scope_begin(&inner);
    assert(prpl_owned_bytes == mark.owned + 224);
    prpl_drop_parents();
    assert(prpl_current_scope == &borrowed && prpl_depth == 1);
    assert(prpl_owned_bytes == mark.owned + 32 && *kept == 42);
    prpl_scope_end(&borrowed, pv_null(), false);
    assert(prpl_depth == 0 && !prpl_current_scope);
    prpl_arena_rewind(mark);
    assert(prpl_owned_bytes == mark.owned && g_prpl_live_bytes == mark.live);
    puts("Exit retired nested owners without releasing borrowed storage.");
}

static void check_http_credit(void) {
    size_t original = prpl_http_remaining();
    int64_t limit = g_prpl_global_budget;
    _Atomic int64_t *saved = prpl_credit;
    _Atomic int64_t shared = 512;
    prpl_credit = &shared;
    g_prpl_global_budget = g_prpl_live_bytes + 128;
    assert(prpl_http_remaining() == 128);
    atomic_store(&shared, 64);
    assert(prpl_http_remaining() == 64);
    prpl_http_tail tail = {.limit = 63};
    assert(!prpl_http_hold(&tail, 64) && atomic_load(&shared) == 64);
    tail.limit = 128;
    assert(!prpl_http_hold(&tail, 65) && atomic_load(&shared) == 64);
    assert(prpl_http_hold(&tail, 64) && atomic_load(&shared) == 0);
    prpl_http_release_tail(&tail);
    prpl_http_release_tail(&tail);
    assert(!tail.bytes && atomic_load(&shared) == 64);
    prpl_http_input *waiting = calloc(1, sizeof(*waiting));
    assert(waiting);
    waiting->tail.limit = 64;
    assert(prpl_http_hold(&waiting->tail, 64));
    assert(prpl_http_flush(-1, waiting) == PRPL_CLOSE);
    prpl_http_forget(waiting);
    assert(atomic_load(&shared) == 64);
    g_prpl_global_budget = g_prpl_live_bytes;
    assert(prpl_http_remaining() == 0);
    g_prpl_global_budget += 256;
    assert(prpl_http_remaining() == 64);
    prpl_credit = saved;
    g_prpl_global_budget = limit;
    assert(prpl_http_remaining() == original);
}

int main(void) {
    check_http_credit();
    check_page_retirement();
    check_packed_scratch();
    check_admission();
    check_variable_scratch();
    check_writer_retention();
    check_board_adoption();
    check_board_keys();
    check_sparse_edits();
    check_exit_parents();
    check_commit_order();
    unsigned char *kept = prpl_rt_alloc(16);
    kept[0] = 42;
    prpl_arena_mark_t mark = prpl_arena_save();
    unsigned char *discarded = prpl_rt_alloc_raw(256);
    assert(!__asan_address_is_poisoned(discarded));
    assert(g_prpl_live_bytes == mark.live + 256);
    prpl_arena_rewind(mark);
    assert(g_prpl_live_bytes == mark.live);
    assert(__asan_address_is_poisoned(discarded));
    assert(__asan_address_is_poisoned(discarded + 255));
    unsigned char *recycled = prpl_rt_alloc(128);
    assert(recycled == discarded);
    assert(!__asan_address_is_poisoned(recycled + 127));
    assert(__asan_address_is_poisoned(discarded + 128));
    assert(kept[0] == 42);
    puts("ASan verified rewind, partial page reuse and untouched parent storage");
    return 0;
}
