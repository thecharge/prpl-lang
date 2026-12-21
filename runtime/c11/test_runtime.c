/* Comprehensive C11 test & benchmark suite for libprpl_rt (Tasks 8.1–8.10). */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"
#include "test_config.h"

#undef NDEBUG
#include "test_workspace.h"
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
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

static uint64_t f64_bits(double x) {
    uint64_t b = 0;
    memcpy(&b, &x, sizeof(b));
    return b;
}

static void test_owner_math_and_stack_guard(void) {
    prpl_owner_table_reset();
    /* 64-bit & 32-bit granule pointers (S-MEM-12, S-MEM-13) */
    prpl_gptr_t gp = prpl_gptr_pack(77u, 1024u);
    assert(prpl_gptr_slot(gp) == 77u);
    assert(prpl_gptr_offset(gp) == 1024u);
    prpl_gptr32_t gp32 = prpl_gptr32_pack(513u, 4096u);
    assert(prpl_gptr32_slot(gp32) == 513u);
    assert(prpl_gptr32_offset(gp32) == 4096u);
    assert(prpl_owner_hash7(42u) <= 0x7Fu);
    assert(prpl_owner_get(0u) == NULL);
    uint16_t id0 = prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    assert(prpl_owner_get(id0)->pkg_id == 0u);
    prpl_owner_add_bytes(id0, UINT64_MAX - 5u);
    prpl_owner_add_bytes(id0, 100u);
    assert(prpl_owner_get(id0)->allocated_bytes == UINT64_MAX);
    /* Portable IEEE 754 math + canonical NaN + total-order sort */
    uint64_t neg_nan_bits = UINT64_C(0xFFF8000000000042);
    double neg_nan = 0.0;
    memcpy(&neg_nan, &neg_nan_bits, sizeof(neg_nan));
    assert(f64_bits(prpl_canon_nan(neg_nan)) == UINT64_C(0x7FF8000000000000));
    double arr[5] = {3.0, 0.0, -0.0, neg_nan, -2.0};
    prpl_sort_f64(arr, 5u);
    assert(arr[0] == -2.0);
    assert(f64_bits(arr[1]) == UINT64_C(0x8000000000000000)); /* -0.0 before +0.0 */
    assert(f64_bits(arr[2]) == UINT64_C(0x0000000000000000)); /* +0.0 */
    assert(arr[3] == 3.0);
    assert(f64_bits(arr[4]) == UINT64_C(0x7FF8000000000000));
    assert(prpl_sqrt_f64(9.0) == 3.0);
    assert(f64_bits(prpl_sqrt_f64(-0.0)) == UINT64_C(0x8000000000000000));
    assert(f64_bits(prpl_sqrt_f64(-1.0)) == UINT64_C(0x7FF8000000000000));
    assert(f64_bits(prpl_sqrt_f64(neg_nan)) == UINT64_C(0x7FF8000000000000));
    assert(prpl_pow_f64(2.0, 10.0) == 1024.0);
    assert(prpl_pow_f64(2.0, -3.0) == 0.125);
    assert(prpl_pow_f64(-2.0, 3.0) == -8.0);
    assert(prpl_pow_f64(-1.0, INFINITY) == 1.0);
    assert(prpl_pow_f64(1.0, NAN) == 1.0);
    assert(prpl_pow_f64(NAN, 0.0) == 1.0);
    assert(f64_bits(prpl_pow_f64(-2.0, 0.5)) == UINT64_C(0x7FF8000000000000));
    assert(prpl_pow_f64(0.0, -2.0) == INFINITY);
    assert(prpl_pow_f64(-0.0, -3.0) == -INFINITY);
    assert(f64_bits(prpl_pow_f64(-0.0, 3.0)) == UINT64_C(0x8000000000000000));
    assert(prpl_pow_f64(INFINITY, 2.0) == INFINITY);
    assert(prpl_pow_f64(-INFINITY, 3.0) == -INFINITY);
    assert(prpl_pow_f64(2.0, INFINITY) == INFINITY);
    assert(prpl_pow_f64(0.5, INFINITY) == 0.0);
    assert(prpl_pow_f64(2.0, -INFINITY) == 0.0);
    assert(prpl_pow_f64(0.5, -INFINITY) == INFINITY);
    assert(fabs(prpl_pow_f64(9.0, 0.5) - 3.0) < 1e-12);
    uint32_t depth = 0u;
    assert(prpl_stack_enter(&depth, 2u));
    assert(prpl_stack_enter(&depth, 2u));
    assert(!prpl_stack_enter(&depth, 2u));
    prpl_stack_leave(&depth);
    assert(depth == 1u);
    prpl_stack_leave(&depth);
    prpl_stack_leave(&depth);
    assert(depth == 0u);
}

static void test_tree_wipe_adoption_and_pool(void) {
    prpl_owner_table_reset();
    uint16_t auth_pkg =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    uint16_t app_pkg =
        prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);

    prpl_tree_region_t secret_reg;
    prpl_tree_init(&secret_reg, auth_pkg);
    assert(prpl_tree_alloc(&secret_reg, PRPL_TREE_PAGE_SIZE + 1u) == NULL);
    assert(prpl_tree_alloc(&secret_reg, 0u) != NULL);
    uint8_t *secret = (uint8_t *)prpl_tree_alloc(&secret_reg, 64u);
    assert(secret != NULL);
    memset(secret, 0x5Au, 64u);
    assert(prpl_owner_get(auth_pkg)->allocated_bytes == 80u);
    prpl_tree_reset(&secret_reg);
    /* Verify volatile zero-wipe actually cleared bytes in RAM (Task 8.4) */
    for (size_t i = 0; i < 64u; ++i)
        assert(secret[i] == 0u);
    assert(prpl_owner_get(auth_pkg)->allocated_bytes == 0u);
    prpl_tree_free(&secret_reg);

    /* O(1) page adoption across multi-page child */
    prpl_tree_region_t parent, child;
    prpl_tree_init(&parent, app_pkg);
    prpl_tree_init(&child, app_pkg);
    char *msg = (char *)prpl_tree_alloc(&child, 32u);
    strcpy(msg, "adopted");
    assert(prpl_tree_alloc(&child, 65536u) != NULL); /* forces 2nd page */
    assert(child.page_count == 2u);
    prpl_tree_adopt(&parent, &child);
    assert(child.page_count == 0u && child.head == NULL && child.tail == NULL);
    assert(parent.page_count == 2u);
    assert(strcmp(msg, "adopted") == 0);
    prpl_tree_free(&parent);

    /* std/pool fixed slots + @pin manual memory */
    prpl_pool_t pool;
    assert(!prpl_pool_init(&pool, 0u, 2u));
    assert(prpl_pool_init(&pool, 32u, 2u));
    void *a = prpl_pool_acquire(&pool);
    void *b = prpl_pool_acquire(&pool);
    assert(a != NULL && b != NULL && prpl_pool_acquire(&pool) == NULL);
    assert(prpl_pool_pin(&pool, a, true));
    assert(prpl_pool_is_pinned(&pool, a));
    assert(!prpl_pool_release(&pool, a)); /* @pin blocks release */
    assert(prpl_pool_pin(&pool, a, false));
    assert(!prpl_pool_is_pinned(&pool, a));
    assert(prpl_pool_release(&pool, a));
    assert(prpl_pool_acquire(&pool) == a);
    prpl_pool_destroy(&pool);
}

static void test_slab_simd_clock_spill_and_compaction(void) {
    /* Segregated size classes (Task 8.3) */
    assert(prpl_slab_size_class(1u) == 0u && prpl_slab_class_bytes(0u) == 16u);
    assert(prpl_slab_size_class(17u) == 1u && prpl_slab_class_bytes(1u) == 32u);
    assert(prpl_slab_size_class(40u) == 2u && prpl_slab_class_bytes(2u) == 64u);
    assert(prpl_slab_size_class(100u) == 3u && prpl_slab_class_bytes(3u) == 128u);
    assert(prpl_slab_size_class(200u) == 4u && prpl_slab_class_bytes(4u) == 256u);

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
    snprintf(spill_path, sizeof(spill_path), "prpl_c11_spill_%d.bin", (int)getpid());
    prpl_slab_t slab;
    /* Over-RAM test: 512-byte RAM budget holding 2x256B slots, allocate 6 regions -> 4x over RAM */
    assert(prpl_slab_init(&slab, 512u, spill_path));
    uint8_t blk_sec[200];
    memset(blk_sec, 0xA1, sizeof(blk_sec));
    int s_sec = prpl_slab_alloc(&slab, secret_pkg, 1u, blk_sec, sizeof(blk_sec), false);
    assert(s_sec >= 0);
    prpl_slab_pause_region(&slab, 1u);

    int cold_slots[4];
    for (int r = 0; r < 4; ++r) {
        uint8_t payload[200];
        memset(payload, (uint8_t)(0x20 + r), sizeof(payload));
        cold_slots[r] =
            prpl_slab_alloc(&slab, spillable, (uint32_t)(r + 2), payload, sizeof(payload), false);
        assert(cold_slots[r] >= 0);
        prpl_slab_pause_region(&slab, (uint32_t)(r + 2));
    }
    assert(slab.spill_events >= 3u);
    /* NO_SPILL region 1 must NEVER have been spilled */
    assert((slab.ctrl[s_sec] & 0xC0u) == PRPL_SLOT_LIVE);

    /* Reload every spilled region and verify 100% byte-identical output parity */
    for (int r = 0; r < 4; ++r) {
        uint8_t got[200] = {0};
        assert(prpl_slab_read(&slab, cold_slots[r], got, sizeof(got)));
        for (size_t k = 0; k < sizeof(got); ++k)
            assert(got[k] == (uint8_t)(0x20 + r));
        prpl_slab_pause_region(&slab, (uint32_t)(r + 2));
    }
    assert(slab.reload_events >= 3u);

    /* Fragment slab by freeing region 1 & 2, then run incremental compaction */
    prpl_slab_free_region(&slab, 1u);
    assert(slab.data[s_sec][0] == 0u); /* NO_SPILL volatile wipe */
    prpl_slab_free_region(&slab, 2u);
    size_t moved = prpl_slab_compact_step(&slab, 4u);
    assert(moved >= 1u && slab.compact_moves >= 1u);

    /* Verify p99 and p99.9 pause budgets (< 10 ms even on busy CI) */
    uint64_t p99 = prpl_slab_pause_percentile_ns(&slab, 990u);
    uint64_t p999 = prpl_slab_pause_percentile_ns(&slab, 999u);
    assert(p99 <= p999 && p999 < UINT64_C(10000000));

    prpl_slab_destroy(&slab);
    unlink(spill_path);
}

static void test_mem_limit_ring_1m_and_mvcc_board(void) {
    prpl_mem_limit_t lim = {128u, 0u, true};
    assert(prpl_mem_limit_charge_checked(&lim, 64u, true) == PRPL_MEM_OK);
    assert(prpl_mem_limit_charge_checked(&lim, 65u, true) == PRPL_MEM_ERR_FULL);
    assert(prpl_mem_limit_charge_checked(&lim, 65u, false) == PRPL_MEM_FAULT_F008);
    assert(lim.used_bytes == 64u);
    prpl_mem_limit_release(&lim, 32u);
    assert(lim.used_bytes == 32u);
    prpl_mem_limit_release(&lim, 100u);
    assert(lim.used_bytes == 0u);

    /* 1,000,000 pushes into a 4-slot Ring<int> with flat memory (Task 8.6) */
    prpl_ring_i64_t r;
    assert(!prpl_ring_init(&r, 0u));
    assert(prpl_ring_init(&r, 4u));
    for (int64_t i = 0; i < 1000000; ++i) {
        prpl_ring_push(&r, i);
    }
    assert(r.len == 4u);
    int64_t peek = 0;
    assert(prpl_ring_get(&r, 3u, &peek) && peek == 999999);
    assert(!prpl_ring_get(&r, 4u, &peek));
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
    assert(!prpl_board_get_at(&b, v2, "missing", &got2));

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
    assert(f64_bits(s1) == f64_bits(s4) && f64_bits(s1) == f64_bits(s16) &&
           f64_bits(s1) == f64_bits(spin));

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

#if defined(__has_feature)
#if __has_feature(thread_sanitizer)
#define PRPL_UNDER_TSAN 1
#endif
#if __has_feature(address_sanitizer) || __has_feature(memory_sanitizer) ||                         \
    __has_feature(thread_sanitizer)
#define PRPL_UNDER_SANITIZER 1
#endif
#endif
#if defined(__SANITIZE_THREAD__)
#define PRPL_UNDER_TSAN 1
#define PRPL_UNDER_SANITIZER 1
#endif
#if defined(__SANITIZE_ADDRESS__)
#define PRPL_UNDER_SANITIZER 1
#endif

static void test_linux_landlock_and_seccomp_sandbox(void) {
#if defined(__linux__) && !defined(PRPL_UNDER_TSAN)
    if (getenv(PRPL_ENV_SKIP_SANDBOX_TEST) != NULL) {
        return;
    }
    pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        prpl_sandbox_caps_t caps = {false, false, false};
        if (prpl_sandbox_apply_linux(caps) != 0) {
            _exit(2);
        }
        /* 1. Unauthorized socket blocked by seccomp-bpf (EPERM) */
        errno = 0;
        int sfd = socket(AF_INET, SOCK_STREAM, 0);
        if (sfd >= 0 || errno != EPERM) {
            _exit(3);
        }
        /* 2. Unauthorized execve blocked by seccomp-bpf (EPERM) */
        errno = 0;
        char *const argv[] = {"/bin/true", NULL};
        char *const envp[] = {NULL};
        if (execve("/bin/true", argv, envp) == 0 || errno != EPERM) {
            _exit(4);
        }
        /* 3. Unauthorized filesystem write blocked by Landlock LSM (EACCES/EPERM) */
        errno = 0;
        int wfd = open("prpl_sandbox_forbidden.tmp", O_WRONLY | O_CREAT, 0600);
        if (wfd >= 0 || (errno != EACCES && errno != EPERM)) {
            if (wfd >= 0) {
                close(wfd);
                unlink("prpl_sandbox_forbidden.tmp");
            }
            _exit(5);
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

    /* 2. Compile-time span interning + saturation non-blocking + drop counter */
    prpl_otel_ring_t ring;
    prpl_otel_init(&ring, PRPL_OTEL_STREAM);
    uint32_t sid_main = prpl_otel_intern_span(&ring, "main");
    uint32_t sid_dup = prpl_otel_intern_span(&ring, "main");
    uint32_t sid_work = prpl_otel_intern_span(&ring, "work");
    assert(sid_main == 1u && sid_dup == 1u && sid_work == 2u);
    assert(strcmp(prpl_otel_span_name(&ring, sid_main), "main") == 0);
    assert(strcmp(prpl_otel_span_name(&ring, sid_work), "work") == 0);

    for (uint32_t i = 0; i < 400u; ++i) {
        uint64_t s = prpl_otel_now_ticks();
        prpl_otel_emit_fast(&ring, sid_work, s, s + 5u);
    }
    assert(atomic_load(&ring.dropped_spans) == (400u - PRPL_OTEL_RING_CAP));

    /* 3. Zero-allocation binary OTLP batch encoding + file export */
    size_t got = prpl_otel_flush_batch(&ring, batch, 16u);
    assert(got == 16u);
    uint8_t wire[512];
    size_t nbytes = prpl_otel_encode_otlp_batch(batch, got, wire, sizeof(wire));
    assert(nbytes == 8u + (16u * 20u));
    assert(wire[0] == 'O' && wire[1] == 'T' && wire[2] == 'L' && wire[3] == 'P');

    char otlp_path[128];
    snprintf(otlp_path, sizeof(otlp_path), "prpl_otel_%d.bin", (int)getpid());
    size_t flushed = prpl_otel_flush_file(&ring, otlp_path);
    assert(flushed == (PRPL_OTEL_RING_CAP - 16u));
    unlink(otlp_path);

    /* 4. Mode OFF vs STREAM hot-path microbenchmark: < 40 ns/span under -O2 */
    const uint32_t iters = 100000u;
    uint64_t t_off0 = now_ns();
    for (uint32_t i = 0; i < iters; ++i) {
        prpl_otel_emit_fast(&off_ring, sid_main, 0u, 0u);
    }
    uint64_t dt_off = now_ns() - t_off0;
    uint64_t t0 = now_ns();
    for (uint32_t i = 0; i < iters; ++i) {
        uint64_t s = prpl_otel_now_ticks();
        prpl_otel_emit_fast(&ring, sid_main, s, s + 1u);
    }
    uint64_t dt = now_ns() - t0;
    double ns_off = (double)dt_off / (double)iters;
    double ns_per_span = (double)dt / (double)iters;
    printf("otel off-path: %.2f ns/span, hot-path: %.2f ns/span\n", ns_off, ns_per_span);
#if defined(__OPTIMIZE__) && !defined(PRPL_UNDER_SANITIZER)
    if (getenv(PRPL_ENV_SKIP_TIMING_ASSERT) == NULL) {
        assert(ns_off < 5.0);
        assert(ns_per_span < 40.0);
    }
#endif
}

static double cap_identity_round(size_t r, void *ctx) {
    (void)ctx;
    return (double)(r + 1u);
}

static const prpl_board_write_t eq_ws[2] = {{2u, "z", 11}, {2u, "z", 22}};

static void test_owner_capacity_and_math(void) {
    prpl_owner_table_reset();
    for (uint16_t i = 0; i < PRPL_MAX_OWNERS; ++i) {
        assert(prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED) ==
               i);
    }
    assert(prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED) ==
           UINT16_MAX);
    assert(prpl_owner_get(PRPL_MAX_OWNERS - 1u) != NULL);
    assert(prpl_owner_get(PRPL_MAX_OWNERS) == NULL);
    assert(prpl_total_cmp_f64(2.5, 2.5) == 0);
    assert(prpl_pow_f64(-0.0, 2.0) == 0.0 && f64_bits(prpl_pow_f64(-0.0, 2.0)) == 0u);
    assert(prpl_pow_f64(-INFINITY, -3.0) == 0.0 &&
           f64_bits(prpl_pow_f64(-INFINITY, -3.0)) == UINT64_C(0x8000000000000000));
    assert(prpl_pow_f64(INFINITY, -2.0) == 0.0);
    assert(prpl_pow_f64(2.0, 0.0) == 1.0);
    assert(prpl_pow_f64(2.0, 1.0) == 2.0);
    assert(prpl_pow_f64(1.0, INFINITY) == 1.0);
    assert(prpl_pow_f64(0.0, 2.0) == 0.0);
    double single_val[1] = {4.0};
    prpl_sort_f64(single_val, 1u);
    assert(single_val[0] == 4.0);
}

static void test_exact_tree_and_pool_capacity(void) {
    prpl_owner_table_reset();
    uint16_t sec = prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    prpl_tree_region_t exact_reg;
    prpl_tree_init(&exact_reg, sec);
    assert(prpl_tree_alloc(&exact_reg, PRPL_TREE_PAGE_SIZE - 16u) != NULL);
    assert(prpl_tree_alloc(&exact_reg, 16u) != NULL);
    assert(exact_reg.page_count == 1u);
    assert(prpl_tree_alloc(&exact_reg, 16u) != NULL);
    assert(exact_reg.page_count == 2u);
    prpl_tree_free(&exact_reg);

    prpl_pool_t p2;
    assert(!prpl_pool_init(&p2, SIZE_MAX, 2u));
    assert(prpl_pool_init(&p2, 24u, 3u));
    void *s0 = prpl_pool_acquire(&p2);
    void *s1 = prpl_pool_acquire(&p2);
    void *s2 = prpl_pool_acquire(&p2);
    assert(s0 && s1 && s2 && p2.slot_size >= 24u && (p2.slot_size % 16u) == 0u &&
           s1 == (void *)((uint8_t *)s0 + p2.slot_size));
    assert(prpl_pool_release(&p2, s1));
    assert(!prpl_pool_release(&p2, s1));
    assert(prpl_pool_acquire(&p2) == s1);
    prpl_pool_destroy(&p2);
}

static void test_slab_class_capacity_and_compaction(void) {
    prpl_owner_table_reset();
    uint16_t sec = prpl_owner_register(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID, PRPL_ISOLATION_ARENA);
    assert(prpl_slab_size_class(16u) == 0u);
    assert(prpl_slab_size_class(32u) == 1u);
    assert(prpl_slab_size_class(64u) == 2u);
    assert(prpl_slab_size_class(128u) == 3u);
    assert(prpl_slab_size_class(256u) == 4u);
    assert(prpl_slab_class_bytes(5u) == 256u);
    assert(prpl_select_backend(256u, true) == PRPL_BACKEND_SLAB);
    assert(prpl_select_backend(257u, true) == PRPL_BACKEND_TREE);

    prpl_slab_t cs;
    assert(prpl_slab_init(&cs, 4096u, NULL));
    assert(prpl_slab_pause_percentile_ns(&cs, 500u) == 0u);
    assert(prpl_slab_alloc(&cs, sec, 1u, "x", 257u, false) == -1);
    uint8_t full256[256];
    memset(full256, 0x77, sizeof(full256));
    int full_slot = prpl_slab_alloc(&cs, sec, 99u, full256, 256u, false);
    assert(full_slot == 0);
    uint8_t read256[256] = {0};
    assert(prpl_slab_read(&cs, full_slot, read256, 256u) && read256[255] == 0x77u);
    prpl_slab_free_region(&cs, 99u);
    assert(cs.live_ram_bytes == 0u);

    uint8_t b1[16], b2[16], b3[16];
    memset(b1, 0x11, 16u);
    memset(b2, 0x22, 16u);
    memset(b3, 0x33, 16u);
    int c0 = prpl_slab_alloc(&cs, sec, 10u, b1, 16u, false);
    int c1 = prpl_slab_alloc(&cs, sec, 11u, b2, 16u, false);
    int c2 = prpl_slab_alloc(&cs, sec, 12u, b3, 16u, false);
    assert(c0 == 0 && c1 == 1 && c2 == 2);
    assert(!prpl_slab_read(&cs, -1, b1, 16u));
    assert(!prpl_slab_read(&cs, (int)PRPL_SLAB_MAX_SLOTS, b1, 16u));
    assert(!prpl_slab_read(&cs, c0, b1, 257u));
    /* Free middle slot 1 (leaving slot 0 LIVE and slot 2 LIVE), then compact! */
    prpl_slab_free_region(&cs, 11u);
    assert(!prpl_slab_read(&cs, c1, b1, 16u));
    assert(prpl_slab_compact_step(&cs, 0u) == 0u);
    size_t prev_samples = cs.pause_sample_count;
    assert(prpl_slab_compact_step(&cs, 2u) == 1u);
    assert(cs.pause_sample_count == prev_samples + 1u && cs.max_pause_ns < 60000000000ULL);
    assert((cs.ctrl[2] & 0xC0u) == PRPL_SLOT_EMPTY && cs.data[2][0] == 0u);
    uint8_t check_moved[16] = {0};
    assert(prpl_slab_read(&cs, c2, check_moved, 16u) && check_moved[0] == 0x33u);
    cs.pause_samples_ns[1] = UINT64_MAX;
    prpl_slab_free_region(&cs, 10u);
    assert(prpl_slab_compact_step(&cs, 1u) == 1u && cs.pause_samples_ns[1] < 60000000000ULL);
    /* Next compact moves nothing and does not record a pause sample */
    assert(prpl_slab_compact_step(&cs, 2u) == 0u);
    assert(cs.pause_sample_count == prev_samples + 2u);

    /* Fill all 128 slots and verify 129th returns -1 */
    prpl_slab_t full_slab;
    assert(prpl_slab_init(&full_slab, PRPL_SLAB_MAX_SLOTS * 16u, NULL));
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        int si = prpl_slab_alloc(&full_slab, sec, 500u, b1, 16u, false);
        assert(si == (int)i);
    }
    assert(prpl_slab_alloc(&full_slab, sec, 500u, b1, 16u, false) == -1);
    assert(prpl_slab_read(&full_slab, (int)(PRPL_SLAB_MAX_SLOTS - 1u), check_moved, 16u));
    prpl_slab_free_region(&full_slab, 500u);
    assert(full_slab.live_ram_bytes == 0u);
    prpl_slab_destroy(&full_slab);

    /* Synthetic pause samples for exact percentile verification */
    cs.pause_sample_count = 5u;
    cs.pause_samples_ns[0] = 500u;
    cs.pause_samples_ns[1] = 100u;
    cs.pause_samples_ns[2] = 400u;
    cs.pause_samples_ns[3] = 200u;
    cs.pause_samples_ns[4] = 300u;
    assert(prpl_slab_pause_percentile_ns(&cs, 500u) == 300u);
    assert(prpl_slab_pause_percentile_ns(&cs, 1000u) == 500u);
    assert(prpl_slab_pause_percentile_ns(&cs, 999u) == 400u);
    prpl_slab_free_region(&cs, 10u);
    prpl_slab_free_region(&cs, 12u);
    assert(cs.live_ram_bytes == 0u);
    prpl_slab_destroy(&cs);
}

static void test_memory_cap_and_ring_wrap(void) {
    prpl_mem_limit_t exact_lim = {100u, 0u, false};
    assert(prpl_mem_limit_charge(&exact_lim, 100u));
    assert(!prpl_mem_limit_charge(&exact_lim, 1u));
    prpl_mem_limit_release(&exact_lim, 100u);
    assert(exact_lim.used_bytes == 0u);

    prpl_ring_i64_t r;
    assert(prpl_ring_init(&r, 3u));
    prpl_ring_push(&r, 10);
    prpl_ring_push(&r, 20);
    int64_t v = 0;
    assert(prpl_ring_pop(&r, &v) && v == 10);
    prpl_ring_push(&r, 30);
    prpl_ring_push(&r, 40);
    assert(prpl_ring_get(&r, 0u, &v) && v == 20);
    assert(prpl_ring_get(&r, 1u, &v) && v == 30);
    assert(prpl_ring_get(&r, 2u, &v) && v == 40);
    assert(prpl_ring_pop(&r, &v) && v == 20);
    assert(prpl_ring_pop(&r, &v) && v == 30);
    assert(prpl_ring_pop(&r, &v) && v == 40);
    assert(!prpl_ring_pop(&r, &v));
    prpl_ring_destroy(&r);
}

static void test_board_commit_boundaries(void) {
    prpl_board_t b;
    prpl_board_init(&b);
    for (uint64_t i = 0; i < PRPL_BOARD_MAX_VERSIONS + 2u; ++i) {
        (void)prpl_board_put(&b, "cnt", (int64_t)i);
    }
    assert(b.version == PRPL_BOARD_MAX_VERSIONS + 2u);
    int64_t bv = 0;
    assert(prpl_board_get_at(&b, 999u, "cnt", &bv) &&
           bv == (int64_t)(PRPL_BOARD_MAX_VERSIONS + 1u));
    prpl_board_t board2;
    prpl_board_init(&board2);
    assert(prpl_board_commit_cap(&board2, NULL, 0u) == 1u);
    assert(prpl_board_commit_cap(&board2, eq_ws, 2u) == 2u);
    assert(prpl_board_get_at(&board2, 2u, "z", &bv) && (bv == 11 || bv == 22));
}

static void test_scheduler_sums(void) {
    double small_out[5] = {0};
    assert(prpl_cap_parallel_map(0u, 4u, PRPL_SCHED_WORK_STEALING, cap_identity_round, NULL,
                                 small_out));
    assert(prpl_cap_parallel_map(3u, 0u, PRPL_SCHED_WORK_STEALING, cap_identity_round, NULL,
                                 small_out));
    assert(small_out[0] == 1.0 && small_out[1] == 2.0 && small_out[2] == 3.0);
    memset(small_out, 0, sizeof(small_out));
    assert(prpl_cap_parallel_map(3u, 8u, PRPL_SCHED_PINNED, cap_identity_round, NULL, small_out));
    assert(small_out[0] == 1.0 && small_out[1] == 2.0 && small_out[2] == 3.0);
    memset(small_out, 0, sizeof(small_out));
    assert(prpl_cap_parallel_map(4u, 2u, PRPL_SCHED_WORK_STEALING, cap_identity_round, NULL,
                                 small_out));
    assert(small_out[0] == 1.0 && small_out[1] == 2.0 && small_out[2] == 3.0 &&
           small_out[3] == 4.0);
    assert(prpl_tree_sum_f64(small_out, 0u) == 0.0);
    assert(prpl_tree_sum_f64(small_out, 1u) == 1.0);
    assert(prpl_tree_sum_f64(small_out, 3u) == 6.0);
    double *big = (double *)calloc(4097u, sizeof(double));
    assert(big != NULL);
    for (size_t i = 0; i < 4096u; ++i) {
        big[i] = 1.0;
    }
    big[4096] = 7.0;
    assert(prpl_tree_sum_f64(big, 4096u) == 4096.0);
    assert(prpl_tree_sum_f64(big, 4097u) == 4103.0);
    free(big);
}

static void test_otel_encoding_and_intern_capacity(void) {
    prpl_otel_ring_t oring;
    prpl_otel_init(&oring, PRPL_OTEL_FILE);
    static const char *names[PRPL_OTEL_MAX_INTERNED];
    char name_buf[PRPL_OTEL_MAX_INTERNED][8];
    for (uint32_t i = 0; i < PRPL_OTEL_MAX_INTERNED; ++i) {
        snprintf(name_buf[i], sizeof(name_buf[i]), "s%u", i);
        names[i] = name_buf[i];
        assert(prpl_otel_intern_span(&oring, names[i]) == i + 1u);
    }
    assert(prpl_otel_intern_span(&oring, "overflow") == 0u);
    assert(strcmp(prpl_otel_span_name(&oring, 0u), "") == 0);
    assert(strcmp(prpl_otel_span_name(&oring, PRPL_OTEL_MAX_INTERNED + 1u), "") == 0);

    prpl_otel_span_rec_t recs[2] = {{0x11223344u, UINT64_C(0x0102030405060708), UINT64_C(99)},
                                    {0x55667788u, UINT64_C(10), UINT64_C(20)}};
    uint8_t tiny[7] = {0};
    assert(prpl_otel_encode_otlp_batch(recs, 2u, tiny, sizeof(tiny)) == 0u);
    uint8_t hdr_only[8] = {0};
    assert(prpl_otel_encode_otlp_batch(recs, 2u, hdr_only, sizeof(hdr_only)) == 8u);
    assert(hdr_only[4] == 0u);
    uint8_t one_slot[28] = {0};
    assert(prpl_otel_encode_otlp_batch(recs, 2u, one_slot, sizeof(one_slot)) == 28u);
    assert(one_slot[4] == 1u && one_slot[8] == 0x44u && one_slot[9] == 0x33u &&
           one_slot[12] == 0x08u && one_slot[20] == 99u);
    uint8_t two_slots[48] = {0};
    assert(prpl_otel_encode_otlp_batch(recs, 2u, two_slots, sizeof(two_slots)) == 48u);
    assert(two_slots[4] == 2u && two_slots[28] == 0x88u && two_slots[32] == 10u &&
           two_slots[40] == 20u);
    /* Exact sub-slot capacity boundary (27 - 8)/20 == 0 vs (27 + 8)/20 == 1 */
    uint8_t sub_slot[27] = {0};
    assert(prpl_otel_encode_otlp_batch(recs, 2u, sub_slot, sizeof(sub_slot)) == 8u);
    /* Intern lookup on non-first entry kills ++i -> --i */
    assert(prpl_otel_intern_span(&oring, names[3]) == 4u);

    prpl_otel_emit_fast(&oring, 1u, 10u, 20u);
    assert(prpl_otel_flush_file(&oring, "/nonexistent_prpl_dir_xyz/out.bin") == 0u);
    char valid_otlp[128];
    snprintf(valid_otlp, sizeof(valid_otlp), "prpl_otel_check_%d.bin", (int)getpid());
    prpl_otel_emit_fast(&oring, 1u, 10u, 20u);
    assert(prpl_otel_flush_file(&oring, valid_otlp) == 1u);
    FILE *fp = fopen(valid_otlp, "rb");
    assert(fp != NULL);
    uint8_t file_hdr[28] = {0};
    assert(fread(file_hdr, 1u, sizeof(file_hdr), fp) == 28u);
    fclose(fp);
    unlink(valid_otlp);
    assert(file_hdr[0] == 'O' && file_hdr[4] == 1u && file_hdr[8] == 1u);
}

static void test_pinned_slab_and_pause_wrap(void) {
    /* Pinned slab slot must never spill or compact, and freeing a spilled region keeps RAM exact */
    prpl_slab_t ps;
    assert(!prpl_slab_init(&ps, 512u, "/nonexistent_prpl_dir_xyz/spill.bin"));
    char pin_spill[128];
    snprintf(pin_spill, sizeof(pin_spill), "prpl_pin_spill_%d.bin", (int)getpid());
    assert(prpl_slab_init(&ps, 512u, pin_spill));
    prpl_owner_table_reset();
    uint16_t sp_pkg =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    uint8_t big200[200];
    memset(big200, 0x55, sizeof(big200));
    int p_slot = prpl_slab_alloc(&ps, sp_pkg, 1u, big200, sizeof(big200), true);
    int c_slot = prpl_slab_alloc(&ps, sp_pkg, 2u, big200, sizeof(big200), false);
    assert(p_slot == 0 && c_slot == 1);
    prpl_slab_pause_region(&ps, 1u);
    prpl_slab_pause_region(&ps, 2u);
    int h_slot = prpl_slab_alloc(&ps, sp_pkg, 3u, big200, sizeof(big200), false);
    assert(h_slot == 2 && ps.spill_events == 1u);
    assert((ps.ctrl[p_slot] & 0xC0u) == PRPL_SLOT_PINNED);
    assert((ps.ctrl[c_slot] & 0xC0u) == PRPL_SLOT_SPILLED);
    /* Freeing spilled region 2 must NOT underflow live_ram_bytes */
    size_t ram_before = ps.live_ram_bytes;
    prpl_slab_free_region(&ps, 2u);
    assert(ps.live_ram_bytes == ram_before);
    /* Pause sample wrap-around (> 128 samples) */
    for (size_t i = 0; i < PRPL_SLAB_PAUSE_SAMPLES + 4u; ++i) {
        ps.pause_samples_ns[i % PRPL_SLAB_PAUSE_SAMPLES] = (uint64_t)(i + 1u) * 10u;
    }
    ps.pause_sample_count = PRPL_SLAB_PAUSE_SAMPLES + 4u;
    assert(prpl_slab_pause_percentile_ns(&ps, 1000u) >= 1280u);
    assert(prpl_slab_pause_percentile_ns(&ps, 500u) >= 600u);
    prpl_slab_destroy(&ps);
    unlink(pin_spill);
}

static void test_board_key_capacity(void) {
    /* Fill all PRPL_BOARD_MAX_KEYS (16), test key-length boundary, overflow key, and max ver */
    prpl_board_t full_b;
    prpl_board_init(&full_b);
    const char *k31 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const char *k32 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    (void)prpl_board_put(&full_b, k32, 77);
    (void)prpl_board_put(&full_b, k31, 88);
    int64_t last_val = 0;
    assert(!prpl_board_get_at(&full_b, full_b.version, k32, &last_val));
    assert(prpl_board_get_at(&full_b, full_b.version, k31, &last_val) && last_val == 88);
    prpl_board_init(&full_b);
    for (size_t i = 0; i < PRPL_BOARD_MAX_KEYS; ++i) {
        char kbuf[16];
        snprintf(kbuf, sizeof(kbuf), "k%zu", i);
        (void)prpl_board_put(&full_b, kbuf, (int64_t)(i * 10u));
    }
    (void)prpl_board_put(&full_b, "k_overflow_17", 999);
    assert(prpl_board_get_at(&full_b, full_b.version, "k15", &last_val) && last_val == 150);
    assert(!prpl_board_get_at(&full_b, full_b.version, "k_overflow_17", &last_val));
    assert(prpl_board_get_at(&full_b, full_b.version - 2u, "k15", &last_val) == false);
    while (full_b.version + 1u < PRPL_BOARD_MAX_VERSIONS) {
        (void)prpl_board_put(&full_b, "k0", 1);
    }
    assert(prpl_board_commit_cap(&full_b, eq_ws, 2u) == PRPL_BOARD_MAX_VERSIONS);
}

static void test_power_and_owner_overflow(void) {
    prpl_owner_table_reset();
    uint16_t sp_pkg =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    /* Exact IEEE 754 pow edge cases & owner table max-bound write guard */
    assert(prpl_pow_f64(-0.0, -2.0) == INFINITY);
    assert(prpl_pow_f64(-INFINITY, 2.0) == INFINITY);
    assert(prpl_pow_f64(-INFINITY, -2.0) == 0.0 && f64_bits(prpl_pow_f64(-INFINITY, -2.0)) == 0u);
    assert(prpl_pow_f64(0.5, 2.0) == 0.25);
    assert(prpl_pow_f64(-2.0, 2.0) == 4.0);
    assert(prpl_pow_f64(-2.0, 1048576.0) == INFINITY);
    assert(prpl_pow_f64(1.000001, 1048577.0) > 2.0);
    assert(prpl_pow_f64(2.0, 9007199254740992.0) == INFINITY);
    assert(prpl_pow_f64(0.5, -1.0) == 2.0);
    assert(prpl_pow_f64(-0.0, -1.0) == -INFINITY);
    assert(prpl_pow_f64(-0.0, 1.0) == 0.0 &&
           f64_bits(prpl_pow_f64(-0.0, 1.0)) == UINT64_C(0x8000000000000000));
    prpl_owner_add_bytes(sp_pkg, UINT64_MAX - prpl_owner_get(sp_pkg)->allocated_bytes);
    assert(prpl_owner_get(sp_pkg)->allocated_bytes == UINT64_MAX);
    prpl_owner_table_reset();
    for (uint16_t i = 0; i < PRPL_MAX_OWNERS; ++i) {
        (void)prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    }
    prpl_owner_add_bytes(PRPL_MAX_OWNERS, 1u);
}

static void test_memory_and_probe_bounds(void) {
    /* Non-zero-storage mem.limit returns ERR_FULL even without handler */
    prpl_mem_limit_t non_zs = {32u, 0u, false};
    assert(prpl_mem_limit_charge_checked(&non_zs, 64u, false) == PRPL_MEM_ERR_FULL);
    assert(prpl_mem_limit_charge_checked(NULL, 1u, true) == PRPL_MEM_FAULT_F008);

    /* Slab probe bit 0 and bit 15 exact boundaries + selective region pause */
    uint8_t edge_ctrl[16];
    memset(edge_ctrl, PRPL_SLOT_LIVE, sizeof(edge_ctrl));
    edge_ctrl[0] = PRPL_SLOT_EMPTY;
    edge_ctrl[15] = PRPL_SLOT_EMPTY;
    assert(prpl_slab_probe_scalar(edge_ctrl, PRPL_SLOT_EMPTY) == 0x8001u);
    assert(prpl_slab_probe_simd(edge_ctrl, PRPL_SLOT_EMPTY) == 0x8001u);
}

static void test_otel_json_and_flush(void) {
    /* OTel JSONL rich span encoding & file flush edge cases */
    prpl_otel_rich_span_t rspan = {
        .trace_hi = UINT64_C(0x1122334455667788),
        .trace_lo = UINT64_C(0x99aabbccddeeff00),
        .span_id = UINT64_C(0x1234),
        .parent_span_id = UINT64_C(0x5678),
        .name = "scan_chunk",
        .node_id = "coord-1",
        .transport = "tcp",
        .start_unix_ns = 1000u,
        .end_unix_ns = 2500u,
        .start_mono_ns = 500u,
        .end_mono_ns = 900u,
        .bytes_in = 262144,
        .matches = 19,
        .rss_bytes = 900000,
        .rss_peak_bytes = 1000000,
        .arena_resets = 4u,
    };
    char jbuf[1024];
    assert(prpl_otel_encode_otlp_json_line(NULL, jbuf, sizeof(jbuf)) == 0u);
    assert(prpl_otel_encode_otlp_json_line(&rspan, NULL, sizeof(jbuf)) == 0u);
    assert(prpl_otel_encode_otlp_json_line(&rspan, jbuf, 127u) == 0u);
    assert(prpl_otel_encode_otlp_json_line(&rspan, jbuf, 128u) == 0u);
    size_t jlen = prpl_otel_encode_otlp_json_line(&rspan, jbuf, sizeof(jbuf));
    assert(jlen > 128u && strstr(jbuf, "\"duration_ns\":400") != NULL);
    assert(strstr(jbuf, "\"name\":\"scan_chunk\"") != NULL);
    assert(prpl_otel_encode_otlp_json_line(&rspan, jbuf, jlen) == 0u);

    prpl_otel_rich_span_t rev_span = rspan;
    rev_span.end_mono_ns = 100u; /* end < start -> duration_ns == 0 */
    rev_span.name = NULL;
    rev_span.node_id = NULL;
    rev_span.transport = NULL;
    size_t rlen = prpl_otel_encode_otlp_json_line(&rev_span, jbuf, sizeof(jbuf));
    assert(rlen > 0u && strstr(jbuf, "\"duration_ns\":0") != NULL);
    assert(strstr(jbuf, "\"name\":\"span\"") != NULL);

    prpl_otel_rich_span_t eq_span = rspan;
    eq_span.end_mono_ns = eq_span.start_mono_ns;
    assert(prpl_otel_encode_otlp_json_line(&eq_span, jbuf, sizeof(jbuf)) > 0u);
    assert(strstr(jbuf, "\"duration_ns\":0") != NULL);

    assert(!prpl_otel_flush_otlp_json_file(NULL, 1u, "prpl_otel_test.jsonl", false));
    assert(!prpl_otel_flush_otlp_json_file(&rspan, 0u, "prpl_otel_test.jsonl", false));
    assert(!prpl_otel_flush_otlp_json_file(&rspan, 1u, NULL, false));
    assert(!prpl_otel_flush_otlp_json_file(&rspan, 1u, "/nonexistent_dir_prpl/out.jsonl", false));

    prpl_otel_rich_span_t pair[2] = {rspan, rev_span};
    const char *jpath = "prpl_otel_test.jsonl";
    assert(prpl_otel_flush_otlp_json_file(pair, 2u, jpath, false));
    assert(prpl_otel_flush_otlp_json_file(&rspan, 1u, jpath, true));
    FILE *jf = fopen(jpath, "rb");
    assert(jf != NULL);
    char rbuf[4096];
    size_t got = fread(rbuf, 1u, sizeof(rbuf) - 1u, jf);
    fclose(jf);
    unlink(jpath);
    rbuf[got] = '\0';
    size_t nl_count = 0u;
    for (size_t i = 0; i < got; ++i) {
        if (rbuf[i] == '\n') {
            nl_count++;
        }
    }
    assert(nl_count == 3u && strstr(rbuf, "112233445566778899aabbccddeeff00") != NULL);
}

static void test_scheduler_worker_limits(void) {
    /* Scheduler worker clamping (>256, >rounds, ==0) & exact 4096-chunk boundary */
    double clamp_out[3] = {0.0, 0.0, 0.0};
    assert(prpl_cap_parallel_map(3u, 300u, PRPL_SCHED_WORK_STEALING, cap_identity_round, NULL,
                                 clamp_out));
    assert(clamp_out[0] == 1.0 && clamp_out[2] == 3.0);
    assert(prpl_cap_parallel_map(3u, 0u, PRPL_SCHED_PINNED, cap_identity_round, NULL, clamp_out));
    assert(clamp_out[1] == 2.0);
    double *chunk_arr = (double *)calloc(4097u, sizeof(double));
    assert(chunk_arr != NULL);
    for (size_t i = 0; i < 4097u; ++i) {
        chunk_arr[i] = 1.0;
    }
    assert(prpl_tree_sum_f64(chunk_arr, 4096u) == 4096.0);
    assert(prpl_tree_sum_f64(chunk_arr, 4097u) == 4097.0);
    free(chunk_arr);
}

static void test_slab_spill_and_destroy(void) {
    /* Slab destroy zero-wipe + spill fd close + unlink assertions */
    prpl_owner_table_reset();
    prpl_slab_t *ds = (prpl_slab_t *)calloc(1u, sizeof(prpl_slab_t));
    assert(ds != NULL);
    assert(prpl_slab_init(ds, 32u, "prpl_slab_destroy_test.spill"));
    uint16_t dpkg = prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW, PRPL_ISOLATION_SHARED);
    uint8_t payload_a[16];
    uint8_t payload_b[16];
    memset(payload_a, 0xAB, sizeof(payload_a));
    memset(payload_b, 0xCD, sizeof(payload_b));
    int dslot = prpl_slab_alloc(ds, dpkg, 1u, payload_a, sizeof(payload_a), false);
    assert(dslot >= 0);
    prpl_slab_pause_region(ds, 1u);
    int dslot2 = prpl_slab_alloc(ds, dpkg, 2u, payload_b, sizeof(payload_b), false);
    assert(dslot2 >= 0);
    int dslot3 = prpl_slab_alloc(ds, dpkg, 2u, payload_b, sizeof(payload_b), false);
    assert(dslot3 >= 0 && ds->spill_fd >= 0);
    prpl_slab_pause_region(ds, 2u);
    uint8_t read_back[16] = {0};
    assert(prpl_slab_read(ds, dslot, read_back, sizeof(read_back)));
    assert(memcmp(read_back, payload_a, sizeof(payload_a)) == 0 && ds->reload_events == 1u);
    assert(ds->max_pause_ns > 0u);
    /* Mixed region with one FORBID owner must NEVER be evicted */
    uint16_t forbid_pkg =
        prpl_owner_register(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID, PRPL_ISOLATION_SHARED);
    prpl_slab_t *ms = (prpl_slab_t *)calloc(1u, sizeof(prpl_slab_t));
    assert(ms != NULL && prpl_slab_init(ms, 32u, "prpl_mixed_forbid.spill"));
    int m0 = prpl_slab_alloc(ms, dpkg, 9u, payload_a, sizeof(payload_a), false);
    int m1 = prpl_slab_alloc(ms, forbid_pkg, 9u, payload_b, sizeof(payload_b), false);
    assert(m0 >= 0 && m1 >= 0);
    prpl_slab_pause_region(ms, 9u);
    assert(prpl_slab_alloc(ms, dpkg, 10u, payload_a, sizeof(payload_a), false) < 0);
    assert(ms->spill_events == 0u);
    assert((ms->ctrl[m0] & 0xC0u) == PRPL_SLOT_LIVE && (ms->ctrl[m1] & 0xC0u) == PRPL_SLOT_LIVE);
    prpl_slab_destroy(ms);
    free(ms);
    /* Multi-move compaction verifies lo++ advances cleanly across 2 moves */
    prpl_slab_t *comp = (prpl_slab_t *)calloc(1u, sizeof(prpl_slab_t));
    assert(comp != NULL && prpl_slab_init(comp, 1024u, NULL));
    int k0 = prpl_slab_alloc(comp, dpkg, 1u, payload_a, sizeof(payload_a), false);
    int k1 = prpl_slab_alloc(comp, dpkg, 1u, payload_a, sizeof(payload_a), false);
    int k2 = prpl_slab_alloc(comp, dpkg, 2u, payload_b, sizeof(payload_b), false);
    int k3 = prpl_slab_alloc(comp, dpkg, 2u, payload_b, sizeof(payload_b), false);
    assert(k0 == 0 && k1 == 1 && k2 == 2 && k3 == 3);
    prpl_slab_free_region(comp, 1u);
    assert(prpl_slab_compact_step(comp, 2u) == 2u);
    assert((comp->ctrl[0] & 0xC0u) == PRPL_SLOT_LIVE && (comp->ctrl[1] & 0xC0u) == PRPL_SLOT_LIVE);
    assert((comp->ctrl[2] & 0xC0u) == PRPL_SLOT_EMPTY &&
           (comp->ctrl[3] & 0xC0u) == PRPL_SLOT_EMPTY);
    prpl_slab_destroy(comp);
    free(comp);
    char saved_path[256];
    strncpy(saved_path, ds->spill_path, sizeof(saved_path) - 1u);
    saved_path[sizeof(saved_path) - 1u] = '\0';
    prpl_slab_destroy(ds);
    assert(ds->ctrl[dslot2] == PRPL_SLOT_EMPTY && ds->data[dslot2][0] == 0u);
    assert(ds->spill_fd == -1 && ds->spill_path[0] == '\0');
    assert(access(saved_path, F_OK) != 0);
    free(ds);
}

static void test_allocation_overflow(void) {
    /* Pool overflow & ring overflow bounds */
    prpl_pool_t bad_pool;
    assert(!prpl_pool_init(&bad_pool, 32u, (SIZE_MAX / 32u) + 1u));
    prpl_ring_i64_t bad_ring;
    assert(!prpl_ring_init(&bad_ring, (SIZE_MAX / sizeof(int64_t)) + 1u));
}

int main(void) {
    prpl_test_workspace workspace = prpl_test_enter();
    test_owner_math_and_stack_guard();
    test_tree_wipe_adoption_and_pool();
    test_slab_simd_clock_spill_and_compaction();
    test_mem_limit_ring_1m_and_mvcc_board();
    test_schedulers_tree_sum_and_defer_unwind();
    test_linux_landlock_and_seccomp_sandbox();
    test_hardware_speed_otel();
    test_owner_capacity_and_math();
    test_exact_tree_and_pool_capacity();
    test_slab_class_capacity_and_compaction();
    test_memory_cap_and_ring_wrap();
    test_board_commit_boundaries();
    test_scheduler_sums();
    test_otel_encoding_and_intern_capacity();
    test_pinned_slab_and_pause_wrap();
    test_board_key_capacity();
    test_power_and_owner_overflow();
    test_memory_and_probe_bounds();
    test_otel_json_and_flush();
    test_scheduler_worker_limits();
    test_slab_spill_and_destroy();
    test_allocation_overflow();
    printf("libprpl_rt C11 runtime suite: ALL PASS\n");
    prpl_test_leave(workspace);
    return 0;
}
