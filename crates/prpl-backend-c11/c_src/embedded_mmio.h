/* PRPL Embedded Volatile MMIO, IRQ Critical Sections & Hardware Timer Helpers.
 * Freestanding C11, zero heap, architecture-gated barriers and IRQ masks. */
#ifndef PRPL_EMBEDDED_MMIO_H
#define PRPL_EMBEDDED_MMIO_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

static inline void prpl_mmio_barrier(void) {
#if defined(__arm__) || defined(__thumb__)
    __asm__ volatile("dmb" ::: "memory");
#elif defined(__aarch64__)
    __asm__ volatile("dmb sy" ::: "memory");
#elif defined(__riscv)
    __asm__ volatile("fence iorw, iorw" ::: "memory");
#else
    __asm__ volatile("" ::: "memory");
#endif
}

static inline bool prpl_mmio_is_aligned32(uintptr_t addr) {
    return addr != (uintptr_t)0u && (addr & (uintptr_t)3u) == (uintptr_t)0u;
}

static inline bool prpl_mmio_read32(uintptr_t addr, uint32_t *out) {
    if (!out || !prpl_mmio_is_aligned32(addr))
        return false;
    prpl_mmio_barrier();
    *out = *(const volatile uint32_t *)addr;
    prpl_mmio_barrier();
    return true;
}

static inline bool prpl_mmio_write32(uintptr_t addr, uint32_t value) {
    if (!prpl_mmio_is_aligned32(addr))
        return false;
    prpl_mmio_barrier();
    *(volatile uint32_t *)addr = value;
    prpl_mmio_barrier();
    return true;
}

static inline bool prpl_mmio_modify32(uintptr_t addr, uint32_t clear_mask, uint32_t set_mask,
                                      uint32_t *prev_out) {
    if (!prpl_mmio_is_aligned32(addr))
        return false;
    prpl_mmio_barrier();
    uint32_t cur = *(const volatile uint32_t *)addr;
    if (prev_out)
        *prev_out = cur;
    *(volatile uint32_t *)addr = (cur & ~clear_mask) | set_mask;
    prpl_mmio_barrier();
    return true;
}

/* Architecture-gated interrupt mask/restore for short critical sections. */
static inline uintptr_t prpl_irq_lock(void) {
    uintptr_t saved = 0u;
#if defined(__arm__) || defined(__thumb__)
    uint32_t primask = 0u;
    __asm__ volatile("mrs %0, primask\ncpsid i" : "=r"(primask)::"memory");
    saved = (uintptr_t)primask;
#elif defined(__riscv)
    uintptr_t mstatus = 0u;
    __asm__ volatile("csrrci %0, mstatus, 8" : "=r"(mstatus)::"memory");
    saved = mstatus;
#else
    __asm__ volatile("" ::: "memory");
#endif
    return saved;
}

static inline void prpl_irq_unlock(uintptr_t saved) {
#if defined(__arm__) || defined(__thumb__)
    uint32_t primask = (uint32_t)saved;
    __asm__ volatile("msr primask, %0" ::"r"(primask) : "memory");
#elif defined(__riscv)
    __asm__ volatile("csrw mstatus, %0" ::"r"(saved) : "memory");
#else
    (void)saved;
    __asm__ volatile("" ::: "memory");
#endif
}

/* Monotonic 32-bit hardware counter backed by an aligned MMIO register. */
typedef struct {
    uintptr_t counter_reg;
    uint32_t tick_hz;
    uint32_t last_tick;
} prpl_hw_timer_t;

static inline bool prpl_hw_timer_init(prpl_hw_timer_t *timer, uintptr_t counter_reg,
                                      uint32_t tick_hz) {
    uint32_t initial = 0u;
    if (!timer || tick_hz == 0u || !prpl_mmio_read32(counter_reg, &initial))
        return false;
    timer->counter_reg = counter_reg;
    timer->tick_hz = tick_hz;
    timer->last_tick = initial;
    return true;
}

static inline bool prpl_hw_timer_now(const prpl_hw_timer_t *timer, uint32_t *out) {
    if (!timer || !out)
        return false;
    return prpl_mmio_read32(timer->counter_reg, out);
}

static inline bool prpl_hw_timer_elapsed(prpl_hw_timer_t *timer, uint32_t *delta_out) {
    uint32_t now = 0u;
    if (!timer || !delta_out || !prpl_mmio_read32(timer->counter_reg, &now))
        return false;
    *delta_out = (uint32_t)(now - timer->last_tick);
    timer->last_tick = now;
    return true;
}

static inline bool prpl_hw_timer_deadline_reached(uint32_t start, uint32_t delay, uint32_t now) {
    if (delay >= 0x80000000u)
        return false;
    return ((uint32_t)(now - start)) >= delay;
}
#endif /* PRPL_EMBEDDED_MMIO_H */
