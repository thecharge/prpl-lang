// Decode terminal keystrokes, then let PRPL apply one logical edit.
#ifndef WORKSPACE_EDITOR_H
#define WORKSPACE_EDITOR_H
#include <termios.h>
enum { PROMPT_BYTES = 16384 };
struct prompt {
    char body[PROMPT_BYTES + 1];
    int64_t point, anchor;
};
struct editor {
    struct prompt current, undo;
    bool undo_ready, pasting;
    char sequence[16], insertion[PROMPT_BYTES + 7];
    size_t sequence_bytes, bytes;
};

static void preview(const char *text) {
    fputs("\r\033[2KYou > ", stdout);
    for (const unsigned char *p = (const unsigned char *)text; *p; ++p) {
        if (*p == '\n' || *p == '\r')
            fputs("↵", stdout);
        else if (*p == '\t')
            fputs("→", stdout);
        else if (*p == 0xc2 && p[1] >= 0x80 && p[1] <= 0x9f)
            ++p;
        else if (*p >= 32 && *p != 127)
            putchar(*p);
    }
    fflush(stdout);
}

static int edit(struct editor *e, const char *key, const char *insert) {
    struct prompt *p = &e->current;
    if (!strcmp(key, "undo") && e->undo_ready) {
        *p = e->undo;
        e->undo_ready = false;
    }
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {pv_text(p->body), pv_int(p->point), pv_int(p->anchor), pv_text(key),
                         pv_text(insert)};
    prpl_val_t next = prpl_fn_edit_prompt(NULL, 5, args);
    if (!strcmp(key, "insert") || !strcmp(key, "erase")) {
        e->undo = *p;
        e->undo_ready = true;
    }
    bool ok = field(p->body, sizeof(p->body), next, "body");
    if (ok) {
        p->point = pv_rec_get_field(next, "point").as.i;
        p->anchor = pv_rec_get_field(next, "anchor").as.i;
        preview(pv_to_str(pv_rec_get_field(next, "preview")));
    }
    prpl_arena_rewind(mark);
    return ok ? -1 : 3;
}

static int insert_pending(struct editor *e) {
    if (!e->bytes)
        return -1;
    if (e->bytes > PROMPT_BYTES)
        return 3;
    if (!pv_utf8_valid_bytes((const uint8_t *)e->insertion, e->bytes))
        return 3;
    e->insertion[e->bytes] = 0;
    e->bytes = 0;
    return edit(e, "insert", e->insertion);
}

static int sequence(struct editor *e, unsigned char byte) {
    if (e->sequence_bytes == sizeof(e->sequence) - 1)
        return 3;
    e->sequence[e->sequence_bytes++] = (char)byte;
    e->sequence[e->sequence_bytes] = 0;
    if (e->sequence_bytes == 1 || (byte == '[' && e->sequence_bytes == 2) ||
        (byte >= '0' && byte <= '9') || byte == ';')
        return -1;
    e->sequence_bytes = 0;
    if (!strcmp(e->sequence, "\033[200~")) {
        e->pasting = true;
        return -1;
    }
    if (!strcmp(e->sequence, "\033[D"))
        return edit(e, "left", "");
    if (!strcmp(e->sequence, "\033[C"))
        return edit(e, "right", "");
    if (!strcmp(e->sequence, "\033[1;2D"))
        return edit(e, "extend_left", "");
    if (!strcmp(e->sequence, "\033[1;2C"))
        return edit(e, "extend_right", "");
    return -1;
}

static int pasted(struct editor *e, unsigned char byte) {
    static const char end[] = "\033[201~";
    if (!byte || e->bytes >= sizeof(e->insertion) - 1)
        return 3;
    e->insertion[e->bytes++] = (char)byte;
    if (e->bytes >= sizeof(end) - 1 &&
        !memcmp(e->insertion + e->bytes - (sizeof(end) - 1), end, sizeof(end) - 1)) {
        e->pasting = false;
        e->bytes -= sizeof(end) - 1;
        return insert_pending(e);
    }
    return -1;
}

static int character(struct editor *e, unsigned char byte) {
    if (e->bytes >= 4)
        return 3;
    e->insertion[e->bytes++] = (char)byte;
    unsigned char first = (unsigned char)e->insertion[0];
    size_t width = first < 128 ? 1 : first < 224 ? 2 : first < 240 ? 3 : 4;
    return e->bytes < width ? -1 : insert_pending(e);
}

static int keypress(struct connection *c, struct editor *e, unsigned char byte) {
    if (e->pasting)
        return pasted(e, byte);
    if (e->sequence_bytes || byte == 27)
        return sequence(e, byte);
    if (byte == '\r' || byte == '\n') {
        putchar('\n');
        int result = transition(c, "user", e->current.body);
        memset(e, 0, sizeof(*e));
        return result;
    }
    if (byte == 1)
        return edit(e, "all", "");
    if (byte == 26)
        return edit(e, "undo", "");
    if (byte == 15)
        return edit(e, "insert", "\n");
    if (byte == 127 || byte == 8)
        return edit(e, "erase", "");
    if (byte == 3)
        return transition(c, "user", "/cancel");
    if (byte == 4)
        return 0;
    if (byte < 32)
        return -1;
    return character(e, byte);
}

static int keyboard(struct connection *c, struct editor *e) {
    unsigned char bytes[4096];
    ssize_t n = read(STDIN_FILENO, bytes, sizeof(bytes));
    if (n <= 0)
        return 125;
    for (ssize_t i = 0; i < n; ++i) {
        int result = keypress(c, e, bytes[i]);
        if (result != -1)
            return result;
    }
    return -1;
}
#endif
