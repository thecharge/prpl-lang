/* Compile next to hosted mixed-owner output. Inspect real storage after the program returns. */
#define main run_program
#define PRPL_PROFILE_SLOTS 1
#include "application.c"
#undef main
#include <assert.h>

static void check_owner(size_t id, const char *name, enum prpl_package_engine engine) {
    assert(!strcmp(prpl_package_names[id], name));
    assert(prpl_engine[id] == engine);
    prpl_cursor current = prpl_cursors[id];
    assert(current.head && current.used && current.used <= current.head->capacity);
    assert(prpl_package_bytes[id] >= current.used);
    if (engine == PRPL_P_FIXED)
        assert(current.head->capacity == PRPL_PACKAGE_FIXED_BYTES);
    if (engine == PRPL_P_SLAB)
        assert(current.head->capacity == 8388608);
    if (engine == PRPL_P_TREE)
        assert(current.head->capacity == 65536);
}

int main(int argc, char **argv) {
    assert(argc == 3 && PRPL_PACKAGE_COUNT == 2);
    assert(run_program(1, argv) == 0);
    assert(prpl_package_id == 0);
    check_owner(0, "settings_profile", atoi(argv[1]));
    check_owner(1, "geo", atoi(argv[2]));
    assert(prpl_cursors[0].head != prpl_cursors[1].head);
    assert(16 * prpl_slots.acquired == prpl_package_bytes[0] + prpl_package_bytes[1]);
    prpl_arena_mark_t before = prpl_arena_save();
    size_t live = prpl_slots.live;
    for (size_t id = 0; id < 2; ++id) {
        prpl_package_id = id;
        for (int i = 0; i < 10; ++i)
            assert(prpl_rt_alloc(19000));
    }
    prpl_package_id = 0;
    prpl_arena_rewind(before);
    assert(live == prpl_slots.live);
    for (size_t id = 0; id < 2; ++id) {
        assert(prpl_cursors[id].head == before.saved[id].head);
        assert(prpl_cursors[id].used == before.saved[id].used);
    }
    prpl_rt_thread_cleanup();
    assert(!prpl_slots.live && prpl_slots.acquired == prpl_slots.released);
    return 0;
}
