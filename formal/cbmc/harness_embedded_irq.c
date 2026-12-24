#include "../../crates/prpl-backend-c11/c_src/embedded_irq.h"
#include <assert.h>

typedef struct {
    bool masked;
    uint32_t calls;
    prpl_irq_event_t last;
} fixture_t;

static uintptr_t enter(void *context) {
    fixture_t *fixture = context;
    assert(!fixture->masked);
    fixture->masked = true;
    return 17u;
}

static void leave(void *context, uintptr_t state) {
    fixture_t *fixture = context;
    assert(state == 17u && fixture->masked);
    fixture->masked = false;
}

static void receive(void *context, prpl_irq_event_t event) {
    fixture_t *fixture = context;
    assert(!fixture->masked);
    ++fixture->calls;
    fixture->last = event;
}

static void overflow(prpl_irq_t *q, fixture_t *fixture, uint32_t token) {
    assert(prpl_irq_post(q, token, (prpl_irq_event_t){UINT32_MAX, 0u}));
    assert(prpl_irq_post(q, token, (prpl_irq_event_t){0u, 42u}));
    assert(!prpl_irq_post(q, token, (prpl_irq_event_t){1u, 43u}));
    assert(prpl_irq_dropped(q) == 1u && fixture->calls == 0u);
    assert(prpl_irq_dispatch(q));
    assert(fixture->last.tick == UINT32_MAX && fixture->last.value == 0u);
    assert(prpl_irq_post(q, token, (prpl_irq_event_t){2u, 44u}));
    assert(prpl_irq_dispatch(q));
    assert(fixture->last.tick == 0u && fixture->last.value == 42u);
    assert(prpl_irq_dispatch(q));
    assert(fixture->last.tick == 2u && fixture->last.value == 44u);
    assert(!prpl_irq_dispatch(q) && fixture->calls == 3u);
}

static void replace(prpl_irq_t *q, fixture_t *fixture, uint32_t old) {
    assert(prpl_irq_post(q, old, (prpl_irq_event_t){3u, 45u}));
    assert(!prpl_irq_cancel(q, 0u));
    assert(q->count == 1u);
    assert(prpl_irq_cancel(q, old));
    assert(!prpl_irq_cancel(q, old));
    assert(!prpl_irq_post(q, old, (prpl_irq_event_t){4u, 46u}));
    assert(!prpl_irq_dispatch(q));
    fixture_t other = {0};
    uint32_t token = prpl_irq_subscribe(q, receive, &other);
    assert(token != 0u && token != old);
    assert(!prpl_irq_cancel(q, old));
    assert(!prpl_irq_post(q, old, (prpl_irq_event_t){5u, 47u}));
    assert(prpl_irq_post(q, token, (prpl_irq_event_t){6u, 48u}));
    assert(prpl_irq_dispatch(q));
    assert(other.calls == 1u && other.last.value == 48u);
    assert(!prpl_irq_dispatch(q) && fixture->calls == 3u);
    assert(prpl_irq_dropped(q) == 1u && !fixture->masked);
    assert(prpl_irq_cancel(q, token));
}

int main(void) {
    fixture_t fixture = {0};
    prpl_irq_guard_t guard = {&fixture, enter, leave};
    prpl_irq_event_t slots[2];
    prpl_irq_t q;
    assert(!prpl_irq_init(NULL, guard, slots, 2u));
    assert(!prpl_irq_init(&q, guard, NULL, 2u));
    assert(!prpl_irq_init(&q, guard, slots, 0u));
    assert(!prpl_irq_init(&q, (prpl_irq_guard_t){&fixture, enter, NULL}, slots, 2u));
    assert(!prpl_irq_init(&q, (prpl_irq_guard_t){&fixture, NULL, leave}, slots, 2u));
    assert(prpl_irq_init(&q, guard, slots, 2u));
    assert(!prpl_irq_post(&q, 0u, (prpl_irq_event_t){0}));
    assert(!prpl_irq_subscribe(&q, NULL, NULL));
    uint32_t token = prpl_irq_subscribe(&q, receive, &fixture);
    assert(token == 1u && !prpl_irq_subscribe(&q, receive, &fixture));
    overflow(&q, &fixture, token);
    replace(&q, &fixture, token);
    q.generation = UINT32_MAX - 1u;
    token = prpl_irq_subscribe(&q, receive, &fixture);
    assert(token == UINT32_MAX);
    q.dropped = UINT32_MAX;
    assert(prpl_irq_post(&q, token, (prpl_irq_event_t){0}));
    assert(prpl_irq_post(&q, token, (prpl_irq_event_t){0}));
    assert(!prpl_irq_post(&q, token, (prpl_irq_event_t){0}));
    assert(prpl_irq_dropped(&q) == UINT32_MAX);
    assert(prpl_irq_cancel(&q, token));
    assert(!prpl_irq_subscribe(&q, receive, &fixture));
    assert(!fixture.masked);
    return 0;
}
