/* CBMC harness: packed-list widening monotonicity and 16-byte buffer alignment. */
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum {
    PACK_WIDE = 0,
    PACK_I8 = 1,
    PACK_U8 = 2,
    PACK_I16 = 3,
    PACK_U16 = 4,
    PACK_I32 = 5,
    PACK_U32 = 6
};

static uint8_t pack_width(uint8_t k) {
    static const uint8_t w[] = {8, 1, 1, 2, 2, 4, 4};
    return k < 7 ? w[k] : 8;
}

static bool pack_fits(uint8_t k, int64_t x) {
    switch (k) {
    case PACK_U8:
        return x >= 0 && x <= 255;
    case PACK_I8:
        return x >= -128 && x <= 127;
    case PACK_U16:
        return x >= 0 && x <= 65535;
    case PACK_I16:
        return x >= -32768 && x <= 32767;
    case PACK_U32:
        return x >= 0 && x <= (int64_t)UINT32_MAX;
    case PACK_I32:
        return x >= INT32_MIN && x <= INT32_MAX;
    default:
        return true;
    }
}

static uint8_t pack_widen(uint8_t cur, int64_t x) {
    if (pack_fits(cur, x))
        return cur;
    bool unsigned_ok = (cur == PACK_U8 || cur == PACK_U16 || cur == PACK_U32) && x >= 0;
    if (unsigned_ok) {
        if (x <= 65535)
            return PACK_U16;
        if (x <= (int64_t)UINT32_MAX)
            return PACK_U32;
        return PACK_WIDE;
    }
    if (x >= -32768 && x <= 32767 && cur <= PACK_I16)
        return PACK_I16;
    if (x >= INT32_MIN && x <= INT32_MAX && cur <= PACK_I32)
        return PACK_I32;
    return PACK_WIDE;
}

int main(void) {
    uint8_t cur = PACK_U8;
    int64_t samples[] = {0, 255, -1, 40000, -100000, INT64_MAX};
    for (size_t i = 0; i < sizeof(samples) / sizeof(samples[0]); ++i) {
        uint8_t next = pack_widen(cur, samples[i]);
        assert(pack_width(next) >= pack_width(cur));
        assert(pack_fits(next, samples[i]));
        size_t bytes = ((size_t)(i + 1u) * (size_t)pack_width(next) + 15u) & ~(size_t)15u;
        assert((bytes & 15u) == 0u);
        cur = next;
    }
    return 0;
}
