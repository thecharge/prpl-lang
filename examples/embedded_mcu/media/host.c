// Private two-KiB memory fixture. The only external data is a request on standard input.
#include "media.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { CAPACITY = 2048, PAGE = 256, SECTOR = 512 };
static uint8_t header[8], image[CAPACITY], buffer[CAPACITY], scratch[SECTOR];
static uint8_t counts[3];

int64_t board_media_arg(int64_t index) {
    const int64_t width = header[0] == 0 ? SECTOR : PAGE;
    const int64_t args[] = {header[0],
                            width,
                            CAPACITY / width,
                            header[4] + 256 * header[5],
                            header[6] + 256 * header[7],
                            CAPACITY};
    return index >= 0 && index < 6 ? args[index] : -1;
}

static int64_t read_sector(size_t unit, size_t offset, size_t size, size_t dest) {
    if (header[1] == 3 && header[2] == unit)
        return -2;
    memcpy(scratch, image + unit * SECTOR, SECTOR);
    memcpy(buffer + dest, scratch + offset, size);
    return (int64_t)size;
}

static int64_t flash_page(bool program, size_t page, size_t offset, size_t size, size_t source) {
    if (header[2] == page && (header[1] == 1 || (program && header[1] == 2)))
        return -1;
    uint8_t *start = image + page * PAGE + offset;
    for (size_t i = 0; i < size; ++i)
        if (start[i] != UINT8_MAX)
            return -2;
    if (program) {
        memcpy(start, buffer + source, size);
        if (memcmp(start, buffer + source, size) != 0)
            return -2;
    }
    return (int64_t)size;
}

int64_t board_media_step(int64_t action, int64_t unit, int64_t offset, int64_t size, int64_t pos) {
    const int64_t width = action == 0 ? SECTOR : PAGE;
    if (action < 0 || action > 2 || (header[0] == 0) != (action == 0) || unit < 0 ||
        unit >= CAPACITY / width || offset < 0 || offset >= width || size < 1 ||
        size > width - offset || pos < 0 || pos > CAPACITY - size || counts[action] == UINT8_MAX)
        _Exit(70);
    ++counts[action];
    if (action == 0)
        return read_sector((size_t)unit, (size_t)offset, (size_t)size, (size_t)pos);
    return flash_page(action == 2, (size_t)unit, (size_t)offset, (size_t)size, (size_t)pos);
}

int main(void) {
    if (fread(header, 1, sizeof header, stdin) != sizeof header ||
        fread(image, 1, CAPACITY, stdin) != CAPACITY ||
        fread(buffer, 1, CAPACITY, stdin) != CAPACITY)
        return 64;
    int32_t result = prpl_embedded_run();
    if (prpl_emb_stderr_len() || prpl_slab_used_bytes() > prpl_slab_cap_bytes())
        return 65;
    size_t written = prpl_emb_stdout_len();
    if (fwrite(prpl_emb_stdout_ptr(), 1, written, stdout) != written ||
        fwrite(counts, 1, sizeof counts, stdout) != sizeof counts ||
        fwrite(image, 1, CAPACITY, stdout) != CAPACITY ||
        fwrite(buffer, 1, CAPACITY, stdout) != CAPACITY)
        return 66;
    return result;
}
