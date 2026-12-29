// Bind the generated PRPL state machine to two bounded newline streams.
// One event owns one arena scope. Only explicit session fields survive its rewind.
#define main prpl_controller_init
#include "acp.c"
#undef main
#include <poll.h>
#include <signal.h>
#include <sys/wait.h>

struct connection {
    struct review *review;
    struct timeline *log;
    int send, journal;
    char cwd[4096], session[1025], phase[32];
    int64_t seq;
    bool resume;
};

struct source {
    int fd;
    const char *name;
    char line[262145];
    size_t len;
};

static bool field(char *dest, size_t cap, prpl_val_t record, const char *key) {
    const char *s = pv_to_str(pv_rec_get_field(record, key));
    size_t length = strlen(s);
    if (length >= cap)
        return false;
    memmove(dest, s, length + 1);
    return true;
}

static void visible(const char *text) {
    const unsigned char *p = (const unsigned char *)text;
    for (; *p; ++p) {
        if (*p == 0xc2 && p[1] >= 0x80 && p[1] <= 0x9f) {
            ++p;
            continue;
        }
        if (*p == '\n' || (*p >= 32 && *p != 127))
            putchar(*p);
    }
}

#include "journal.h"
#include "timeline.h"

static bool send_line(int fd, const char *data) {
    if (!*data)
        return true;
    if (strpbrk(data, "\n\r"))
        return false;
    size_t remaining = strlen(data);
    while (remaining) {
        struct pollfd out = {fd, POLLOUT, 0};
        if (poll(&out, 1, 2000) <= 0 || !(out.revents & POLLOUT))
            return false;
        ssize_t sent = write(fd, data, remaining > 4096 ? 4096 : remaining);
        if (sent <= 0)
            return false;
        remaining -= (size_t)sent;
        data += sent;
    }
    return write(fd, "\n", 1) == 1;
}

#include "review.h"

static void display_event(struct connection *c, prpl_val_t event, bool was_ready) {
    const char *text = pv_to_str(pv_rec_get_field(event, "output"));
    bool starting = was_ready && !strcmp(c->phase, "stream");
    if (was_ready && !strcmp(c->phase, "opening"))
        c->log->total = 0;
    if (!observe(c->log, event, text, starting) && *text) {
        visible(text);
        if (strcmp(c->phase, "stream"))
            putchar('\n');
    }
    if (!was_ready && !strcmp(c->phase, "ready"))
        fputs("You > ", stdout);
    if (starting)
        fputs("Agent > ", stdout);
    if (!c->log->pending)
        fflush(stdout);
}

static int apply_event(struct connection *c, prpl_val_t event) {
    if (!strcmp(pv_to_str(pv_rec_get_field(event, "kind")), "review") && offer(c, event))
        return -1;
    const char *wire = pv_to_str(pv_rec_get_field(event, "wire"));
    bool was_ready = !strcmp(c->phase, "ready");
    if (!field(c->phase, sizeof(c->phase), event, "phase") ||
        !field(c->session, sizeof(c->session), event, "session"))
        return 125;
    c->seq = pv_rec_get_field(event, "seq").as.i;
    c->resume = pv_rec_get_field(event, "resume").as.b;
    if (strcmp(c->phase, "stream"))
        memset(&c->review->proposal, 0, sizeof(struct change));
    if (!send_line(c->send, wire))
        return 125;
    display_event(c, event, was_ready);
    if (!strcmp(c->phase, "quit"))
        return 0;
    return !strcmp(c->phase, "error") ? 3 : -1;
}

static int transition(struct connection *c, const char *origin, const char *line) {
    if (!strcmp(origin, "user") && (!strcmp(line, "/undo") || !strcmp(line, "/review") ||
                                    !strcmp(line, "/deny") || !strncmp(line, "/approve ", 9)))
        return review_command(c, line);
    if (!strcmp(origin, "user") && !strcmp(c->phase, "ready") &&
        (!strcmp(line, "/tools") || !strncmp(line, "/tools ", 7))) {
        search_tools(c->log, line[6] ? line + 7 : "");
        return -1;
    }
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {pv_text(c->phase), pv_text(c->session), pv_int(c->seq), pv_bool(c->resume),
                         pv_text(c->cwd),   pv_text(origin),     pv_text(line)};
    prpl_val_t event = prpl_fn_acp_event(NULL, 7, args);
    int status = journal_event(c, event, line) ? apply_event(c, event) : 125;
    prpl_arena_rewind(mark);
    return status;
}

#include "editor.h"

static int consume(struct connection *c, struct source *s) {
    char buf[8192];
    ssize_t n = read(s->fd, buf, sizeof(buf));
    if (n <= 0)
        return s->fd == STDIN_FILENO && !s->len ? 0 : 125;
    for (ssize_t i = 0; i < n; ++i) {
        if (buf[i] == '\n') {
            if (s->len && s->line[s->len - 1] == '\r')
                --s->len;
            if (!pv_utf8_valid_bytes((const uint8_t *)s->line, s->len))
                return 3;
            s->line[s->len] = 0;
            int rc = transition(c, s->name, s->line);
            s->len = 0;
            if (rc != -1)
                return rc;
        } else {
            if (!buf[i] || s->len == sizeof(s->line) - 1)
                return 3;
            s->line[s->len++] = buf[i];
        }
    }
    return -1;
}

static int chat(struct connection *c, int input) {
    struct source agent = {.fd = input, .name = "agent"};
    struct editor editor = {0};
    struct pollfd fds[] = {{STDIN_FILENO, POLLIN, 0}, {input, POLLIN, 0}};
    puts("ACP   /new session   /cancel stop turn   /quit leave");
    puts("Agent runs independently. Client terminal requests disabled.");
    if (c->review->fd >= 0)
        printf("Review enabled for %s only. /review preview   /undo revert\n", c->review->path);
    int status = transition(c, "start", "");
    while (status < 0) {
        int ready = poll(fds, 2, -1);
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready < 0)
            return 125;
        if (fds[0].revents)
            status = keyboard(c, &editor);
        if (status < 0 && fds[1].revents) {
            status = consume(c, &agent);
            display_tool(c->log);
            if (status < 0 && editor.current.body[0]) {
                putchar('\n');
                status = edit(&editor, "refresh", "");
            }
            fflush(stdout);
        }
    }
    return status;
}

static bool auxiliary(int fd, int input, int output) {
    return fd == -1 || (fd >= 3 && fd != input && fd != output);
}

static int interactive(int argc, char **argv) {
    static struct timeline log;
    struct review review = {.fd = atoi(argv[5]), .path = argv[6]};
    struct connection client = {
        .send = atoi(argv[2]), .log = &log, .review = &review, .journal = atoi(argv[4])};
    int input = atoi(argv[1]);
    if (input < 3 || client.send < 3 || input == client.send ||
        !getcwd(client.cwd, sizeof(client.cwd)) || strlen(argv[3]) >= sizeof(client.session))
        return 125;
    snprintf(client.session, sizeof(client.session), "%s", argv[3]);
    signal(SIGPIPE, SIG_IGN);
    if (prpl_controller_init(argc, argv))
        return 125;
    if (!auxiliary(client.journal, input, client.send) ||
        !auxiliary(review.fd, input, client.send) ||
        (review.fd >= 0 && review.fd == client.journal))
        return 125;
    int status = chat(&client, input);
    if (review.fd >= 0)
        close(review.fd);
    if (client.journal >= 0 && close(client.journal))
        status = 125;
    close(client.send);
    close(input);
    return status;
}

int main(int argc, char **argv) {
    if (argc == 3 && (!strcmp(argv[1], "--history") || !strcmp(argv[1], "--export"))) {
        if (prpl_controller_init(argc, argv))
            return 125;
        return read_history(argv[2], !strcmp(argv[1], "--export"));
    }
    if (argc != 7 || !isatty(STDIN_FILENO))
        return 125;
    return interactive(argc, argv);
}
