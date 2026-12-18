// Check the shared probing implementation with decimal and common-prefix keys.
#include "prpl_board_core.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static bool check_keys(size_t capacity, const char *prefix) {
    prpl_board_map map = {.slots = calloc(capacity, sizeof(prpl_board_slot)), .capacity = capacity};
    if (!map.slots)
        return false;
    size_t probes = 0, longest = 0;
    size_t count = capacity - capacity / 4;
    char key[32];
    bool ok = true;
    for (size_t i = 0; i < count; ++i) {
        snprintf(key, sizeof(key), "%s%zu", prefix, i);
        size_t first = prpl_board_hash(key) % capacity;
        prpl_board_slot *slot = prpl_board_entry(&map, key);
        if (!slot) {
            ok = false;
            break;
        }
        slot->val = (int64_t)i;
        size_t at = (size_t)(slot - map.slots);
        size_t steps = (at + capacity - first) % capacity + 1;
        probes += steps;
        if (steps > longest)
            longest = steps;
    }
    for (size_t i = 0; i < count; ++i) {
        snprintf(key, sizeof(key), "%s%zu", prefix, i);
        const prpl_board_slot *slot = prpl_board_find(&map, key);
        if (!slot || slot->val != (int64_t)i || !prpl_board_erase(&map, key))
            ok = false;
    }
    free(map.slots);
    printf("Board prefix='%s' keys=%zu mean probes=%.2f longest=%zu\n", prefix, count,
           (double)probes / (double)count, longest);
    return ok && map.count == 0 && probes < 4 * count && longest < 256;
}

int main(void) {
    bool ok = true;
    for (size_t cap = 1024; cap <= 16384; cap *= 4) {
        ok &= check_keys(cap, "");
        ok &= check_keys(cap, "customer:region:");
    }
    return ok ? EXIT_SUCCESS : EXIT_FAILURE;
}
