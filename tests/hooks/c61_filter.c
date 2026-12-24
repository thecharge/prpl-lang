// Fixed RV32 replay window. No heap and no peripheral access.
#include <stdint.h>

uint16_t readings[256];
int32_t received;
int32_t state = -1;

int64_t window_read(int64_t index) {
    if (index == -1)
        return received;
    if (index == -2)
        return state;
    if (index < 0 || index >= received || index >= 256)
        return -1;
    return readings[index];
}

int64_t window_store(int64_t index, int64_t value) {
    if (index < 0 || index >= received || index >= 256 || value < 0 || value > UINT16_MAX)
        return 0;
    state = (int32_t)value;
    readings[index] = (uint16_t)value;
    return 1;
}
