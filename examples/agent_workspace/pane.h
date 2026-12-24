// The PTY stream is input to the emulator. Only its plain cell text reaches the host.
#ifndef WORKSPACE_PANE_H
#define WORKSPACE_PANE_H
#include "meter.h"
#include <ghostty/vt.h>
#include <stdlib.h>
#include <sys/ioctl.h>

struct pane {
    GhosttyTerminal terminal;
    GhosttyFormatter formatter;
    struct winsize size;
    struct sample stats;
    int master;
    pid_t pid, measured;
    int number, total, drain;
    bool chat, help, eof, replay, closed, sampling;
    uint8_t pending[4096];
    size_t off, count;
    const char *directory;
    struct permissions caps;
    char **args;
};

static bool geometry(struct winsize *size) {
    struct winsize host;
    if (ioctl(STDIN_FILENO, TIOCGWINSZ, &host))
        return false;
    size->ws_col = (unsigned short)pane_width(host.ws_col);
    size->ws_row = (unsigned short)pane_height(host.ws_row);
    return size->ws_row && size->ws_col;
}

static bool open_display(struct pane *p) {
    const size_t none = 0;
    return geometry(&p->size) &&
           ghostty_terminal_new(NULL, &p->terminal, p->size.ws_col, p->size.ws_row) ==
               GHOSTTY_SUCCESS &&
           ghostty_terminal_set(p->terminal, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &none) ==
               GHOSTTY_SUCCESS &&
           ghostty_formatter_terminal_new(NULL, &p->formatter, p->terminal) == GHOSTTY_SUCCESS;
}

static bool resize_display(struct pane *p) {
    struct winsize next = {0};
    if (!geometry(&next))
        return false;
    if (ghostty_terminal_resize(p->terminal, next.ws_col, next.ws_row, 0, 0) != GHOSTTY_SUCCESS ||
        ioctl(p->master, TIOCSWINSZ, &next))
        return false;
    p->size = next;
    return true;
}

static void text_row(const uint8_t *text, size_t length) {
    for (size_t i = 0; i < length; ++i) {
        uint8_t c = text[i];
        if (c == 0xc2 && i + 1 < length && text[i + 1] >= 0x80 && text[i + 1] <= 0x9f) {
            ++i;
            continue;
        }
        if (c >= 32 && c != 127)
            putchar(c);
    }
}

static void draw_rows(const uint8_t *screen, size_t bytes, int rows) {
    size_t i = 0;
    for (int row = 0; row < rows; ++row) {
        printf("\033[%d;1H\033[2K", row + 2);
        size_t start = i;
        while (i < bytes && screen[i] != '\n')
            ++i;
        text_row(screen + start, i - start);
        if (i < bytes)
            ++i;
    }
}

static bool paint(struct pane *p) {
    static uint8_t screen[2 * 1024 * 1024];
    size_t bytes = 0;
    if (ghostty_formatter_format_buf(p->formatter, screen, sizeof(screen), &bytes) !=
        GHOSTTY_SUCCESS)
        return false;
    int cols = p->size.ws_col;
    int rows = p->size.ws_row;
    char meter[128];
    if (p->sampling)
        format_meter(meter, sizeof(meter), p->measured, &p->stats);
    else
        snprintf(meter, sizeof(meter), "Sampling off");
    char heading[128] = " PRPL   /   Terminal   /   Local process";
    if (p->chat)
        snprintf(heading, sizeof(heading), " PRPL   /   %s %d of %d   /   Local peer",
                 p->replay ? "REPLAY" : "ACP", p->number, p->total);
    printf("\033[?25l\033[H\033[2K\033[1;38;5;222m%.*s\033[0m", cols, heading);
    draw_rows(screen, bytes, rows);
    printf("\033[%d;1H\033[2K\033[38;5;117m%.*s\033[0m", rows + 2, cols, meter);
    const char *hint = p->chat ? "Ctrl+F next   Ctrl+G help   Ctrl+] close all"
                               : "Ctrl+] stop   Ctrl+C interrupt child";
    if (p->help)
        hint = "Enter send   /cancel stop turn   /quit close session   Ctrl+G back";
    if (p->closed && p->total > 1)
        hint = "Closed   Ctrl+F next   Ctrl+] close all";
    printf("\033[%d;1H\033[2K%.*s", rows + 3, cols, hint);
    uint16_t x = 0, y = 0;
    bool visible = false;
    if (ghostty_terminal_get(p->terminal, GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE, &visible) ==
            GHOSTTY_SUCCESS &&
        visible &&
        ghostty_terminal_get(p->terminal, GHOSTTY_TERMINAL_DATA_CURSOR_X, &x) == GHOSTTY_SUCCESS &&
        ghostty_terminal_get(p->terminal, GHOSTTY_TERMINAL_DATA_CURSOR_Y, &y) == GHOSTTY_SUCCESS &&
        x < cols && y < rows)
        printf("\033[%d;%dH\033[?25h", y + 2, x + 1);
    return fflush(stdout) == 0;
}
#endif
