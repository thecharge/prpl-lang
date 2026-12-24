#ifndef PRPL_C61_TELEMETRY_H
#define PRPL_C61_TELEMETRY_H

#include <stdint.h>

typedef struct {
    int64_t due;
    uint32_t boot;
    uint32_t missed;
    uint16_t sequence;
    uint16_t period;
} sample_clock;

void schedule(sample_clock *clock, int64_t now, uint16_t period);
void sample_packet(sample_clock *clock, int64_t now, uint8_t bytes[12]);
void health_packet(const sample_clock *clock, int64_t now, uint32_t heap_low, uint32_t stack_low,
                   uint8_t bytes[28]);

#endif
