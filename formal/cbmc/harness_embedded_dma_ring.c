/* CBMC & ASan/UBSan verification harness for prpl_dma_ring_t and embedded_mmio.h */
#include "../../crates/prpl-backend-c11/c_src/embedded.h"
#include "../../crates/prpl-backend-c11/c_src/embedded_dma.h"
#include <assert.h>

static void verify_ring_validation(void) {
    prpl_dma_ring_t r;
    prpl_dma_desc_t slots[4];
    uint8_t buf[8] = {0};

    /* Reject null pointers, zero capacity, and non-power-of-two capacities. */
    assert(!prpl_dma_ring_init(NULL, slots, 4u));
    assert(!prpl_dma_ring_init(&r, NULL, 4u));
    assert(!prpl_dma_ring_init(&r, slots, 0u));
    assert(!prpl_dma_ring_init(&r, slots, 3u));
    assert(!prpl_dma_ring_init(&r, slots, 5u));
    assert(!prpl_dma_ring_init(&r, slots, 6u));

    assert(prpl_dma_ring_init(&r, slots, 4u));
    assert(prpl_dma_ring_pending(&r) == 0u);
    assert(prpl_dma_ring_overruns(&r) == 0u);
    assert(prpl_dma_ring_peek(&r) == NULL);

    /* Reject invalid submit and complete arguments without mutating state. */
    assert(prpl_dma_ring_submit(&r, NULL, 8u, 4u, PRPL_DMA_TO_DEVICE) == 0u);
    assert(prpl_dma_ring_submit(&r, buf, 8u, 0u, PRPL_DMA_TO_DEVICE) == 0u);
    assert(prpl_dma_ring_submit(&r, buf, 8u, 9u, PRPL_DMA_TO_DEVICE) == 0u);
    assert(prpl_dma_ring_submit(&r, buf, 8u, 4u, (prpl_dma_direction_t)7) == 0u);
    assert(!prpl_dma_ring_complete(&r, 0u, NULL));
    assert(!prpl_dma_ring_complete(&r, 1u, NULL));
    assert(prpl_dma_ring_pending(&r) == 0u);
    assert(prpl_dma_ring_overruns(&r) == 0u);
}

static void verify_ring_wrap_and_overrun(void) {
    prpl_dma_ring_t r;
    prpl_dma_desc_t slots[4];
    uint8_t bufs[4][8] = {{1}, {2}, {3}, {4}};
    uint32_t tokens[4] = {0};

    assert(prpl_dma_ring_init(&r, slots, 4u));

    /* Fill all 4 slots. */
    for (uint32_t i = 0u; i < 4u; ++i) {
        tokens[i] = prpl_dma_ring_submit(&r, bufs[i], 8u, 4u + i, PRPL_DMA_FROM_DEVICE);
        assert(tokens[i] == i + 1u);
    }
    assert(prpl_dma_ring_pending(&r) == 4u);
    assert(prpl_dma_ring_peek(&r) != NULL);
    assert(prpl_dma_ring_peek(&r)->generation == tokens[0]);

    /* Overrun on full ring increments overrun counter and returns 0. */
    assert(prpl_dma_ring_submit(&r, bufs[0], 8u, 4u, PRPL_DMA_TO_DEVICE) == 0u);
    assert(prpl_dma_ring_overruns(&r) == 1u);

    /* Out-of-order and stale tokens must be rejected. */
    assert(!prpl_dma_ring_complete(&r, tokens[1], NULL));
    assert(!prpl_dma_ring_complete(&r, 99u, NULL));

    /* Drain first two, then wrap around by submitting two more. */
    prpl_dma_desc_t done;
    assert(prpl_dma_ring_complete(&r, tokens[0], &done));
    assert(done.owner == PRPL_DMA_CPU && done.data == bufs[0] && done.length == 4u);
    assert(!prpl_dma_ring_complete(&r, tokens[0], NULL)); /* stale */
    assert(prpl_dma_ring_complete(&r, tokens[1], &done));
    assert(done.owner == PRPL_DMA_CPU && done.data == bufs[1] && done.length == 5u);
    assert(prpl_dma_ring_pending(&r) == 2u);

    uint32_t t5 = prpl_dma_ring_submit(&r, bufs[0], 8u, 2u, PRPL_DMA_TO_DEVICE);
    uint32_t t6 = prpl_dma_ring_submit(&r, bufs[1], 8u, 3u, PRPL_DMA_TO_DEVICE);
    assert(t5 == 5u && t6 == 6u);
    assert(prpl_dma_ring_pending(&r) == 4u);

    /* Complete remaining in FIFO order. */
    assert(prpl_dma_ring_complete(&r, tokens[2], &done));
    assert(prpl_dma_ring_complete(&r, tokens[3], &done));
    assert(prpl_dma_ring_complete(&r, t5, &done));
    assert(done.length == 2u && done.direction == PRPL_DMA_TO_DEVICE);
    assert(prpl_dma_ring_complete(&r, t6, &done));
    assert(done.length == 3u);
    assert(prpl_dma_ring_pending(&r) == 0u);

    /* Generation exhaustion fails closed. */
    r.next_generation = UINT32_MAX - 1u;
    uint32_t last = prpl_dma_ring_submit(&r, bufs[0], 8u, 1u, PRPL_DMA_TO_DEVICE);
    assert(last == UINT32_MAX);
    assert(prpl_dma_ring_complete(&r, last, NULL));
    assert(prpl_dma_ring_submit(&r, bufs[0], 8u, 1u, PRPL_DMA_TO_DEVICE) == 0u);
}

static void verify_mmio_and_timer(void) {
    uint32_t reg = 0x12345678u;
    uint32_t out = 0u;
    uint32_t prev = 0u;

    /* Reject null and unaligned addresses. */
    assert(!prpl_mmio_read32((uintptr_t)0u, &out));
    assert(!prpl_mmio_read32((uintptr_t)&reg + 1u, &out));
    assert(!prpl_mmio_write32((uintptr_t)&reg + 2u, 0u));
    assert(!prpl_mmio_modify32((uintptr_t)&reg + 3u, 1u, 1u, &prev));

    /* Aligned read, write, modify. */
    assert(prpl_mmio_read32((uintptr_t)&reg, &out) && out == 0x12345678u);
    assert(prpl_mmio_modify32((uintptr_t)&reg, 0x0000FFFFu, 0x0000BEEFu, &prev));
    assert(prev == 0x12345678u && reg == 0x1234BEEFu);
    assert(prpl_mmio_write32((uintptr_t)&reg, 0xFFFFFFFEu));
    assert(reg == 0xFFFFFFFEu);

    /* IRQ lock/unlock critical section smoke check. */
    uintptr_t irq_state = prpl_irq_lock();
    prpl_irq_unlock(irq_state);

    /* Hardware timer wrap-around. */
    prpl_hw_timer_t timer;
    assert(!prpl_hw_timer_init(&timer, (uintptr_t)&reg, 0u));
    assert(prpl_hw_timer_init(&timer, (uintptr_t)&reg, 1000000u));
    reg = 3u;
    uint32_t delta = 0u;
    assert(prpl_hw_timer_elapsed(&timer, &delta) && delta == 5u);
    assert(prpl_hw_timer_deadline_reached(0xFFFFFFFEu, 5u, 3u));
    assert(!prpl_hw_timer_deadline_reached(0xFFFFFFFEu, 6u, 3u));
}

int main(void) {
    verify_ring_validation();
    verify_ring_wrap_and_overrun();
    verify_mmio_and_timer();
    return 0;
}
