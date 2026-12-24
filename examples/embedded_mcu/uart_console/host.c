// POSIX loopback adapter. The caller supplies raw byte streams on stdin and stdout.
#define _POSIX_C_SOURCE 200809L
#include "console.h"
#include <errno.h>
#include <poll.h>
#include <time.h>
#include <unistd.h>

static int64_t period_ms = 1000;
static int64_t rx_end;
static int64_t tx_end;
static bool disconnected;

static int64_t now_ms(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) != 0)
        return -1;
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

// Keep one deadline across all bytes, including retries after an interrupted poll.
static int ready(int fd, short events, int64_t *deadline, int budget_ms) {
    struct pollfd port = {.fd = fd, .events = events};
    for (;;) {
        int64_t now = now_ms();
        if (now < 0)
            return -1;
        if (*deadline == 0)
            *deadline = now + budget_ms;
        if (now >= *deadline)
            return 0;
        int n = poll(&port, 1, (int)(*deadline - now));
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            return n;
        if (port.revents & events)
            return 1;
        return -1;
    }
}

int64_t board_period(int64_t period) {
    if (period >= 10 && period <= 60000)
        period_ms = period;
    return period_ms;
}

int64_t board_uart_rx(void) {
    uint8_t byte;
    int n = ready(STDIN_FILENO, POLLIN, &rx_end, 250);
    if (n == 0)
        return -1;
    if (n < 0 || read(STDIN_FILENO, &byte, 1) != 1) {
        disconnected = true;
        return -1;
    }
    return byte;
}

int64_t board_uart_tx(int64_t octet) {
    if (disconnected || octet < 0 || octet > UINT8_MAX)
        return -1;
    if (ready(STDOUT_FILENO, POLLOUT, &tx_end, 250) != 1)
        return -1;
    uint8_t byte = (uint8_t)octet;
    return write(STDOUT_FILENO, &byte, 1) == 1 ? 1 : -1;
}

int main(void) {
    for (;;) {
        int64_t idle_end = 0;
        if (ready(STDIN_FILENO, POLLIN, &idle_end, 5000) <= 0)
            return 0;
        rx_end = tx_end = 0;
        int32_t result = prpl_embedded_run();
        if (disconnected)
            return 0;
        if (result != 0)
            return 1;
    }
}
