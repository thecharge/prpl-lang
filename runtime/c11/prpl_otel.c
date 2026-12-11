/* Task 8.9: Hardware-speed OpenTelemetry runtime (`mode = off` -> 0 ns,
 * lock-free SPSC ring with atomic drop counter, RDTSC/CNTVCT_EL0 timer).
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#include <string.h>
#include <time.h>

void prpl_otel_init(prpl_otel_ring_t *ring, prpl_otel_mode_t mode) {
    memset(ring, 0, sizeof(*ring));
    ring->mode = mode;
    atomic_init(&ring->head, 0u);
    atomic_init(&ring->tail, 0u);
    atomic_init(&ring->dropped_spans, 0u);
}

uint64_t prpl_otel_now_ticks(void) {
#if defined(__x86_64__) && (defined(__clang__) || defined(__GNUC__))
    uint32_t lo = 0, hi = 0;
    __asm__ __volatile__("rdtsc" : "=a"(lo), "=d"(hi));
    return ((uint64_t)hi << 32u) | (uint64_t)lo;
#elif defined(__aarch64__) && (defined(__clang__) || defined(__GNUC__))
    uint64_t v = 0;
    __asm__ __volatile__("mrs %0, cntvct_el0" : "=r"(v));
    return v;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ((uint64_t)ts.tv_sec * UINT64_C(1000000000)) + (uint64_t)ts.tv_nsec;
#endif
}

size_t prpl_otel_flush_batch(prpl_otel_ring_t *ring, prpl_otel_span_rec_t *out, size_t max_out) {
    uint32_t t = atomic_load_explicit(&ring->tail, memory_order_relaxed);
    uint32_t h = atomic_load_explicit(&ring->head, memory_order_acquire);
    size_t count = 0;
    while (t != h && count < max_out) {
        out[count++] = ring->slots[t & (PRPL_OTEL_RING_CAP - 1u)];
        t++;
    }
    atomic_store_explicit(&ring->tail, t, memory_order_release);
    return count;
}
