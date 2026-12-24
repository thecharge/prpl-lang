#ifndef PRPL_C61_PANEL_H
#define PRPL_C61_PANEL_H

#include <stdbool.h>
#include <stdint.h>

enum { PANEL_HZ = 3200000, PANEL_RESET = 128, PANEL_BYTES = 2 * PANEL_RESET + 12 };

typedef struct {
    uint32_t last;
    uint8_t stable;
    uint8_t candidate;
    uint8_t remaining;
    uint8_t lamp;
} panel_state;

int64_t panel_input(int64_t slot);
int64_t panel_commit(int64_t stable, int64_t candidate, int64_t remaining, int64_t lamp);
bool panel_sample(panel_state *state, bool pressed, uint32_t time, uint32_t elapsed);
bool panel_encode(uint8_t lamp, uint8_t wire[PANEL_BYTES]);

#endif
