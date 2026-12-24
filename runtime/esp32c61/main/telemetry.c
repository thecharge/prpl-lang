#include "telemetry.h"
#include <stddef.h>

static void word(uint8_t *p, uint16_t n) {
    p[0] = (uint8_t)n;
    p[1] = (uint8_t)(n >> 8);
}

static void wide(uint8_t *p, uint32_t n) {
    word(p, (uint16_t)n);
    word(p + 2, (uint16_t)(n >> 16));
}

static void frame(const sample_clock *clock, uint8_t *p, uint8_t kind, uint8_t length) {
    p[0] = 126;
    p[1] = length;
    p[2] = kind;
    wide(p + 3, clock->boot);
    word(p + 7, clock->sequence);
    unsigned sum = length;
    for (size_t i = 2; i < (size_t)length + 2; ++i)
        sum += p[i];
    p[length + 2] = (uint8_t)(0u - sum);
}

void schedule(sample_clock *clock, int64_t now, uint16_t period) {
    if (period != clock->period && period >= 10 && period <= 60000) {
        clock->period = period;
        clock->due = now + period;
    }
}

// Format shared with runtime/embedded/telemetry.prpl. This console samples uptime.
void sample_packet(sample_clock *clock, int64_t now, uint8_t bytes[12]) {
    const int64_t skipped = (now - clock->due) / clock->period;
    clock->missed += (uint32_t)skipped;
    clock->sequence = (uint16_t)(clock->sequence + skipped);
    word(bytes + 9, (uint16_t)now);
    frame(clock, bytes, 130, 9);
    clock->sequence++;
    clock->due += (1 + skipped) * clock->period;
}

// The health frame names the next sequence and preserves the full 32-bit uptime.
void health_packet(const sample_clock *clock, int64_t now, uint32_t heap_low, uint32_t stack_low,
                   uint8_t bytes[28]) {
    wide(bytes + 9, (uint32_t)now);
    word(bytes + 13, clock->period);
    wide(bytes + 15, clock->missed);
    wide(bytes + 19, heap_low);
    wide(bytes + 23, stack_low);
    frame(clock, bytes, 131, 25);
}
