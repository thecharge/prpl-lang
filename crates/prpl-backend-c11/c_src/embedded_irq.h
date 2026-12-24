/* One non-nesting producer per queue. The foreground owner serializes subscription,
 * cancellation and dispatch. Its guard must exclude the producer on all relevant cores
 * and provide memory barriers. No user callback runs in the interrupt or under the guard. */
#ifndef PRPL_EMBEDDED_IRQ_H
#define PRPL_EMBEDDED_IRQ_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t tick;
    uint32_t value;
} prpl_irq_event_t;
typedef void (*prpl_irq_handler_t)(void *, prpl_irq_event_t);
typedef struct {
    void *context;
    uintptr_t (*enter)(void *);
    void (*leave)(void *, uintptr_t);
} prpl_irq_guard_t;

typedef struct {
    prpl_irq_guard_t guard;
    prpl_irq_event_t *slots;
    uint16_t capacity, head, count;
    uint32_t generation, dropped;
    prpl_irq_handler_t handler;
    void *context;
} prpl_irq_t;

/* Initialize once before enabling the source. Keep storage alive until it is disabled. */
static inline bool prpl_irq_init(prpl_irq_t *q, prpl_irq_guard_t guard, prpl_irq_event_t *slots,
                                 uint16_t capacity) {
    if (!q || !guard.enter || !guard.leave || !slots || !capacity)
        return false;
    *q = (prpl_irq_t){.guard = guard, .slots = slots, .capacity = capacity};
    return true;
}

/* Return zero on conflict or generation exhaustion. Never recycle a stale token. */
static inline uint32_t prpl_irq_subscribe(prpl_irq_t *q, prpl_irq_handler_t handler,
                                          void *context) {
    if (!handler)
        return 0;
    uintptr_t state = q->guard.enter(q->guard.context);
    uint32_t token = 0;
    if (!q->handler && q->generation != UINT32_MAX) {
        q->context = context;
        q->handler = handler;
        token = ++q->generation;
    }
    q->guard.leave(q->guard.context, state);
    return token;
}

/* Only the source ISR posts. Capture the subscription token when arming that source. */
static inline bool prpl_irq_post(prpl_irq_t *q, uint32_t token, prpl_irq_event_t event) {
    if (!q->handler || q->generation != token)
        return false;
    if (q->count == q->capacity) {
        if (q->dropped != UINT32_MAX)
            ++q->dropped;
        return false;
    }
    uint32_t tail = (uint32_t)q->head + q->count;
    if (tail >= q->capacity)
        tail -= q->capacity;
    q->slots[tail] = event;
    ++q->count;
    return true;
}

static inline uint32_t prpl_irq_dropped(prpl_irq_t *q) {
    uintptr_t state = q->guard.enter(q->guard.context);
    uint32_t total = q->dropped;
    q->guard.leave(q->guard.context, state);
    return total;
}

/* Foreground only. Discard pending events on cancellation, preserving total overruns. */
static inline bool prpl_irq_cancel(prpl_irq_t *q, uint32_t token) {
    uintptr_t state = q->guard.enter(q->guard.context);
    bool active = q->handler && q->generation == token;
    if (active) {
        q->handler = NULL;
        q->context = NULL;
        q->head = q->count = 0;
    }
    q->guard.leave(q->guard.context, state);
    return active;
}

static inline bool prpl_irq_dispatch(prpl_irq_t *q) {
    uintptr_t state = q->guard.enter(q->guard.context);
    if (!q->count) {
        q->guard.leave(q->guard.context, state);
        return false;
    }
    prpl_irq_event_t event = q->slots[q->head];
    if (++q->head == q->capacity)
        q->head = 0;
    --q->count;
    prpl_irq_handler_t handler = q->handler;
    void *context = q->context;
    q->guard.leave(q->guard.context, state);
    handler(context, event);
    return true;
}
#endif
