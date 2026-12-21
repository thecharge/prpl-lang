/* Regression tests for Bug Map R1-R18 (runtime/c11 hardening & correctness). */
#include "prpl_rt.h"
extern bool prpl_cluster_mac_self_test(void);

#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int64_t nested_board_maker(void *ctx) {
    prpl_board_t *b = (prpl_board_t *)ctx;
    /* Must not deadlock when maker touches the board (R9). */
    prpl_board_put(b, "inner_key", 77);
    return 42;
}

int main(void) {
    prpl_owner_table_reset();

    /* R1, R2, R3, R4: Hardened page alignment, adopt wipe, reset non-leak, owner byte sub. */
    uint16_t sec_owner =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    uint16_t norm_owner =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    prpl_tree_region_t reg;
    prpl_tree_init(&reg, sec_owner);
    for (int cycle = 0; cycle < 5; ++cycle) {
        for (int i = 0; i < 4; ++i) {
            void *p = prpl_tree_alloc(&reg, 60000);
            assert(p != NULL);
            memset(p, 0xA5, 60000);
        }
        assert(reg.page_count == 4);
        prpl_tree_reset(&reg);
        assert(reg.page_count == 1);
        assert(prpl_owner_get(sec_owner)->allocated_bytes == 0);
    }
    /* Adopt hardened child into normal parent -> child page retains hardened flag (R2). */
    prpl_tree_region_t parent;
    prpl_tree_init(&parent, norm_owner);
    void *secret_ptr = prpl_tree_alloc(&reg, 128);
    assert(secret_ptr != NULL && reg.head->hardened);
    prpl_tree_adopt(&parent, &reg);
    assert(parent.head != NULL && parent.head->hardened);
    prpl_tree_free(&parent);

    /* R5, R7, R8: Slab handle stability across compaction + overlong spill path rejection. */
    prpl_slab_t slab;
    char long_path[300];
    memset(long_path, 'a', sizeof(long_path) - 1);
    long_path[sizeof(long_path) - 1] = '\0';
    assert(!prpl_slab_init(&slab, 4096, long_path));
    assert(prpl_slab_init(&slab, 4096, NULL));
    int h0 = prpl_slab_alloc(&slab, norm_owner, 1, "first", 6, false);
    int h1 = prpl_slab_alloc(&slab, norm_owner, 2, "second", 7, false);
    int h2 = prpl_slab_alloc(&slab, norm_owner, 3, "third", 6, false);
    assert(h0 >= 0 && h1 >= 0 && h2 >= 0);
    prpl_slab_free_region(&slab, 1);
    size_t moved = prpl_slab_compact_step(&slab, 4);
    assert(moved >= 1);
    char buf[16] = {0};
    assert(prpl_slab_read(&slab, h2, buf, 6));
    assert(strcmp(buf, "third") == 0);
    prpl_slab_free_region(&slab, 2);
    prpl_slab_free_region(&slab, 3);
    assert(prpl_owner_get(norm_owner)->allocated_bytes == 0);
    prpl_slab_destroy(&slab);

    /* R9, R10: Nested get_or_make without deadlock + >31 board versions without silent drop. */
    prpl_board_t board;
    prpl_board_init(&board);
    assert(prpl_board_get_or_make(&board, "outer", nested_board_maker, &board) == 42);
    int64_t val = 0;
    assert(prpl_board_get_at(&board, board.version, "inner_key", &val) && val == 77);
    for (int i = 0; i < 40; ++i) {
        uint64_t prev = board.version;
        uint64_t next = prpl_board_put(&board, "counter", i);
        assert(next == prev + 1);
    }
    assert(prpl_board_get_at(&board, board.version, "counter", &val) && val == 39);

    /* R11: Accurate pow(2.0, -1074.0) subnormal. */
    double sub = prpl_pow_f64(2.0, -1074.0);
    assert(sub > 0.0 && sub < 1e-320);

    /* R17: OTel JSON escaping prevents injection. */
    prpl_otel_rich_span_t sp;
    memset(&sp, 0, sizeof(sp));
    sp.name = "bad\"name\\inject\n";
    sp.node_id = "n1";
    sp.transport = "local";
    char json_line[512];
    size_t n = prpl_otel_encode_otlp_json_line(&sp, json_line, sizeof(json_line));
    assert(n > 0 && strstr(json_line, "bad\\\"name\\\\inject\\n") != NULL);

    /* R15: Cluster frame keyed MAC covers trace_ctx and rejects tampering. */
    assert(prpl_cluster_mac_self_test());

    printf("runtime_regressions_ok=true\n");
    return 0;
}
