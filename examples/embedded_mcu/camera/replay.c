/* Replay a padded RGB565 frame through the PRPL streams example.
 * The two arrays stand in for separate device and CPU views of one DMA range. */
#include "streams.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

enum { CAPACITY = 32768 };
static uint8_t device[CAPACITY], cpu[CAPACITY];
static prpl_camera_t camera;
static uint32_t ticket;
static size_t pixels, pitch, emitted;
static bool stopped;

static bool prepare(void *context, uint8_t *data, size_t count, prpl_dma_direction_t direction) {
    assert(context == device && data == cpu && direction == PRPL_DMA_FROM_DEVICE);
    assert(count <= CAPACITY);
    memset(cpu, 0x55, count);
    return true;
}

static bool quiesce(void *context, uint32_t token, bool cancel) {
    assert(context == device && token == ticket && !stopped);
    stopped = true;
    (void)cancel;
    return true;
}

static bool reclaim(void *context, uint8_t *data, size_t count, prpl_dma_direction_t direction) {
    assert(stopped && data == cpu && context == device && direction == PRPL_DMA_FROM_DEVICE);
    memcpy(data, context, count);
    return true;
}

int64_t board_stream_read(int64_t section, int64_t index) {
    assert(index >= 0);
    size_t i = (size_t)index;
    if (section == 0) {
        size_t rows = camera.height;
        size_t fields[] = {1, 0, 0, pixels, rows, 16, pixels, rows, pitch, rows * pitch};
        assert(i < sizeof(fields) / sizeof(fields[0]));
        return (int64_t)fields[i];
    }
    assert(section == 1 && i % pitch < pixels);
    const uint8_t *row = prpl_camera_row(&camera, ticket, i / pitch);
    assert(row);
    size_t offset = 2 * (i % pitch);
    return row[offset] + 256 * row[offset + 1];
}

int64_t board_stream_write(int64_t x, int64_t y, int64_t value) {
    assert(x == (int64_t)(emitted % pixels) && y == (int64_t)(emitted / pixels));
    assert(value >= 0 && value <= 65535);
    putchar((int)(value & 255));
    putchar((int)(value >> 8));
    ++emitted;
    return 1;
}

static size_t dimension(void) {
    int lo = getchar(), hi = getchar();
    return hi == EOF ? 0 : (size_t)(lo + 256 * hi);
}

int main(void) {
    pixels = dimension();
    size_t height = dimension();
    pitch = dimension();
    prpl_dma_driver_t driver = {device, prepare, quiesce, reclaim};
    if (!prpl_camera_init(&camera, driver, cpu, CAPACITY))
        return 1;
    ticket = prpl_camera_acquire(&camera, 2 * pixels, height, 2 * pitch);
    if (!ticket)
        return 2;
    size_t count = fread(device, 1, camera.buffer.length, stdin);
    bool complete = getchar() == EOF && !ferror(stdin);
    if (prpl_camera_finish(&camera, ticket, count, complete) != PRPL_FRAME_READY)
        return 3;
    int32_t result = prpl_embedded_run();
    if (result || ferror(stdout) || emitted != pixels * height || prpl_emb_stderr_len())
        return 4;
    return 0;
}
