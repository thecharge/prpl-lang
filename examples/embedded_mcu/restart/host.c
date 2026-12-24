// POSIX fixture for the restart example. Never open a serial port or a storage path.
#define _POSIX_C_SOURCE 200809L
#include "restart.h"
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int64_t request[2];
static int64_t cut_after;
static int64_t changed;
static timer_t watchdog;
static bool armed;
static volatile uint32_t retained;

int64_t board_request(int64_t field) { return field == 0 || field == 1 ? request[field] : -1; }

static void interrupt_if_due(void) {
    if (changed == cut_after) {
        if (fsync(STDIN_FILENO) != 0)
            _Exit(74);
        _Exit(75);
    }
}

static int64_t read_word(off_t start) {
    uint8_t bytes[4];
    if (pread(STDIN_FILENO, bytes, 4, start) != 4)
        return -1;
    uint32_t value = 0;
    for (unsigned i = 0; i < 4; ++i)
        value |= (uint32_t)bytes[i] << (8 * i);
    return value;
}

// Program one erased word or erase one aligned slot. Model loss after any byte.
static int64_t write_bytes(off_t start, unsigned count, uint32_t word) {
    interrupt_if_due();
    for (unsigned i = 0; i < count; ++i) {
        uint8_t byte = (uint8_t)(word >> (8 * (i % 4)));
        if (pwrite(STDIN_FILENO, &byte, 1, start + (off_t)i) != 1)
            return -1;
        ++changed;
        interrupt_if_due();
    }
    return fsync(STDIN_FILENO) == 0 ? 0 : -1;
}

int64_t board_storage(int64_t action, int64_t pos, int64_t word) {
    if (pos < 0 || pos >= 24 || word < 0 || word > UINT32_MAX)
        return -1;
    off_t start = (off_t)(pos * 4);
    if (action == 0)
        return read_word(start);
    if (action == 1 && pos % 6 == 0)
        return write_bytes(start, 24, UINT32_MAX);
    if (action == 2 && read_word(start) == UINT32_MAX)
        return write_bytes(start, 4, (uint32_t)word);
    return -1;
}

static int64_t watch(int64_t action, int64_t delay) {
    if (action == 1) {
        if (!armed || timer_delete(watchdog) != 0)
            return -1;
        armed = false;
        return 0;
    }
    if (delay < 1 || delay > 10000 || armed != (action == 3))
        return -1;
    if (!armed && timer_create(CLOCK_MONOTONIC, NULL, &watchdog) != 0)
        return -1;
    struct itimerspec timeout = {
        .it_value = {.tv_sec = (time_t)(delay / 1000), .tv_nsec = (long)(delay % 1000) * 1000000L}};
    if (timer_settime(watchdog, 0, &timeout, NULL) != 0) {
        timer_delete(watchdog);
        armed = false;
        return -1;
    }
    armed = true;
    return 0;
}

static int64_t suspend_loop(int64_t delay, int64_t token) {
    if (delay < 1 || delay > 10000 || token < 0 || token > UINT32_MAX)
        return -1;
    retained = (uint32_t)token;
    struct timespec rest = {.tv_sec = (time_t)(delay / 1000),
                            .tv_nsec = (long)(delay % 1000) * 1000000L};
    while (nanosleep(&rest, &rest) != 0) {
        if (errno != EINTR)
            return -1;
    }
    return retained;
}

int64_t board_timer(int64_t action, int64_t delay, int64_t token) {
    if (action == 0) {
        struct timespec now;
        if (clock_gettime(CLOCK_MONOTONIC, &now) != 0)
            return -1;
        return (uint32_t)((uint64_t)now.tv_sec * 1000 + (uint64_t)now.tv_nsec / 1000000);
    }
    if (action >= 1 && action <= 3)
        return watch(action, delay);
    if (action == 4 && armed) {
        // Only this child stalls. The parent checks its termination signal.
        pause();
        return 11;
    }
    if (action == 5)
        return suspend_loop(delay, token);
    return -1;
}

static bool number(const char *arg, int64_t *value) {
    char *end = NULL;
    errno = 0;
    long long parsed = strtoll(arg, &end, 10);
    if (errno || end == arg || *end != '\0')
        return false;
    *value = (int64_t)parsed;
    return true;
}

static void trap(int32_t code) {
    fprintf(stderr, "embedded trap %d\n", (int)code);
    _Exit(68);
}

int main(int argc, char **argv) {
    struct stat status;
    if (argc != 4 || !number(argv[1], &request[0]) || !number(argv[2], &request[1]) ||
        !number(argv[3], &cut_after))
        return 64;
    // The test owns a private, unlinked, fixed-size file on standard input.
    if (fstat(STDIN_FILENO, &status) || !S_ISREG(status.st_mode) || status.st_nlink != 0 ||
        status.st_size != 96)
        return 65;
    prpl_emb_set_trap_hook(trap);
    int32_t result = prpl_embedded_run();
    if (prpl_emb_stderr_len() || prpl_slab_used_bytes() > prpl_slab_cap_bytes())
        return 66;
    size_t size = prpl_emb_stdout_len();
    if (fwrite(prpl_emb_stdout_ptr(), 1, size, stdout) != size)
        return 67;
    return result;
}
