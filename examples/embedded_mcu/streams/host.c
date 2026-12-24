// Linux fixture. Four-byte fields and 16-bit pixel input use little endian order.
#include "streams.h"
#include <stdio.h>
#include <stdlib.h>

enum { FIELDS = 11, CAPACITY = 32768, MAX_WRITES = 65536 };
static uint8_t bytes[CAPACITY];
static uint32_t fields[FIELDS];
static size_t size, writes;

int64_t board_stream_read(int64_t section, int64_t index) {
    if (section == 0 && index >= 0 && index < FIELDS)
        return fields[index];
    if (section != 1 || index < 0 || index >= CAPACITY)
        _Exit(70);
    size_t i = (size_t)index;
    if (fields[0] == 0)
        return i < size ? bytes[i] : -1;
    return i < size / 2 ? bytes[i * 2] + 256 * bytes[i * 2 + 1] : -1;
}

static void word(uint16_t value) {
    putchar(value & 255);
    putchar(value >> 8);
}

int64_t board_stream_write(int64_t x, int64_t y, int64_t value) {
    if (writes >= fields[10])
        return 0;
    if (writes >= MAX_WRITES || x < 0 || x > 65535 || y < 0 || y > 65535 || value < -32768 ||
        value > 65535)
        _Exit(71);
    word((uint16_t)x);
    word((uint16_t)y);
    word((uint16_t)value);
    ++writes;
    return 1;
}

int main(void) {
    for (size_t i = 0; i < FIELDS; ++i) {
        for (size_t shift = 0; shift < 32; shift += 8) {
            int value = getchar();
            if (value == EOF)
                return 64;
            fields[i] |= (uint32_t)value << shift;
        }
    }
    size = fread(bytes, 1, CAPACITY, stdin);
    if (ferror(stdin) || getchar() != EOF)
        return 65;
    int32_t result = prpl_embedded_run();
    if (prpl_emb_stderr_len()) {
        fwrite(prpl_emb_stderr_ptr(), 1, prpl_emb_stderr_len(), stderr);
        return 66;
    }
    if (prpl_slab_used_bytes() > prpl_slab_cap_bytes() || prpl_emb_stdout_len() || ferror(stdout))
        return 67;
    return result;
}
