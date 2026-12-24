// Exercise the generated runtime with a real pool. Both workers must reach the barrier.
#define main prpl_program_main
#include "test_server.c"
#undef main
#include "fence_probe.h"
#include <assert.h>

static prpl_val_t targets[2];
static pthread_barrier_t writers;
static bool abort_wave;
static atomic_uint staged_rows;

// Hold segment zero at the barrier until segment one stages all 256 rows.
// Neither live board may change before the publication fence.
static void stall_segment(size_t index, prpl_vboard_t *local) {
    pthread_barrier_wait(&writers);
    if (index == 1) {
        for (unsigned i = 0; i < 256; ++i) {
            char key[24];
            snprintf(key, sizeof(key), "point-%u", i);
            pv_board_store(local, key, pv_int(i));
            atomic_fetch_add(&staged_rows, 1);
        }
    }
    pthread_barrier_wait(&writers);
    assert(atomic_load(&staged_rows) == 256);
    assert(!prpl_board_find(targets[1].as.board->table, "point-255"));
}

static prpl_val_t select_targets(prpl_vrec_t *env, int count, const prpl_val_t *args) {
    prpl_val_t list = pv_list_new();
    for (size_t i = 0; i < 2; ++i)
        pv_list_push_mut(list.as.list, targets[i]);
    return list;
}

static prpl_val_t select_inputs(prpl_vrec_t *env, int count, const prpl_val_t *args) {
    prpl_val_t list = pv_list_new();
    for (size_t i = 0; i < 2; ++i)
        pv_list_push_mut(list.as.list, pv_int(i));
    return list;
}

static int64_t visible(size_t lane) {
    return prpl_board_find(targets[lane].as.board->table, "epoch")->val.as.i;
}

static prpl_val_t publish_epoch(prpl_vrec_t *env, int count, const prpl_val_t *args) {
    assert(count == 2);
    size_t index = (size_t)args[1].as.i;
    assert(index < 2 && args[0].as.board != targets[index].as.board);
    stall_segment(index, args[0].as.board);
    pv_board_store(args[0].as.board, "epoch", pv_int(2));
    pv_board_store(args[0].as.board, "owned payload", pv_text("new bytes"));
    pthread_barrier_wait(&writers);
    assert(visible(0) == 1 && visible(1) == 1);
    if (abort_wave && index == 1)
        prpl_claim(INT64_MAX);
    return pv_bool(true);
}

static void check_directory(void) {
    prpl_vboard_t base = {.table = pv_board_map_new(128)};
    base.table->policy = PRPL_STORAGE_DENSE;
    prpl_val_t row = pv_list_new();
    pv_list_push_mut(row.as.list, pv_int(5));
    pv_board_store(&base, "37", row);
    prpl_vboard_t child = {.table = pv_board_snapshot(base.table)};
    pv_inherit_rows(child.table, base.table);
    pv_board_store(&child, "epoch", pv_int(1));
    assert(pv_pinned_row(child.table, 37) == pv_pinned_row(base.table, 37));
    assert(pv_board_remove(&child.table, "37"));
    assert(!pv_pinned_row(child.table, 37));
    assert(pv_pinned_row(base.table, 37));
    for (unsigned i = 0; i < 50; ++i) {
        char key[24];
        snprintf(key, sizeof(key), "slot-%u", i);
        pv_board_store(&child, key, pv_int(i));
    }
    assert(child.table->capacity > 8 && !pv_pinned_row(child.table, 37));
    pv_list_push_mut(row.as.list, pv_int(6));
    pv_board_store(&child, "37", row);
    assert(pv_pinned_row(child.table, 37)->len == 2);
    assert(pv_pinned_row(base.table, 37)->len == 1);
    puts("Inherited rows survived overlay growth, deletion and replacement.");
}

int main(void) {
    g_prpl_fault_hook = prpl_unwind_raise;
    check_directory();
    prpl_cap_start(2);
    assert(!pthread_barrier_init(&writers, NULL, 2));
    prpl_http_server server = {.state = PTHREAD_RWLOCK_INITIALIZER,
                               .schedule = PTHREAD_MUTEX_INITIALIZER,
                               .available_work = PTHREAD_COND_INITIALIZER};
    test_admission(&server);
    test_depth(&server);
    test_capacity(&server);
    server.limits.reads = pv_list_new();
    pv_list_push_mut(server.limits.reads.as.list, pv_text("GET /status"));
    server.limits.targets = pv_fn(select_targets, NULL);
    server.limits.worker = pv_fn(publish_epoch, NULL);
    server.limits.inputs = pv_fn(select_inputs, NULL);
    server.limits.consumer = pv_fn(publish_epoch, NULL);
    prpl_board_map *old[2];
    for (size_t i = 0; i < 2; ++i) {
        targets[i] = pv_std_board("open", 0, NULL);
        old[i] = targets[i].as.board->table;
        old[i]->policy = PRPL_STORAGE_DENSE;
        pv_board_store(targets[i].as.board, "epoch", pv_int(1));
        pv_board_store(targets[i].as.board, "owned payload", pv_text("old bytes"));
    }
    server.parent = prpl_storage_take();
    g_prpl_live_bytes = prpl_owned_bytes = 0;
    atomic_init(&server.available, INT64_MAX);
    prpl_credit = &server.available;
    abort_wave = true;
    test_fence(&server, false);
    test_fence(&server, true);
    puts("Drain ceiling, dispatch depth, recursion and parked reader shutdown/fault passed.");
    assert(visible(0) == 1 && visible(1) == 1);
    assert(atomic_load(&server.available) == INT64_MAX);
    for (size_t i = 0; i < 2; ++i) {
        assert(targets[i].as.board->table == old[i]);
        assert(!strcmp(prpl_board_find(old[i], "owned payload")->val.as.s, "old bytes"));
    }
    abort_wave = false;
    assert(atomic_load(&staged_rows) == 256);
    assert(!prpl_board_find(targets[1].as.board->table, "point-255"));
    atomic_store(&staged_rows, 0);
    assert(prpl_http_partitions(&server));
    assert(visible(0) == 2 && visible(1) == 2);
    assert(!prpl_board_find(targets[0].as.board->table, "point-255"));
    for (unsigned i = 0; i < 256; ++i) {
        char key[24];
        snprintf(key, sizeof(key), "point-%u", i);
        assert(prpl_board_find(targets[1].as.board->table, key)->val.as.i == (int64_t)i);
    }
    puts("A stalled segment allowed 256 peer writes. Rollback hid them and retry published all.");
    for (size_t i = 0; i < 2; ++i) {
        prpl_vboard_t *board = targets[i].as.board;
        assert(board->table != old[i] && board->spare == old[i]);
        assert(!strcmp(prpl_board_find(board->table, "owned payload")->val.as.s, "new bytes"));
    }
    prpl_credit = NULL;
    prpl_storage_restore(server.parent);
    g_prpl_live_bytes = server.parent.mark.live;
    prpl_owned_bytes = server.parent.mark.owned;
    pthread_mutex_destroy(&server.schedule);
    pthread_cond_destroy(&server.available_work);
    pthread_rwlock_destroy(&server.state);
    pthread_barrier_destroy(&writers);
    prpl_rt_thread_cleanup();
    puts("Two concurrent writers. Readers saw the old epoch. Fault rolled back both. Retry "
         "published both.");
}
