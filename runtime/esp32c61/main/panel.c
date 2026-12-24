// The PRPL call reads a snapshot and supplies one checked replacement.
#include "panel.h"
#include "console.h"
#include <string.h>

static int64_t snapshot[7];
static panel_state next;
static bool committed;

int64_t panel_input(int64_t slot) { return slot >= 0 && slot < 7 ? snapshot[slot] : -1; }

int64_t panel_commit(int64_t stable, int64_t candidate, int64_t remaining, int64_t lamp) {
    if (committed || stable < 0 || stable > 1 || candidate < 0 || candidate > 1 || remaining < 0 ||
        remaining > 30 || lamp < 0 || lamp > 4)
        return 2;
    next = (panel_state){.last = (uint32_t)snapshot[5],
                         .stable = (uint8_t)stable,
                         .candidate = (uint8_t)candidate,
                         .remaining = (uint8_t)remaining,
                         .lamp = (uint8_t)lamp};
    committed = true;
    return 0;
}

bool panel_sample(panel_state *state, bool pressed, uint32_t time, uint32_t elapsed) {
    snapshot[0] = state->stable;
    snapshot[1] = state->candidate;
    snapshot[2] = state->last;
    snapshot[3] = state->remaining;
    snapshot[4] = pressed;
    snapshot[5] = time;
    snapshot[6] = elapsed;
    committed = false;
    if (prpl_embedded_run() || prpl_emb_stderr_len() || !committed)
        return false;
    *state = next;
    return true;
}

bool panel_encode(uint8_t lamp, uint8_t wire[PANEL_BYTES]) {
    // At 3.2 MHz the 1000 (0.31 us high) and 1110 (0.94 us high) symbols take 1.25 us each.
    // 128 zero bytes hold MOSI low for 320 us on each side.
    static const uint32_t grb[] = {0, 0x004000, 0x400000, 0x000040, 0x404040};
    if (lamp >= sizeof grb / sizeof *grb)
        return false;
    memset(wire, 0, PANEL_BYTES);
    for (unsigned i = 0; i < 12; ++i) {
        uint32_t pair = grb[lamp] >> (22U - 2U * i);
        uint8_t hi = (pair & 2U) ? 0xE0U : 0x80U;
        uint8_t lo = (pair & 1U) ? 0x0EU : 0x08U;
        wire[PANEL_RESET + i] = (uint8_t)(hi | lo);
    }
    return true;
}
