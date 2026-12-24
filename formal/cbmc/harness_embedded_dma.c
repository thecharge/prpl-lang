#ifdef PRPL_TEST_GENERATED_HEADER
#include "restart.h"
#else
#include "../../crates/prpl-backend-c11/c_src/embedded_dma.h"
#endif
#include <assert.h>

typedef struct {
    uint8_t cpu[4], device[4];
    unsigned prepares, stops, syncs;
    bool reject_prepare, busy, dirty, cancel;
    uint32_t token;
    size_t length;
    prpl_dma_direction_t direction;
} model_t;

static bool prepare(void *context, uint8_t *data, size_t length, prpl_dma_direction_t direction) {
    model_t *m = context;
    assert(data == m->cpu && length == m->length && direction == m->direction);
    ++m->prepares;
    if (m->reject_prepare)
        return false;
    if (direction == PRPL_DMA_TO_DEVICE)
        for (size_t i = 0; i < length; ++i)
            m->device[i] = data[i];
    return true;
}

static bool quiesce(void *context, uint32_t token, bool cancel) {
    model_t *m = context;
    assert(token == m->token && cancel == m->cancel);
    ++m->stops;
    return !m->busy;
}

static bool reclaim(void *context, uint8_t *data, size_t length, prpl_dma_direction_t direction) {
    model_t *m = context;
    assert(!m->busy && data == m->cpu && length == m->length && direction == m->direction);
    ++m->syncs;
    if (m->dirty)
        return false;
    if (direction == PRPL_DMA_FROM_DEVICE)
        for (size_t i = 0; i < length; ++i)
            data[i] = m->device[i];
    return true;
}

static void reject_invalid(prpl_dma_buffer_t *b, model_t *m, prpl_dma_driver_t driver) {
    assert(!prpl_dma_init(NULL, driver, m->cpu, 4));
    assert(!prpl_dma_init(b, driver, NULL, 4));
    assert(!prpl_dma_init(b, driver, m->cpu, 0));
    prpl_dma_driver_t invalid = driver;
    invalid.prepare = NULL;
    assert(!prpl_dma_init(b, invalid, m->cpu, 4));
    invalid = driver;
    invalid.quiesce = NULL;
    assert(!prpl_dma_init(b, invalid, m->cpu, 4));
    invalid = driver;
    invalid.reclaim = NULL;
    assert(!prpl_dma_init(b, invalid, m->cpu, 4));
    assert(prpl_dma_init(b, driver, m->cpu, 4));
    assert(!prpl_dma_release(b, 0, true));
    assert(!prpl_dma_acquire(b, 0, PRPL_DMA_FROM_DEVICE));
    assert(!prpl_dma_acquire(b, 5, PRPL_DMA_TO_DEVICE));
    assert(!prpl_dma_acquire(b, 1, (prpl_dma_direction_t)9));
    assert(!m->prepares && !m->stops && !m->syncs);
}

static void cancel_rx(prpl_dma_buffer_t *b, model_t *m) {
    m->direction = PRPL_DMA_FROM_DEVICE;
    m->length = 4;
    m->reject_prepare = true;
    assert(!prpl_dma_acquire(b, 4, PRPL_DMA_FROM_DEVICE));
    assert(prpl_dma_cpu(b) == m->cpu && b->generation == 0);
    m->reject_prepare = false;
    m->token = prpl_dma_acquire(b, 4, PRPL_DMA_FROM_DEVICE);
    assert(m->token == 1 && !prpl_dma_cpu(b));
    assert(!prpl_dma_acquire(b, 4, PRPL_DMA_FROM_DEVICE));
    assert(!prpl_dma_release(b, 0, false));
    assert(!prpl_dma_release(b, 2, false));
    assert(m->prepares == 2 && !m->stops);
    m->cancel = true;
    m->busy = true;
    assert(!prpl_dma_release(b, 1, true));
    assert(!prpl_dma_cpu(b) && b->owner == PRPL_DMA_DEVICE && !m->syncs);
    m->device[3] = 123;
    m->busy = false;
    m->dirty = true;
    assert(!prpl_dma_release(b, 1, true));
    assert(!prpl_dma_cpu(b) && b->owner == PRPL_DMA_SYNC && !m->cpu[3]);
    assert(!prpl_dma_acquire(b, 4, PRPL_DMA_FROM_DEVICE));
    assert(!prpl_dma_release(b, 2, true));
    m->dirty = false;
    assert(prpl_dma_release(b, 1, true));
    assert(prpl_dma_cpu(b) == m->cpu && m->cpu[3] == 123 && !b->length);
    assert(!prpl_dma_release(b, 1, true));
    assert(m->stops == 2 && m->syncs == 2);
}

static void complete_tx(prpl_dma_buffer_t *b, model_t *m) {
    m->cancel = false;
    m->direction = PRPL_DMA_TO_DEVICE;
    m->length = 1;
    m->cpu[0] = 41;
    m->cpu[1] = 42;
    m->token = prpl_dma_acquire(b, 1, PRPL_DMA_TO_DEVICE);
    assert(m->token == 2 && !prpl_dma_cpu(b));
    assert(m->device[0] == 41 && !m->device[1]);
    assert(!prpl_dma_release(b, 1, true));
    assert(prpl_dma_release(b, 2, false));
    assert(m->stops == 3 && m->syncs == 3);
    b->generation = UINT32_MAX - 1;
    m->token = prpl_dma_acquire(b, 1, PRPL_DMA_TO_DEVICE);
    assert(m->token == UINT32_MAX);
    assert(prpl_dma_release(b, m->token, false));
    assert(!prpl_dma_acquire(b, 1, PRPL_DMA_TO_DEVICE));
    assert(m->prepares == 4 && prpl_dma_cpu(b) == m->cpu);
}

static void capture_frame(void) {
    model_t m = {.direction = PRPL_DMA_FROM_DEVICE, .length = 4, .device = {8, 99, 7, 88}};
    prpl_dma_driver_t driver = {&m, prepare, quiesce, reclaim};
    prpl_camera_t c;
    assert(!prpl_camera_init(NULL, driver, m.cpu, 4));
    assert(!prpl_camera_init(&c, driver, NULL, 4));
    assert(prpl_camera_init(&c, driver, m.cpu, 4));
    assert(!prpl_camera_row(&c, 0, 0));
    assert(prpl_camera_finish(&c, 0, 4, true) == PRPL_FRAME_STALE);
    assert(!prpl_camera_acquire(&c, 0, 1, 0));
    assert(!prpl_camera_acquire(&c, 0, 1, 1));
    assert(!prpl_camera_acquire(&c, 2, 1, 1));
    assert(!prpl_camera_acquire(&c, 1, 0, 1));
    assert(!prpl_camera_acquire(&c, 1, SIZE_MAX / 2 + 2, 2));
    assert(!prpl_camera_acquire(&c, 1, 2, SIZE_MAX / 2 + 2));
    assert(!prpl_camera_acquire(&c, 1, 1, SIZE_MAX));
    assert(!m.prepares);

    m.token = prpl_camera_acquire(&c, 1, 2, 2);
    assert(m.token == 1 && c.row_bytes == 1 && c.height == 2 && c.stride == 2);
    assert(!prpl_camera_acquire(&c, 2, 1, 2));
    assert(!prpl_camera_row(&c, 1, 0));
    m.busy = true;
    m.cancel = true;
    assert(prpl_camera_finish(&c, 1, 3, true) == PRPL_FRAME_PENDING);
    m.busy = false;
    m.dirty = true;
    assert(prpl_camera_finish(&c, 1, 4, true) == PRPL_FRAME_PENDING);
    assert(!prpl_camera_row(&c, 1, 0));
    m.dirty = false;
    assert(prpl_camera_finish(&c, 1, 4, true) == PRPL_FRAME_DISCARDED);
    assert(m.stops == 2 && m.syncs == 2 && !prpl_camera_row(&c, 1, 0));

    m.token = prpl_camera_acquire(&c, 2, 2, 2);
    assert(m.token == 2 && prpl_camera_finish(&c, 2, 4, false) == PRPL_FRAME_DISCARDED);
    m.token = prpl_camera_acquire(&c, 2, 2, 2);
    assert(m.token == 3 && prpl_camera_finish(&c, 3, 5, true) == PRPL_FRAME_DISCARDED);
    m.cancel = false;
    m.token = prpl_camera_acquire(&c, 1, 2, 2);
    assert(m.token == 4 && prpl_camera_finish(&c, 3, 0, false) == PRPL_FRAME_STALE);
    assert(prpl_camera_finish(&c, 4, 4, true) == PRPL_FRAME_READY);
    assert(prpl_camera_finish(&c, 4, 0, false) == PRPL_FRAME_STALE);
    assert(!prpl_camera_row(&c, 3, 0) && !prpl_camera_row(&c, 4, 2));
    assert(*prpl_camera_row(&c, 4, 0) == 8 && *prpl_camera_row(&c, 4, 1) == 7);
    m.token = prpl_camera_acquire(&c, 2, 2, 2);
    assert(m.token == 5 && !prpl_camera_row(&c, 5, 0) && !prpl_camera_row(&c, 4, 0));
    assert(prpl_camera_finish(&c, 5, 4, true) == PRPL_FRAME_READY);
}

int main(void) {
    model_t m = {0};
    prpl_dma_driver_t driver = {&m, prepare, quiesce, reclaim};
    prpl_dma_buffer_t b;
    reject_invalid(&b, &m, driver);
    cancel_rx(&b, &m);
    complete_tx(&b, &m);
    capture_frame();
    return 0;
}
