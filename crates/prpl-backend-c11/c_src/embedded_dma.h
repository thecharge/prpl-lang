/* Single foreground owner. Defer interrupt notifications to that owner.
 * Keep the buffer and context alive and exclusive until CPU ownership returns.
 * The board validates DMA accessibility, alignment and cache-line isolation.
 * Its hooks provide the required barriers. They must not call back into this API. */
#ifndef PRPL_EMBEDDED_DMA_H
#define PRPL_EMBEDDED_DMA_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef enum { PRPL_DMA_TO_DEVICE, PRPL_DMA_FROM_DEVICE } prpl_dma_direction_t;
typedef enum { PRPL_DMA_CPU, PRPL_DMA_DEVICE, PRPL_DMA_SYNC } prpl_dma_owner_t;

typedef struct {
    void *context;
    /* Prepare and publish the range. Failure leaves it CPU-accessible. */
    bool (*prepare)(void *, uint8_t *, size_t, prpl_dma_direction_t);
    /* Stop on cancellation. In either case confirm no further device access. */
    bool (*quiesce)(void *, uint32_t, bool);
    /* Make the entire submitted range safe for the CPU, even after cancellation. */
    bool (*reclaim)(void *, uint8_t *, size_t, prpl_dma_direction_t);
} prpl_dma_driver_t;

typedef struct {
    prpl_dma_driver_t driver;
    uint8_t *data;
    size_t capacity, length;
    uint32_t generation;
    prpl_dma_direction_t direction;
    prpl_dma_owner_t owner;
} prpl_dma_buffer_t;

/* Initialize once per buffer before use. Do not copy or reinitialize active handles. */
static inline bool prpl_dma_init(prpl_dma_buffer_t *b, prpl_dma_driver_t driver, uint8_t *data,
                                 size_t capacity) {
    if (!b || !data || !capacity || !driver.prepare || !driver.quiesce || !driver.reclaim)
        return false;
    *b = (prpl_dma_buffer_t){.driver = driver, .data = data, .capacity = capacity};
    return true;
}

static inline uint8_t *prpl_dma_cpu(const prpl_dma_buffer_t *b) {
    return b->owner == PRPL_DMA_CPU ? b->data : NULL;
}

/* Arm only with a nonzero token. Cancel with this token if hardware setup fails. */
static inline uint32_t prpl_dma_acquire(prpl_dma_buffer_t *b, size_t length,
                                        prpl_dma_direction_t direction) {
    if (b->owner != PRPL_DMA_CPU || !length || length > b->capacity || b->generation == UINT32_MAX)
        return 0;
    if (direction != PRPL_DMA_TO_DEVICE && direction != PRPL_DMA_FROM_DEVICE)
        return 0;
    if (!b->driver.prepare(b->driver.context, b->data, length, direction))
        return 0;
    b->length = length;
    b->direction = direction;
    b->owner = PRPL_DMA_DEVICE;
    return ++b->generation;
}

/* A failed cache operation leaves the buffer quarantined. Retry with the same token. */
static inline bool prpl_dma_release(prpl_dma_buffer_t *b, uint32_t token, bool cancel) {
    if (!token || token != b->generation || b->owner == PRPL_DMA_CPU)
        return false;
    if (b->owner == PRPL_DMA_DEVICE) {
        if (!b->driver.quiesce(b->driver.context, token, cancel))
            return false;
        b->owner = PRPL_DMA_SYNC;
    }
    if (!b->driver.reclaim(b->driver.context, b->data, b->length, b->direction))
        return false;
    b->owner = PRPL_DMA_CPU;
    b->length = 0;
    return true;
}

/* One active capture per initialized buffer. Keep the handle private to its owner.
 * The board writes stride bytes per row including final padding. It must report
 * the actual transferred count and signal a complete frame before publication. */
typedef struct {
    prpl_dma_buffer_t buffer;
    size_t row_bytes, height, stride;
    bool discard, ready;
} prpl_camera_t;

typedef enum {
    PRPL_FRAME_STALE,
    PRPL_FRAME_PENDING,
    PRPL_FRAME_DISCARDED,
    PRPL_FRAME_READY
} prpl_frame_status_t;

static inline bool prpl_camera_init(prpl_camera_t *camera, prpl_dma_driver_t driver, uint8_t *data,
                                    size_t capacity) {
    if (!camera || !prpl_dma_init(&camera->buffer, driver, data, capacity))
        return false;
    camera->ready = false;
    return true;
}

/* A successful acquire invalidates all prior row views. Arm the controller
 * only after a nonzero token. Report a failed arm as an incomplete frame. */
static inline uint32_t prpl_camera_acquire(prpl_camera_t *camera, size_t row_bytes, size_t height,
                                           size_t stride) {
    if (!row_bytes || stride < row_bytes || height > camera->buffer.capacity / stride)
        return 0;
    uint32_t token = prpl_dma_acquire(&camera->buffer, height * stride, PRPL_DMA_FROM_DEVICE);
    if (token) {
        camera->row_bytes = row_bytes;
        camera->height = height;
        camera->stride = stride;
        camera->discard = camera->ready = false;
    }
    return token;
}

/* Retry PENDING with the same token. Cancellation and length errors are sticky
 * even if reclaim must retry after the hardware has stopped. */
static inline prpl_frame_status_t prpl_camera_finish(prpl_camera_t *camera, uint32_t token,
                                                     size_t transferred, bool complete) {
    prpl_dma_buffer_t *b = &camera->buffer;
    if (token != b->generation || b->owner == PRPL_DMA_CPU)
        return PRPL_FRAME_STALE;
    if (!complete || transferred != b->length)
        camera->discard = true;
    if (!prpl_dma_release(b, token, camera->discard))
        return PRPL_FRAME_PENDING;
    camera->ready = !camera->discard;
    return camera->ready ? PRPL_FRAME_READY : PRPL_FRAME_DISCARDED;
}

/* Only row_bytes bytes may be read. The pointer expires on the next acquire. */
static inline const uint8_t *prpl_camera_row(const prpl_camera_t *camera, uint32_t token,
                                             size_t y) {
    if (!camera->ready || token != camera->buffer.generation || y >= camera->height)
        return NULL;
    return camera->buffer.data + y * camera->stride;
}

/* Power-of-two zero-copy circular DMA descriptor ring with generation tokens
 * and a saturating overrun counter. Single producer / single consumer. */
typedef struct {
    uint8_t *data;
    size_t capacity;
    size_t length;
    uint32_t generation;
    prpl_dma_direction_t direction;
    prpl_dma_owner_t owner;
} prpl_dma_desc_t;

typedef struct {
    prpl_dma_desc_t *slots;
    uint32_t capacity;
    uint32_t mask;
    uint32_t head;
    uint32_t tail;
    uint32_t count;
    uint32_t next_generation;
    uint32_t overruns;
} prpl_dma_ring_t;

static inline bool prpl_dma_ring_init(prpl_dma_ring_t *ring, prpl_dma_desc_t *slots,
                                      uint32_t capacity) {
    if (!ring || !slots || capacity == 0u || (capacity & (capacity - 1u)) != 0u)
        return false;
    for (uint32_t i = 0u; i < capacity; ++i) {
        slots[i] = (prpl_dma_desc_t){.owner = PRPL_DMA_CPU};
    }
    *ring = (prpl_dma_ring_t){
        .slots = slots,
        .capacity = capacity,
        .mask = capacity - 1u,
    };
    return true;
}

/* Submit a CPU-owned buffer to the device ring. Returns a nonzero generation
 * token on success, or 0 on invalid arguments, generation exhaustion, or full
 * ring (incrementing overruns). */
static inline uint32_t prpl_dma_ring_submit(prpl_dma_ring_t *ring, uint8_t *data, size_t capacity,
                                            size_t length, prpl_dma_direction_t direction) {
    if (!ring || !ring->slots || !data || length == 0u || length > capacity)
        return 0u;
    if (direction != PRPL_DMA_TO_DEVICE && direction != PRPL_DMA_FROM_DEVICE)
        return 0u;
    if (ring->next_generation == UINT32_MAX)
        return 0u;
    if (ring->count == ring->capacity) {
        if (ring->overruns != UINT32_MAX)
            ++ring->overruns;
        return 0u;
    }
    uint32_t idx = ring->tail & ring->mask;
    uint32_t token = ++ring->next_generation;
    ring->slots[idx] = (prpl_dma_desc_t){
        .data = data,
        .capacity = capacity,
        .length = length,
        .generation = token,
        .direction = direction,
        .owner = PRPL_DMA_DEVICE,
    };
    ++ring->tail;
    ++ring->count;
    return token;
}

/* Complete the oldest in-flight descriptor matching token, returning ownership
 * to the CPU. Rejects stale or out-of-order tokens without mutating ring state. */
static inline bool prpl_dma_ring_complete(prpl_dma_ring_t *ring, uint32_t token,
                                          prpl_dma_desc_t *out) {
    if (!ring || !ring->slots || token == 0u || ring->count == 0u)
        return false;
    uint32_t idx = ring->head & ring->mask;
    prpl_dma_desc_t *slot = &ring->slots[idx];
    if (slot->owner != PRPL_DMA_DEVICE || slot->generation != token)
        return false;
    slot->owner = PRPL_DMA_CPU;
    if (out)
        *out = *slot;
    ++ring->head;
    --ring->count;
    return true;
}

static inline const prpl_dma_desc_t *prpl_dma_ring_peek(const prpl_dma_ring_t *ring) {
    if (!ring || !ring->slots || ring->count == 0u)
        return NULL;
    return &ring->slots[ring->head & ring->mask];
}

static inline uint32_t prpl_dma_ring_pending(const prpl_dma_ring_t *ring) {
    return ring ? ring->count : 0u;
}

static inline uint32_t prpl_dma_ring_overruns(const prpl_dma_ring_t *ring) {
    return ring ? ring->overruns : 0u;
}
#endif
