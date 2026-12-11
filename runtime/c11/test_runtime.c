/* Comprehensive C11 test & benchmark suite for libprpl_rt (Tasks 8.1–8.10). */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#undef NDEBUG
#include <assert.h>
#include <errno.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#if defined(__linux__)
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>
#endif

static int64_t make_42(void *ctx) {
    int *calls = (int *)ctx;
    (*calls)++;
    return 42;
}

static double cap_square_round(size_t r, void *ctx) {
    (void)ctx;
    double x = ((double)r + 0.5) / 10000.0;
    return (x * x) / 10000.0;
}

static void record_defer_bit(int bit, void *ctx) {
    int *log = (int *)ctx;
    log[log[0] + 1] = bit;
    log[0]++;
}

static uint64_t now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ((uint64_t)ts.tv_sec * UINT64_C(1000000000)) + (uint64_t)ts.tv_nsec;
}

static void test_owner_math_and_stack_guard(void) {
    prpl_owner_table_reset();
    prpl_gptr_t gp = prpl_gptr_pack(77u, 1024u);
    assert(prpl_gptr_slot(gp) == 77u);
    assert(prpl_gptr_offset(gp) == 1024u);

    double arr[5] = {3.0, -0.0, 0.0, NAN, -2.0};
    prpl_sort_f64(arr, 5u);
    assert(arr[0] == -2.0);
    assert(arr[3] == 3.0);
    assert(isnan(arr[4]));
    assert(prpl_sqrt_f64(9.0) == 3.0);
    assert(prpl_pow_f64(2.0, 3.0) == 8.0);

    uint32_t depth = 0u;
    assert(prpl_stack_enter(&depth, 2u));
    assert(prpl_stack_enter(&depth, 2u));
    assert(!prpl_stack_enter(&depth, 2u));
    prpl_stack_leave(&depth);
    assert(depth == 1u);
}

static void test_tree_wipe_adoption_and_pool(void) {
    prpl_owner_table_reset();
    uint16_t auth_pkg =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    uint16_t app_pkg =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);

    prpl_tree_region_t secret_reg;
    prpl_tree_init(&secret_reg, auth_pkg);
    uint8_t *secret = (uint8_t *)prpl_tree_alloc(&secret_reg, 64u);
    assert(secret != NULL);
    memset(secret, 0x5Au, 64u);
    prpl_tree_reset(&secret_reg);
    /* Verify volatile zero-wipe actually cleared bytes in RAM (Task 8.4) */
    for (size_t i = 0; i < 64u; ++i) {
        assert(secret[i] == 0u);
    }
    assert(prpl_owner_get(auth_pkg)->allocated_bytes == 64u);
    prpl_tree_free(&secret_reg);

    /* O(1) page adoption */
    prpl_tree_region_t parent, child;
    prpl_tree_init(&parent, app_pkg);
    prpl_tree_init(&child, app_pkg);
    char *msg = (char *)prpl_tree_alloc(&child, 32u);
    strcpy(msg, "adopted");
    prpl_tree_adopt(&parent, &child);
    assert(child.page_count == 0u);
    assert(parent.page_count == 1u);
    assert(strcmp(msg, "adopted") == 0);
    prpl_tree_free(&parent);

    /* std/pool fixed slots */
    prpl_pool_t pool;
    assert(prpl_pool_init(&pool, 32u, 2u));
    void *a = prpl_pool_acquire(&pool);
    void *b = prpl_pool_acquire(&pool);
    assert(a != NULL && b != NULL && prpl_pool_acquire(&pool) == NULL);
    prpl_pool_release(&pool, a);
    assert(prpl_pool_acquire(&pool) == a);
    prpl_pool_destroy(&pool);
}

static void test_slab_simd_and_clock_spill(void) {
    uint8_t ctrl[16] = {
        PRPL_SLOT_EMPTY, PRPL_SLOT_LIVE | 3u, PRPL_SLOT_PINNED | 1u, PRPL_SLOT_SPILLED | 2u,
        PRPL_SLOT_EMPTY, PRPL_SLOT_LIVE,      PRPL_SLOT_EMPTY,       PRPL_SLOT_PINNED,
        PRPL_SLOT_LIVE,  PRPL_SLOT_EMPTY,     PRPL_SLOT_SPILLED,     PRPL_SLOT_LIVE,
        PRPL_SLOT_EMPTY, PRPL_SLOT_LIVE,      PRPL_SLOT_PINNED,      PRPL_SLOT_EMPTY};
    assert(prpl_slab_probe_simd(ctrl, PRPL_SLOT_EMPTY) ==
           prpl_slab_probe_scalar(ctrl, PRPL_SLOT_EMPTY));
    assert(prpl_slab_probe_simd(ctrl, PRPL_SLOT_LIVE) ==
           prpl_slab_probe_scalar(ctrl, PRPL_SLOT_LIVE));
    assert(prpl_slab_probe_simd(ctrl, PRPL_SLOT_PINNED) ==
           prpl_slab_probe_scalar(ctrl, PRPL_SLOT_PINNED));
    assert(prpl_slab_probe_simd(ctrl, PRPL_SLOT_SPILLED) ==
           prpl_slab_probe_scalar(ctrl, PRPL_SLOT_SPILLED));
    assert(prpl_select_backend(64u, true) == PRPL_BACKEND_SLAB);
    assert(prpl_select_backend(4096u, false) == PRPL_BACKEND_TREE);

    prpl_owner_table_reset();
    uint16_t spillable =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    uint16_t secret_pkg =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);

    char spill_path[128];
    snprintf(spill_path, sizeof(spill_path), "/tmp/prpl_c11_spill_%d.bin", (int)getpid());
    prpl_slab_t slab;
    /* Budget holds exactly 2 slots (512 bytes) -> 3rd allocation forces CLOCK spill */
    assert(prpl_slab_init(&slab, 512u, spill_path));
    int s_sec = prpl_slab_alloc(&slab, secret_pkg, 1u, "TOPSECRET", 10u, false);
    int s_cold = prpl_slab_alloc(&slab, spillable, 2u, "COLD_DATA", 10u, false);
    assert(s_sec >= 0 && s_cold >= 0);

    prpl_slab_pause_region(&slab, 1u);
    prpl_slab_pause_region(&slab, 2u);

    /* Allocate 3rd slot: region 1 has NO_SPILL so ONLY region 2 may spill! */
    int s_hot = prpl_slab_alloc(&slab, spillable, 3u, "HOT_DATA!", 10u, false);
    assert(s_hot >= 0);
    assert(slab.spill_events == 1u);
    assert((slab.ctrl[s_sec] & 0xC0u) == PRPL_SLOT_LIVE);
    assert((slab.ctrl[s_cold] & 0xC0u) == PRPL_SLOT_SPILLED);

    char out[16] = {0};
    assert(prpl_slab_read(&slab, s_cold, out, 10u));
    assert(strcmp(out, "COLD_DATA") == 0);
    assert(slab.reload_events == 1u);

    prpl_slab_free_region(&slab, 1u);
    assert(slab.data[s_sec][0] == 0u);
    prpl_slab_destroy(&slab);
    unlink(spill_path);
}

static void test_mem_limit_ring_1m_and_mvcc_board(void) {
    prpl_mem_limit_t lim = {128u, 0u};
    assert(prpl_mem_limit_charge(&lim, 64u));
    assert(!prpl_mem_limit_charge(&lim, 65u));
    assert(lim.used_bytes == 64u);

    /* 1,000,000 pushes into a 4-slot Ring<int> with flat memory (Task 8.6) */
    prpl_ring_i64_t r;
    assert(prpl_ring_init(&r, 4u));
    for (int64_t i = 0; i < 1000000; ++i) {
        prpl_ring_push(&r, i);
    }
    assert(r.len == 4u);
    int64_t first = 0;
    assert(prpl_ring_pop(&r, &first));
    assert(first == 999996);
    prpl_ring_destroy(&r);

    /* MVCC Board: snapshot isolation, single-flight get_or_make, highest-round-wins */
    prpl_board_t b;
    prpl_board_init(&b);
    uint64_t v1 = prpl_board_put(&b, "x", 10);
    uint64_t v2 = prpl_board_put(&b, "x", 20);
    int64_t got1 = 0, got2 = 0;
    assert(prpl_board_get_at(&b, v1, "x", &got1) && got1 == 10);
    assert(prpl_board_get_at(&b, v2, "x", &got2) && got2 == 20);

    int calls = 0;
    assert(prpl_board_get_or_make(&b, "once", make_42, &calls) == 42);
    assert(prpl_board_get_or_make(&b, "once", make_42, &calls) == 42);
    assert(calls == 1);

    prpl_board_write_t ws[3] = {{5u, "k", 500}, {1u, "k", 100}, {3u, "k", 300}};
    uint64_t v3 = prpl_board_commit_cap(&b, ws, 3u);
    int64_t gk = 0;
    assert(prpl_board_get_at(&b, v3, "k", &gk) && gk == 500);
}

static void test_schedulers_tree_sum_and_defer_unwind(void) {
    const size_t rounds = 10000u;
    double *out1 = (double *)calloc(rounds, sizeof(double));
    double *out4 = (double *)calloc(rounds, sizeof(double));
    double *out16 = (double *)calloc(rounds, sizeof(double));
    double *out_pin = (double *)calloc(rounds, sizeof(double));
    assert(out1 && out4 && out16 && out_pin);

    assert(
        prpl_cap_parallel_map(rounds, 1u, PRPL_SCHED_WORK_STEALING, cap_square_round, NULL, out1));
    assert(
        prpl_cap_parallel_map(rounds, 4u, PRPL_SCHED_WORK_STEALING, cap_square_round, NULL, out4));
    assert(prpl_cap_parallel_map(rounds, 16u, PRPL_SCHED_WORK_STEALING, cap_square_round, NULL,
                                 out16));
    assert(prpl_cap_parallel_map(rounds, 4u, PRPL_SCHED_PINNED, cap_square_round, NULL, out_pin));

    double s1 = prpl_tree_sum_f64(out1, rounds);
    double s4 = prpl_tree_sum_f64(out4, rounds);
    double s16 = prpl_tree_sum_f64(out16, rounds);
    double spin = prpl_tree_sum_f64(out_pin, rounds);
    uint64_t b1 = 0, b4 = 0, b16 = 0, bpin = 0;
    memcpy(&b1, &s1, 8u);
    memcpy(&b4, &s4, 8u);
    memcpy(&b16, &s16, 8u);
    memcpy(&bpin, &spin, 8u);
    assert(b1 == b4 && b1 == b16 && b1 == bpin);

    free(out1);
    free(out4);
    free(out16);
    free(out_pin);

    /* Structured cancellation LIFO MSB->LSB defer_mask unwind */
    uint64_t mask = (UINT64_C(1) << 0u) | (UINT64_C(1) << 3u) | (UINT64_C(1) << 7u);
    int log[8] = {0};
    prpl_unwind_defer_mask(&mask, record_defer_bit, log);
    assert(mask == 0u);
    assert(log[0] == 3 && log[1] == 7 && log[2] == 3 && log[3] == 0);
}

static void test_linux_seccomp_sandbox(void) {
#if defined(__linux__) && !defined(__SANITIZE_THREAD__)
    pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        prpl_sandbox_caps_t caps = {false, false, false};
        if (prpl_sandbox_apply_linux(caps) != 0) {
            _exit(2);
        }
        errno = 0;
        int fd = socket(AF_INET, SOCK_STREAM, 0);
        if (fd >= 0 || errno != EPERM) {
            _exit(3);
        }
        _exit(0);
    }
    int status = 0;
    assert(waitpid(pid, &status, 0) == pid);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
#endif
}

static void test_hardware_speed_otel(void) {
    /* 1. Mode OFF: 0 recorded spans */
    prpl_otel_ring_t off_ring;
    prpl_otel_init(&off_ring, PRPL_OTEL_OFF);
    prpl_otel_emit_fast(&off_ring, 1u, 10u, 20u);
    prpl_otel_span_rec_t batch[16];
    assert(prpl_otel_flush_batch(&off_ring, batch, 16u) == 0u);

    /* 2. Mode STREAM: saturation never blocks and counts drops accurately */
    prpl_otel_ring_t ring;
    prpl_otel_init(&ring, PRPL_OTEL_STREAM);
    uint64_t t0 = now_ns();
    for (uint32_t i = 0; i < 400u; ++i) {
        uint64_t s = prpl_otel_now_ticks();
        prpl_otel_emit_fast(&ring, i, s, s + 5u);
    }
    uint64_t elapsed_ns = now_ns() - t0;
    assert(elapsed_ns < UINT64_C(50000000)); /* non-blocking fast path */
    assert(atomic_load(&ring.dropped_spans) == (400u - PRPL_OTEL_RING_CAP));
    assert(prpl_otel_flush_batch(&ring, batch, 16u) == 16u);
}

int main(void) {
    test_owner_math_and_stack_guard();
    test_tree_wipe_adoption_and_pool();
    test_slab_simd_and_clock_spill();
    test_mem_limit_ring_1m_and_mvcc_board();
    test_schedulers_tree_sum_and_defer_unwind();
    test_linux_seccomp_sandbox();
    test_hardware_speed_otel();
    printf("libprpl_rt C11 runtime suite: ALL PASS\n");
    return 0;
}
