/* Exercise rollover, exact buffer boundaries and resource reuse in the runtime suite. */
#ifndef PRPL_TEST_RUNTIME_EDGES_H
#define PRPL_TEST_RUNTIME_EDGES_H

#include "prpl_rt.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void test_board_history_boundary(void) {
    prpl_board_t board;
    prpl_board_init(&board);
    for (uint64_t i = 1; i <= PRPL_BOARD_MAX_VERSIONS; ++i)
        assert(prpl_board_put(&board, "sequence", (int64_t)i) == i);
    int64_t value;
    assert(!prpl_board_get_at(&board, 0, "sequence", &value));
    assert(prpl_board_get_at(&board, 1, "sequence", &value) && value == 1);
    prpl_board_write_t next = {0, "other", 77};
    uint64_t version = prpl_board_commit_cap(&board, &next, 1);
    assert(version == PRPL_BOARD_MAX_VERSIONS + 1);
    assert(!prpl_board_get_at(&board, 1, "sequence", &value));
    assert(prpl_board_get_at(&board, version, "sequence", &value));
    assert(value == PRPL_BOARD_MAX_VERSIONS);
}

static void test_buffer_edges(void) {
    prpl_pool_t bad_pool;
    assert(!prpl_pool_init(&bad_pool, 32u, (SIZE_MAX / 32u) + 1u));
    prpl_ring_i64_t bad_ring;
    assert(!prpl_ring_init(&bad_ring, (SIZE_MAX / sizeof(int64_t)) + 1u));
    uint8_t bytes[] = {17, 18, 19, 20};
    prpl_volatile_zero(bytes + 1, 2);
    assert(bytes[0] == 17 && !bytes[1] && !bytes[2] && bytes[3] == 20);
    double data[] = {2, 1, 0};
    uint64_t raw = UINT64_C(0x7ff8000000000033);
    memcpy(&data[2], &raw, sizeof(raw));
    prpl_sort_f64(data, 2);
    uint64_t after;
    memcpy(&after, &data[2], sizeof(after));
    assert(data[0] == 1 && data[1] == 2 && raw == after);

    prpl_otel_span_rec_t spans[2] = {{1, 2, 3}, {4, 5, 6}};
    uint8_t frame[48];
    memset(frame, 0x5a, sizeof(frame));
    assert(prpl_otel_encode_otlp_batch(spans, 2, frame, 28) == 28);
    assert(frame[4] == 1 && frame[8] == 1 && frame[28] == 0x5a);
}

static void test_escaped_trace_fields(void) {
    prpl_otel_rich_span_t span = {
        .name = "a \"path\\file\"\n\r\t\001!", .node_id = "n", .transport = "tcp"};
    char buf[1024];
    size_t n = prpl_otel_encode_otlp_json_line(&span, buf, sizeof(buf));
    assert(n > 0 && n == strlen(buf));
    assert(strstr(buf, "\"name\":\"a \\\"path\\\\file\\\"\\n\\r\\t\\u0001!\",") != NULL);
    assert(prpl_otel_encode_otlp_json_line(&span, buf, n) == 0);
    assert(prpl_otel_encode_otlp_json_line(&span, buf, n + 1) == n);
    char transport[65];
    memset(transport, 'x', sizeof(transport) - 1);
    transport[64] = '\0';
    span.transport = transport;
    assert(prpl_otel_encode_otlp_json_line(&span, buf, sizeof(buf)) > 0);
    const char *field = strstr(buf, "\"transport\":\"");
    assert(field && strspn(field + strlen("\"transport\":\""), "x") == 57);
}

static double checked_round(size_t round, void *ctx) {
    size_t rounds = *(const size_t *)ctx;
    assert(round < rounds);
    return (double)(round + 1);
}

static void test_scheduler_round_boundaries(void) {
    size_t rounds = 7;
    double out[8] = {0};
    for (size_t workers = 1; workers <= 2; ++workers) {
        assert(
            prpl_cap_parallel_map(rounds, workers, PRPL_SCHED_PINNED, checked_round, &rounds, out));
        assert(out[6] == 7 && out[7] == 0);
        assert(prpl_cap_parallel_map(rounds, workers, PRPL_SCHED_WORK_STEALING, checked_round,
                                     &rounds, out));
        assert(out[6] == 7 && out[7] == 0);
    }
}

static void test_slab_reused_handles(uint16_t owner, prpl_slab_t *slab) {
    assert(prpl_slab_init(slab, 128, NULL));
    for (int i = 0; i < 5; ++i)
        assert(prpl_slab_alloc(slab, owner, (uint32_t)i + 1, &i, sizeof(i), false) == i);
    prpl_slab_free_region(slab, 2);
    prpl_slab_free_region(slab, 3);
    assert(prpl_slab_compact_step(slab, 1) == 1);
    int extra = 99;
    int fresh = prpl_slab_alloc(slab, owner, 6, &extra, sizeof(extra), false);
    assert(fresh >= 0);
    int reused = prpl_slab_alloc(slab, owner, 7, &extra, sizeof(extra), false);
    assert(reused >= 0 && reused != fresh && reused != 4);
    int value;
    assert(prpl_slab_read(slab, 4, &value, sizeof(value)) && value == 4);
    assert(prpl_slab_read(slab, reused, &value, sizeof(value)) && value == extra);
    for (uint32_t i = 1; i <= 7; ++i)
        prpl_slab_free_region(slab, i);
    assert(!prpl_slab_read(slab, 4, &value, sizeof(value)));
    assert(prpl_owner_get(owner)->allocated_bytes == 0);
    prpl_slab_destroy(slab);
}

static void test_zero_descriptor_and_spill(void) {
    prpl_owner_table_reset();
    uint16_t owner =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    prpl_slab_t *slab = calloc(1, sizeof(*slab));
    assert(slab);
    test_slab_reused_handles(owner, slab);
    char path[sizeof(slab->spill_path) + 1];
    memset(path, 'x', sizeof(path));
    path[0] = '.';
    path[1] = '/';
    path[sizeof(path) - 1] = '\0';
    assert(!prpl_slab_init(slab, 16, path));

    /* A service can start without stdin. Its first valid file descriptor is then zero. */
    int saved = dup(STDIN_FILENO);
    if (saved >= 0)
        assert(close(STDIN_FILENO) == 0);
    assert(prpl_slab_init(slab, 16, "boundary.spill") && slab->spill_fd == 0);
    int first = prpl_slab_alloc(slab, owner, 1, "one", 4, false);
    assert(first == 0);
    prpl_slab_pause_region(slab, 1);
    int second = prpl_slab_alloc(slab, owner, 2, "two", 4, false);
    assert(second == 1 && slab->clock_hand == 1);
    char data[4];
    assert(!prpl_slab_read(slab, first, data, sizeof(data)));
    assert(slab->live_ram_bytes == 16 && slab->reload_events == 0);
    prpl_slab_pause_region(slab, 2);
    assert(prpl_slab_read(slab, first, data, sizeof(data)) && !strcmp(data, "one"));
    assert(slab->live_ram_bytes == 16 && slab->reload_events == 1);
    assert(pread(0, data, sizeof(data), PRPL_SLAB_SLOT_BYTES) == 4 && !strcmp(data, "two"));
    prpl_slab_free_region(slab, 2);
    assert(pread(0, data, sizeof(data), PRPL_SLAB_SLOT_BYTES) == 4 && !memcmp(data, "\0\0\0", 4));
    assert(prpl_owner_get(owner)->allocated_bytes == 16);
    prpl_slab_free_region(slab, 1);
    int view = dup(slab->spill_fd);
    assert(view > 0);
    prpl_slab_destroy(slab);
    assert(slab->spill_fd == -1 && lseek(view, 0, SEEK_END) == 0);
    assert(close(view) == 0);
    free(slab);

    prpl_otel_ring_t ring;
    prpl_otel_init(&ring, PRPL_OTEL_FILE);
    prpl_otel_emit_fast(&ring, 1, 5, 6);
    assert(prpl_otel_flush_file(&ring, "boundary.bin") == 1);
    prpl_otel_rich_span_t span = {.name = "boundary"};
    assert(prpl_otel_flush_otlp_json_file(&span, 1, "boundary.json", false));
    assert(unlink("boundary.bin") == 0 && unlink("boundary.json") == 0);
    if (saved >= 0) {
        assert(dup2(saved, STDIN_FILENO) == STDIN_FILENO);
        assert(close(saved) == 0);
    }
}

static void test_runtime_edges(void) {
    test_board_history_boundary();
    test_buffer_edges();
    test_escaped_trace_fields();
    test_scheduler_round_boundaries();
    test_zero_descriptor_and_spill();
}

#endif
